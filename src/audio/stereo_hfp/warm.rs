//! The warm hold, Airband's enabled state: a Bluetooth headset is switched to
//! Stereo HFP on idle output, as an engage is, and once it reports call
//! audio a [`Keeper`] holds its input running with no stream open. Hex's
//! dictation stream opens on top of the running link and closes again
//! without touching it. Letting go stops the keeper first, so the switch
//! back to A2DP sees no input running.

use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use objc2_core_audio::AudioObjectID;

use super::keeper::Keeper;
use super::{Engagement, OUTPUT_IDLE_SETTLE, Outcome, Request, SCO, Worker, hardware, send};

/// A warm hold on a Bluetooth headset's input (Keep Bluetooth microphone
/// warm), held by the worker's keeper with no capture stream open, so macOS
/// shows no microphone in use. Dropping it lets the headset go.
pub(crate) struct WarmHold {
    input: AudioObjectID,
}

impl WarmHold {
    /// Whether the headset is still connected.
    pub(crate) fn alive(&self) -> bool {
        hardware::is_alive(self.input)
    }
}

impl Drop for WarmHold {
    fn drop(&mut self) {
        send(Request::Unwarm(self.input));
    }
}

/// Holds the Bluetooth input `input_uid` names warm, switching its headset
/// to Stereo HFP first when High-quality AirPods audio covers it.
#[cfg_attr(test, allow(dead_code))]
pub(crate) fn hold_warm(input_uid: &str) -> Option<WarmHold> {
    let input = hardware::device_for_uid(input_uid)?;
    if !hardware::is_bluetooth_input(input) {
        return None;
    }
    let output = hardware::paired_output(input, input_uid);
    send(Request::Warm(input, output)).then_some(WarmHold { input })
}

/// The output devices of the headsets held warm, separate from their input:
/// what the warm timeout reads as playing, as Airband's Keep Active While
/// Playing does.
static WARM_OUTPUTS: std::sync::Mutex<Vec<AudioObjectID>> = std::sync::Mutex::new(Vec::new());

/// Whether a headset held warm plays audio now. `None` while none is held.
#[cfg_attr(test, allow(dead_code))]
pub(crate) fn warm_headset_playing() -> Option<bool> {
    let outputs = WARM_OUTPUTS
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clone();
    (!outputs.is_empty()).then(|| outputs.into_iter().any(hardware::is_running))
}

/// One warm hold on a headset's input.
pub(super) struct Warm {
    output: Option<AudioObjectID>,
    keeper: Option<Keeper>,
    /// The hold on Stereo HFP, when High-quality AirPods audio switches
    /// this headset.
    engagement: Option<Engagement>,
    /// Waiting for playback to pause, macOS to allow Stereo HFP, another
    /// app's call to end, or the headset to report call audio, before it
    /// switches or the keeper starts.
    pending: bool,
    idle_since: Option<Instant>,
    /// When a keeper that would not start is tried again.
    next_try: Option<Instant>,
}

/// How long a keeper that would not start waits before the next try.
const KEEPER_RETRY: Duration = Duration::from_secs(2);

impl Warm {
    pub(super) fn new(output: Option<AudioObjectID>) -> Self {
        Self {
            output,
            keeper: None,
            engagement: None,
            pending: false,
            idle_since: None,
            next_try: None,
        }
    }

    pub(super) fn pending(&self) -> bool {
        self.pending
    }

    /// Whether it waits because macOS has Stereo HFP turned off for a
    /// connected headset.
    pub(super) fn blocked(&self) -> bool {
        self.pending
            && self.output.is_some_and(|output| {
                hardware::is_alive(output) && !hardware::stereo_hfp_allowed(output)
            })
    }

    /// Lets go in Airband's release order: the keeper stops before the hold
    /// on Stereo HFP goes, whose release waits for input IO to stop.
    fn let_go(&mut self) {
        self.keeper = None;
        self.engagement = None;
    }
}

/// Whether a headset in call audio is a stale link the engage bounces once
/// ([`Worker::left_call_audio`]): nobody records from it and it wasn't
/// bounced in vain before. Another app's call keeps the hold waiting.
fn stale_call(
    input: AudioObjectID,
    output: AudioObjectID,
    stuck: &std::collections::HashSet<AudioObjectID>,
) -> bool {
    !stuck.contains(&output)
        && !hardware::is_running(input)
        && hardware::uid_of(input)
            .and_then(|uid| crate::microphone_activity::input_recorders(&uid).ok())
            .is_some_and(|recorders| recorders.is_empty())
}

/// The headset's output when High-quality AirPods audio switches it.
fn switches(output: Option<AudioObjectID>) -> Option<AudioObjectID> {
    output.filter(|&output| {
        crate::app_settings::airpods_high_quality() && hardware::stereo_hfp_supported(output)
    })
}

impl Worker {
    /// Publishes the warm headsets' outputs for [`warm_headset_playing`].
    /// An output that is the input device itself is left out: the keeper's
    /// IO would always read as playing.
    pub(super) fn publish_warm_outputs(&self) {
        *WARM_OUTPUTS
            .lock()
            .unwrap_or_else(|error| error.into_inner()) = self
            .warm
            .iter()
            .filter_map(|(&input, warm)| warm.output.filter(|&output| output != input))
            .collect();
    }

    pub(super) fn warm(&mut self, input: AudioObjectID, output: Option<AudioObjectID>) {
        if let Some(mut old) = self.warm.remove(&input) {
            // Its release is queued; a keeper-only hold below waits for it
            // (`settle_warm`), since `btfo = 0` is ignored while input runs.
            old.let_go();
        }
        self.warm.insert(input, Warm::new(output));
        self.settle_warm(input);
    }

    pub(super) fn unwarm(&mut self, input: AudioObjectID) {
        if let Some(mut warm) = self.warm.remove(&input) {
            warm.let_go();
        }
    }

    /// Lets go of every warm hold, before quitting.
    pub(super) fn unwarm_all(&mut self) {
        for (_, mut warm) in self.warm.drain() {
            warm.let_go();
        }
    }

    /// Brings a warm hold as far as it can go now: switched to Stereo HFP
    /// when High-quality AirPods audio covers the headset, then held by the
    /// keeper once the headset reports call audio. Holding a headset that
    /// should switch before it has would leave it in 16 or 24 kHz call audio.
    /// It never waits here: playback, a block by macOS, or another app's
    /// call leaves it pending for [`Worker::watch_warm`].
    pub(super) fn settle_warm(&mut self, input: AudioObjectID) {
        let Some(output) = self.warm.get(&input).map(|warm| warm.output) else {
            return;
        };
        let switches = switches(output);
        if let Some(output) = switches
            && self
                .warm
                .get(&input)
                .is_some_and(|warm| warm.engagement.is_none())
        {
            if !hardware::stereo_hfp_allowed(output) || hardware::is_running(output) {
                self.set_pending(input);
                return;
            }
            let outcome = self.engage(output, input, &AtomicBool::new(false));
            let Some(warm) = self.warm.get_mut(&input) else {
                return;
            };
            match outcome {
                Outcome::Held => warm.engagement = Some(Engagement::hold(output)),
                // Playback, a block, or another app's call: tried again
                // once the headset is free.
                Outcome::Waiting { .. } | Outcome::Refused => {
                    warm.pending = true;
                    return;
                }
            }
        }
        let engaged: Vec<AudioObjectID> = self.engaged.keys().copied().collect();
        let Some(warm) = self.warm.get_mut(&input) else {
            return;
        };
        if warm.keeper.is_some() {
            warm.pending = false;
            return;
        }
        if switches.is_some_and(|output| hardware::profile(output) != Some(SCO)) {
            warm.pending = true;
            return;
        }
        // Held without switching while the headset is still switched from
        // before: the keeper waits for the switch back to A2DP to finish,
        // since its running input would block it.
        if switches.is_none() && warm.output.is_some_and(|output| engaged.contains(&output)) {
            warm.pending = true;
            return;
        }
        warm.keeper = Keeper::start(input);
        warm.pending = warm.keeper.is_none();
        warm.next_try = warm.pending.then(|| Instant::now() + KEEPER_RETRY);
    }

    fn set_pending(&mut self, input: AudioObjectID) {
        if let Some(warm) = self.warm.get_mut(&input) {
            warm.pending = true;
        }
    }

    /// Tries warm holds that wait again once their headset is free: its
    /// playback paused (Airband engages on the next idle output), macOS
    /// allows Stereo HFP, another app's call ended, or a switched headset
    /// reports call audio for its keeper. Never while a dictation captures.
    pub(super) fn watch_warm(&mut self, now: Instant) {
        let retrying: Vec<AudioObjectID> = self
            .engaged
            .iter()
            .filter(|(_, engaged)| engaged.retry_at.is_some())
            .map(|(&output, _)| output)
            .collect();
        let capturing = !super::may_reopen();
        let engaged: Vec<AudioObjectID> = self.engaged.keys().copied().collect();
        let stuck = self.stuck.clone();
        let ready: Vec<AudioObjectID> = self
            .warm
            .iter_mut()
            .filter(|(_, warm)| warm.pending)
            .filter(|(_, warm)| warm.next_try.is_none_or(|at| at <= now))
            .filter_map(|(&input, warm)| {
                let Some(output) = switches(warm.output) else {
                    // A keeper alone waits for a switch back still under way.
                    let switching_back =
                        warm.output.is_some_and(|output| engaged.contains(&output));
                    return (!switching_back).then_some(input);
                };
                if warm.engagement.is_some() {
                    return (hardware::profile(output) == Some(SCO)).then_some(input);
                }
                if capturing
                    || retrying.contains(&output)
                    || !hardware::stereo_hfp_allowed(output)
                    || hardware::is_running(output)
                    || (hardware::profile(output) == Some(SCO)
                        && !stale_call(input, output, &stuck))
                {
                    warm.idle_since = None;
                    return None;
                }
                let since = *warm.idle_since.get_or_insert(now);
                (now.saturating_duration_since(since) >= OUTPUT_IDLE_SETTLE).then(|| {
                    warm.idle_since = None;
                    input
                })
            })
            .collect();
        for input in ready {
            self.settle_warm(input);
        }
    }

    /// Switches a warm headset stuck in 24 kHz again: the keeper and the
    /// hold go, so `btfo = 0` lands, and the hold comes back on idle output.
    pub(super) fn recycle_warm(&mut self, output: AudioObjectID) -> bool {
        let mut recycled = false;
        for warm in self.warm.values_mut() {
            if warm.output == Some(output) && warm.engagement.is_some() {
                warm.let_go();
                warm.pending = true;
                recycled = true;
            }
        }
        recycled
    }

    /// Drops warm holds whose headset went away, and tells the dictation
    /// owner so it holds the headset again once it's back. A switched
    /// headset macOS blocks from Stereo HFP lets go and waits, as Airband
    /// disengages on `shal = 0`, so it switches cleanly once allowed again.
    pub(super) fn audit_warm(&mut self) {
        let before = self.warm.len();
        self.warm.retain(|&input, warm| {
            let alive = hardware::is_alive(input);
            if !alive {
                warm.let_go();
            }
            alive
        });
        for warm in self.warm.values_mut() {
            if warm.engagement.is_some()
                && switches(warm.output).is_some_and(|output| !hardware::stereo_hfp_allowed(output))
            {
                tracing::info!(
                    "macOS turned Stereo HFP off for the warm headset; letting go until it's allowed"
                );
                warm.let_go();
                warm.pending = true;
            }
        }
        if self.warm.len() != before {
            crate::dictation::audio::notify_policy_changed();
        }
    }
}
