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
use super::{Engagement, OUTPUT_IDLE_SETTLE, Outcome, Request, SCO, Worker, hardware, held, send};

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

/// The headset's output when High-quality AirPods audio switches it.
fn switches(output: Option<AudioObjectID>) -> Option<AudioObjectID> {
    output.filter(|&output| {
        crate::app_settings::airpods_high_quality() && hardware::stereo_hfp_supported(output)
    })
}

impl Worker {
    pub(super) fn warm(&mut self, input: AudioObjectID, output: Option<AudioObjectID>) {
        if let Some(mut old) = self.warm.remove(&input) {
            let switched = old.engagement.as_ref().and(old.output);
            old.let_go();
            // A hold replaced because the setting changed switches back
            // here, before a keeper can start on the input again: `btfo = 0`
            // is ignored while input runs.
            if let Some(output) = switched
                && !held(output)
            {
                self.release(output);
            }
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
        let ready: Vec<AudioObjectID> = self
            .warm
            .iter_mut()
            .filter(|(_, warm)| warm.pending)
            .filter(|(_, warm)| warm.next_try.is_none_or(|at| at <= now))
            .filter_map(|(&input, warm)| {
                let Some(output) = switches(warm.output) else {
                    return Some(input);
                };
                if warm.engagement.is_some() {
                    return (hardware::profile(output) == Some(SCO)).then_some(input);
                }
                if capturing
                    || retrying.contains(&output)
                    || !hardware::stereo_hfp_allowed(output)
                    || hardware::is_running(output)
                    || hardware::profile(output) == Some(SCO)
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
