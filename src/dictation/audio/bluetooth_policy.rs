//! Bluetooth microphone lifecycle and media-aware teardown for macOS dictation.
//!
//! Opening a Bluetooth input on macOS switches the headset out of stereo A2DP
//! into bidirectional hands-free call audio: `bluetoothd` claims paired AirPods
//! L2CAP / DoAP / AACP channels exclusively in user space
//! (`IOBluetoothDevice.openL2CAPChannelSync` is refused on system-owned PSMs,
//! and CoreAudio exposes no macOS equivalent of iOS 26's
//! `bluetoothHighQualityRecording`). By default startup leaves a Bluetooth
//! input closed, paused or active media closes it at `0 s` before resuming, and
//! a quiet room holds a `20 s` burst window. With **Bluetooth audio › Keep
//! Bluetooth microphone warm** (`keep_bluetooth_mic_warm`) on, Hex closes its
//! stream after each dictation as well, and holds the headset's input warm
//! the way Airband's InputKeeper does (`stereo_hfp::WarmHold`): a silent
//! IOProc with every stream off keeps the link running, in 48 kHz Stereo HFP
//! with High-quality AirPods audio, so the next dictation starts in under
//! 100 ms while macOS shows no microphone in use.

#[cfg(test)]
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::SyncSender;
use std::time::{Duration, Instant};

use crate::audio::recording_environment::RecordingEnvironmentSession;
use crate::audio::{CaptureInstant, RecoveringAudioInput};
use crate::dictation::Finish;
use crate::feedback;

/// Quiet post-dictation burst window for a Bluetooth microphone.
pub(super) const BLUETOOTH_BURST_WINDOW: Duration = Duration::from_secs(20);
const OUTPUT_POLL_INTERVAL: Duration = Duration::from_millis(500);
/// How long the warm headset must stay silent, once the person is away past
/// the warm timeout, before it is let go: a gap between tracks keeps it.
#[cfg(all(target_os = "macos", not(test)))]
const SILENCE_GRACE: Duration = Duration::from_secs(10);
/// How long a warm hold that could not be made waits before trying again.
const WARM_RETRY: Duration = Duration::from_secs(5);
/// How often the warm headset checks the person's idle time and playback.
const WARM_CHECK_INTERVAL: Duration = Duration::from_secs(1);

/// Why a warm Bluetooth headset is let go for now.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Parked {
    /// The person has been away from the keyboard and mouse past the warm
    /// timeout, with nothing playing, as Airband's Idle Pause.
    Away,
}

/// The warm hold on the headset's input.
enum WarmHandle {
    #[cfg(target_os = "macos")]
    #[cfg_attr(test, allow(dead_code))]
    Held(crate::audio::stereo_hfp::WarmHold),
    #[cfg(test)]
    Fake,
}

impl WarmHandle {
    fn alive(&self) -> bool {
        match self {
            #[cfg(target_os = "macos")]
            Self::Held(hold) => hold.alive(),
            #[cfg(test)]
            Self::Fake => true,
        }
    }
}

/// What a warm hold was made for. A changed High-quality AirPods audio
/// makes it again. A route change re-resolves the headset and makes it again
/// only for another device: the switch itself can fire device changes.
#[derive(Clone, Debug, Eq, PartialEq)]
struct WarmFor {
    route: u64,
    high_quality: bool,
    uid: Option<String>,
}

#[derive(Default)]
pub(super) struct BluetoothPolicy {
    deadline: Option<Instant>,
    last_output_check: Option<Instant>,
    parked: Option<Parked>,
    last_warm_check: Option<Instant>,
    warm: Option<(WarmHandle, WarmFor)>,
    /// When holding the headset warm last failed, such as while it is
    /// disconnected, so the owner doesn't look it up on every pass.
    warm_failed_at: Option<Instant>,
    /// Labs › Keep AirPods in stereo as the owner last saw it.
    stereo_enabled: Option<bool>,
    #[cfg(test)]
    keep_warm: Option<bool>,
    /// Tests hold a fake warm hold instead of a headset's.
    #[cfg(test)]
    fake_warm: bool,
    /// `(time since the last input, whether other output plays)`.
    #[cfg(test)]
    warm_probe: Option<Arc<dyn Fn() -> (Duration, bool) + Send + Sync>>,
    #[cfg(test)]
    stereo_hfp: Option<bool>,
    #[cfg(test)]
    probe: Option<Arc<dyn Fn() -> Option<bool> + Send + Sync>>,
}

impl BluetoothPolicy {
    pub(super) fn clear(&mut self) {
        self.deadline = None;
        self.last_output_check = None;
    }

    /// Whether the warm headset is held now: Keep Bluetooth microphone warm
    /// is on and nothing parks it.
    pub(super) fn keeps_warm(&self) -> bool {
        self.warm_chosen() && self.parked.is_none()
    }

    fn warm_chosen(&self) -> bool {
        #[cfg(test)]
        if let Some(keep_warm) = self.keep_warm {
            return keep_warm;
        }
        crate::app_settings::keep_bluetooth_mic_warm()
    }

    /// Whether the warm headset is let go for now.
    pub(super) fn parked(&self) -> bool {
        self.parked.is_some()
    }

    /// Parks the warm headset while the person is away past the warm
    /// timeout with nothing playing, and wakes the owner when that starts
    /// or ends: with its stream closed, the owner only runs on commands.
    pub(super) fn refresh_warm(&mut self, now: Instant, input_active: bool) {
        if !self.warm_chosen() {
            self.parked = None;
            return;
        }
        // Only a pass with a stream open, which comes every few milliseconds,
        // is throttled: with none open the owner passes here only when a
        // command or the watch below wakes it, and a wake must never be
        // dropped.
        if self.parked.is_none()
            && input_active
            && self
                .last_warm_check
                .is_some_and(|at| now.saturating_duration_since(at) < WARM_CHECK_INTERVAL)
        {
            return;
        }
        self.last_warm_check = Some(now);
        let (idle, playing) = self.warm_probe();
        let timeout = crate::app_settings::bluetooth_warm_timeout();
        let idle_past = timeout.is_some_and(|timeout| idle >= timeout);
        // A parked headset stays let go until the person is back, as
        // Airband's idle pause does. A held one goes only once its own output
        // is known to be silent; while no hold is registered yet it can't be
        // told, so it stays.
        let away = if self.parked.is_some() {
            idle_past
        } else {
            idle_past && playing == Some(false)
        };
        let parked = away.then_some(Parked::Away);
        if parked != self.parked {
            tracing::info!(
                ?parked,
                idle_s = idle.as_secs(),
                timeout_s = timeout.map(|timeout| timeout.as_secs()),
                headset_playing = ?playing,
                "the warm Bluetooth microphone's hold changed"
            );
            self.parked = parked;
        }
        #[cfg(all(target_os = "macos", not(test)))]
        {
            let until: fn() -> bool = if self.parked.is_some() {
                crate::audio::user_idle::returned
            } else {
                away_now
            };
            crate::audio::user_idle::wake_when(
                until,
                crate::dictation::audio::notify_policy_changed,
            );
        }
    }

    /// Whether a warm hold is in place and its headset still connected.
    /// Whether a warm hold is in place for the current setting, its headset
    /// still connected, and the route unchanged since it was made.
    pub(super) fn warm_held(&self) -> bool {
        self.warm.as_ref().is_some_and(|(hold, made_for)| {
            hold.alive()
                && made_for.high_quality == crate::app_settings::airpods_high_quality()
                && made_for.route == crate::audio::input_route_generation()
        })
    }

    /// After a route change, keeps a live hold whose headset the input still
    /// resolves to, and says whether it did.
    fn keep_warm_for(&mut self, uid: Option<&str>) -> bool {
        let Some((hold, made_for)) = self.warm.as_mut() else {
            return false;
        };
        let same = hold.alive()
            && made_for.high_quality == crate::app_settings::airpods_high_quality()
            && made_for.uid.as_deref() == uid;
        if same {
            made_for.route = crate::audio::input_route_generation();
        }
        same
    }

    /// Holds the headset `input` uses warm. Tests never touch a headset:
    /// they hold a fake hold, or none.
    fn hold_warm(&mut self, input: &RecoveringAudioInput) {
        if self
            .warm_failed_at
            .is_some_and(|at| at.elapsed() < WARM_RETRY)
        {
            return;
        }
        self.hold_warm_now(input);
        self.warm_failed_at = self.warm.is_none().then(Instant::now);
        #[cfg(all(target_os = "macos", not(test)))]
        if self.warm.is_none() {
            wake_after(WARM_RETRY);
        }
    }

    fn hold_warm_now(&mut self, input: &RecoveringAudioInput) {
        #[cfg(test)]
        let uid: Option<String> = {
            let _ = input;
            None
        };
        #[cfg(all(target_os = "macos", not(test)))]
        let uid = {
            crate::audio::watch_input_devices();
            input.warm_uid()
        };
        #[cfg(not(any(target_os = "macos", test)))]
        let uid: Option<String> = {
            let _ = input;
            None
        };
        if self.keep_warm_for(uid.as_deref()) {
            return;
        }
        // A hold made for another headset or setting goes before the new one.
        self.warm = None;
        let made_for = WarmFor {
            route: crate::audio::input_route_generation(),
            high_quality: crate::app_settings::airpods_high_quality(),
            uid: uid.clone(),
        };
        #[cfg(test)]
        {
            self.warm = self.fake_warm.then_some((WarmHandle::Fake, made_for));
        }
        #[cfg(all(target_os = "macos", not(test)))]
        {
            self.warm = uid
                .as_deref()
                .and_then(crate::audio::stereo_hfp::hold_warm)
                .map(|hold| (WarmHandle::Held(hold), made_for));
        }
    }

    /// Lets the warm headset go.
    pub(super) fn drop_warm(&mut self) {
        self.warm_failed_at = None;
        if self.warm.take().is_some() {
            tracing::info!("let go of the warm Bluetooth microphone");
        }
    }

    /// The time since the last input, and whether the warm headset's own
    /// output plays (`None` while no warm hold is registered).
    fn warm_probe(&self) -> (Duration, Option<bool>) {
        // Tests never read the machine's idle time or playback.
        #[cfg(test)]
        return self
            .warm_probe
            .as_ref()
            .map_or((Duration::ZERO, Some(false)), |probe| {
                let (idle, playing) = probe();
                (idle, Some(playing))
            });
        #[cfg(all(target_os = "macos", not(test)))]
        return (
            crate::audio::user_idle::since_last_input(),
            crate::audio::stereo_hfp::warm_headset_playing(),
        );
        #[cfg(not(any(target_os = "macos", test)))]
        (Duration::ZERO, None)
    }

    /// Whether closing the microphone must also end Stereo HFP at once:
    /// Labs › High-quality AirPods audio holds the headset in 48 kHz stereo
    /// only while dictating, unless Keep Bluetooth microphone warm is on, so
    /// no burst window keeps it out of A2DP music audio. `holds` is whether
    /// dictation's own input holds Stereo HFP; a meeting holding another
    /// headset leaves dictation's window alone.
    pub(super) fn ends_stereo_hfp_with_dictation(&self, holds: bool) -> bool {
        if self.keeps_warm() {
            return false;
        }
        #[cfg(test)]
        if let Some(engaged) = self.stereo_hfp {
            return engaged;
        }
        holds
    }

    pub(super) fn other_output_running(&mut self, now: Instant) -> bool {
        self.last_output_check = Some(now);
        #[cfg(test)]
        if let Some(probe) = &self.probe {
            return probe() == Some(true);
        }
        crate::microphone_activity::any_other_process_running_output() == Some(true)
    }

    pub(super) fn arm(&mut self, now: Instant, window: Duration) {
        self.deadline = Some(now + window);
        self.last_output_check = Some(now);
    }

    pub(super) fn may_close_when_idle(&mut self, now: Instant, window: Duration) -> bool {
        if window.is_zero() {
            self.clear();
            return true;
        }
        let due_poll = self.deadline.is_none()
            || self
                .last_output_check
                .is_none_or(|at| now.saturating_duration_since(at) >= OUTPUT_POLL_INTERVAL);
        if due_poll && self.other_output_running(now) {
            self.clear();
            return true;
        }
        let deadline = (*self.deadline.get_or_insert(now + window)).min(now + window);
        self.deadline = Some(deadline);
        if now >= deadline {
            self.clear();
            return true;
        }
        false
    }

    #[cfg(test)]
    pub(super) fn set_keep_warm_for_test(&mut self, keep_warm: Option<bool>) {
        self.keep_warm = keep_warm;
    }

    #[cfg(test)]
    pub(super) fn set_fake_warm_for_test(&mut self) {
        self.fake_warm = true;
    }

    #[cfg(test)]
    pub(super) fn warm_held_for_test(&self) -> bool {
        self.warm.is_some()
    }

    #[cfg(test)]
    pub(super) fn set_warm_probe_for_test(
        &mut self,
        probe: impl Fn() -> (Duration, bool) + Send + Sync + 'static,
    ) {
        self.warm_probe = Some(Arc::new(probe));
        self.last_warm_check = None;
    }

    #[cfg(test)]
    pub(super) fn set_stereo_hfp_for_test(&mut self, engaged: Option<bool>) {
        self.stereo_hfp = engaged;
    }

    #[cfg(test)]
    pub(super) fn set_output_probe_for_test(
        &mut self,
        probe: impl Fn() -> Option<bool> + Send + Sync + 'static,
    ) {
        self.probe = Some(Arc::new(probe));
    }
}

pub(super) fn open_initial_input(
    device_override: Option<&str>,
    selection_revision: u64,
    selected_device: Option<&str>,
    release_while_idle: bool,
    bluetooth_lookup: impl FnOnce(Option<&str>, Option<&str>) -> Option<String>,
) -> (RecoveringAudioInput, Option<String>) {
    open_initial_input_with(
        device_override,
        selection_revision,
        selected_device,
        release_while_idle,
        crate::app_settings::keep_bluetooth_mic_warm(),
        bluetooth_lookup,
    )
}

/// Wakes the dictation owner once `after` has passed, so a warm hold that
/// could not be made is tried again with no stream open to tick the owner.
#[cfg(all(target_os = "macos", not(test)))]
fn wake_after(after: Duration) {
    use std::sync::atomic::AtomicBool;
    static WAITING: AtomicBool = AtomicBool::new(false);
    if WAITING.swap(true, Ordering::AcqRel) {
        return;
    }
    let spawned = std::thread::Builder::new()
        .name("hex-warm-retry".into())
        .spawn(move || {
            std::thread::sleep(after);
            WAITING.store(false, Ordering::Release);
            crate::dictation::audio::notify_policy_changed();
        });
    if spawned.is_err() {
        WAITING.store(false, Ordering::Release);
    }
}

/// Whether the person is away past the warm timeout while the warm headset
/// has been silent for [`SILENCE_GRACE`], which the watch wakes the owner
/// for. Airband rides over the gap between two tracks the same way. Only a
/// registered warm hold counts: with none, or Keep warm off, nobody is away.
#[cfg(all(target_os = "macos", not(test)))]
fn away_now() -> bool {
    use std::sync::Mutex;
    use std::sync::atomic::AtomicBool;
    static SILENT_SINCE: Mutex<Option<Instant>> = Mutex::new(None);
    static DEFERRED: AtomicBool = AtomicBool::new(false);
    let reset = || {
        *SILENT_SINCE
            .lock()
            .unwrap_or_else(|error| error.into_inner()) = None;
    };
    if !crate::app_settings::keep_bluetooth_mic_warm() {
        reset();
        return false;
    }
    let Some(timeout) = crate::app_settings::bluetooth_warm_timeout() else {
        reset();
        return false;
    };
    let idle = crate::audio::user_idle::since_last_input();
    if idle < timeout {
        reset();
        DEFERRED.store(false, Ordering::Release);
        return false;
    }
    match crate::audio::stereo_hfp::warm_headset_playing() {
        None => {
            reset();
            false
        }
        Some(true) => {
            reset();
            if !DEFERRED.swap(true, Ordering::AcqRel) {
                tracing::info!(
                    idle_s = idle.as_secs(),
                    timeout_s = timeout.as_secs(),
                    "away past the warm timeout, but the headset is playing; keeping it held"
                );
            }
            false
        }
        Some(false) => {
            let mut since = SILENT_SINCE
                .lock()
                .unwrap_or_else(|error| error.into_inner());
            let silent = since.get_or_insert_with(Instant::now).elapsed() >= SILENCE_GRACE;
            if silent {
                *since = None;
                DEFERRED.store(false, Ordering::Release);
                tracing::info!(
                    idle_s = idle.as_secs(),
                    timeout_s = timeout.as_secs(),
                    "away past the warm timeout with the headset silent"
                );
            }
            silent
        }
    }
}

pub(super) fn open_initial_input_with(
    device_override: Option<&str>,
    selection_revision: u64,
    selected_device: Option<&str>,
    release_while_idle: bool,
    keep_bluetooth_warm: bool,
    bluetooth_lookup: impl FnOnce(Option<&str>, Option<&str>) -> Option<String>,
) -> (RecoveringAudioInput, Option<String>) {
    // A Bluetooth headset starts closed, warm or not: a warm one is held by
    // its keeper, with no stream open.
    let _ = keep_bluetooth_warm;
    if let Some(name) = bluetooth_lookup(device_override, selected_device) {
        let input = RecoveringAudioInput::closed_for_bluetooth(
            device_override,
            selection_revision,
            selected_device,
        );
        return (input, Some(name));
    }
    if release_while_idle {
        return (
            RecoveringAudioInput::closed(device_override, selection_revision, selected_device),
            None,
        );
    }
    (
        RecoveringAudioInput::open(device_override, selection_revision, selected_device),
        None,
    )
}

#[cfg(target_os = "macos")]
fn stereo_hfp_engaged(input: &RecoveringAudioInput) -> bool {
    input
        .device_uid()
        .is_some_and(crate::audio::airpods_stereo::is_engaged_for_uid)
}

#[cfg(not(target_os = "macos"))]
fn stereo_hfp_engaged(_input: &RecoveringAudioInput) -> bool {
    false
}

impl super::Owner {
    /// Whether the input is let go between dictations: Turn off the mic
    /// when not dictating, except for a Bluetooth headset that Keep
    /// Bluetooth microphone warm holds. That narrower choice wins, or the
    /// warm hold would close after every dictation and the headset would
    /// switch in and out of Stereo HFP each time.
    pub(super) fn releases_idle(&self) -> bool {
        self.release_while_idle && !(self.is_bluetooth() && self.bluetooth_policy.keeps_warm())
    }

    /// Whether idle input closes: Turn off the mic, the person away, or Bluetooth.
    pub(super) fn releases_while_idle(&self) -> bool {
        self.releases_idle() || self.away || self.closes_for_bluetooth()
    }

    /// One pass before waiting for commands: a warm Bluetooth headset that
    /// starts closed opens here, and a parked one starts its watch.
    pub(super) fn reconcile_before_commands(&mut self) {
        self.reconcile_input();
    }

    /// A Bluetooth stream closes once capture is idle, warm or not: a warm
    /// headset is held by its keeper instead, so macOS shows no microphone in
    /// use between dictations.
    pub(super) fn closes_for_bluetooth(&self) -> bool {
        self.is_bluetooth()
    }

    /// Holds a warm Bluetooth headset while Keep Bluetooth microphone warm
    /// wants it and the person is here, and lets it go otherwise.
    pub(super) fn reconcile_warm_hold(&mut self) {
        let wanted =
            self.input.saved_is_bluetooth() && self.bluetooth_policy.keeps_warm() && !self.away;
        if !wanted {
            self.bluetooth_policy.drop_warm();
            return;
        }
        if self.bluetooth_policy.warm_held() {
            return;
        }
        self.bluetooth_policy.hold_warm(&self.input);
    }

    /// Whether ending or cancelling a capture on a Bluetooth microphone must
    /// sequence stream close / burst window before resuming paused media.
    /// While Stereo HFP holds the headset, closing Hex's stream would not
    /// return it to A2DP anyway, so keep the stop tone and skip the burst.
    pub(super) fn teardowns_bluetooth(&self) -> bool {
        if stereo_hfp_engaged(&self.input) {
            return false;
        }
        self.is_bluetooth()
    }

    pub(super) fn on_open_failed(&mut self, error: &str) {
        if !self.input.is_active() && (self.capture_sink_open() || !self.releases_while_idle()) {
            self.input.back_off_open_failure(error);
            self.state.recovering.store(true, Ordering::Release);
        }
        self.reconcile_input();
    }

    pub(super) fn after_selecting_microphone(&mut self, was_bluetooth: bool, device: Option<&str>) {
        // The warm hold follows the newly selected microphone.
        self.bluetooth_policy.drop_warm();
        if self.away || !self.input_idle() || self.input.is_active() {
            return;
        }
        let bluetooth = crate::audio::bluetooth_idle_device(None, device);
        self.input.set_selected_bluetooth(bluetooth.is_some());
        if let Some(name) = bluetooth {
            *self
                .state
                .device_name
                .lock()
                .unwrap_or_else(|error| error.into_inner()) = name;
        } else if was_bluetooth && !self.release_while_idle {
            self.input.request_open();
        }
    }

    fn bluetooth_idle_window(&self) -> Duration {
        // A warm headset's keeper holds the link, so its stream closes as
        // soon as the dictation ends.
        if self.away
            || self.bluetooth_policy.parked()
            || self.bluetooth_policy.keeps_warm()
            || self
                .bluetooth_policy
                .ends_stereo_hfp_with_dictation(self.input.holds_stereo_hfp())
        {
            return Duration::ZERO;
        }
        if !self.releases_idle() {
            return BLUETOOTH_BURST_WINDOW;
        }
        self.linger
            .configured_window()
            .map_or(Duration::ZERO, |window| window.min(BLUETOOTH_BURST_WINDOW))
    }

    pub(super) fn finish_capture(
        &mut self,
        at: CaptureInstant,
        tail: Duration,
        reply: SyncSender<Finish>,
    ) {
        crate::audio::airpods_stereo::note_dictation_activity();
        self.capture.limit_stream_to(at, tail);
        self.drain_through(at);
        let bluetooth = self.teardowns_bluetooth();
        let announced = matches!(self.slot, super::CaptureSlot::Recording { .. })
            && !tail.is_zero()
            && self.capture.would_transcribe(at);
        if !bluetooth && announced {
            self.capture
                .end_recording_environment_then(feedback::deferred_stop());
        }
        let tone = if bluetooth {
            Duration::ZERO
        } else {
            feedback::stop_tone_length()
        };
        let (tail, deferred) = if announced {
            self.drain_tail(at, tone)
        } else {
            (tail, None)
        };
        self.capture.apply_suppression_report();
        let environment = bluetooth
            .then(|| self.capture.take_recording_environment())
            .flatten();
        let mut finish = match self.slot {
            super::CaptureSlot::Pending(_) => {
                if !self.capture_sink_open() {
                    self.input.cancel_open();
                }
                Finish::Discard
            }
            super::CaptureSlot::Recording { .. } => self.capture.finish_with_tail(at, tail),
            super::CaptureSlot::Idle => Finish::Discard,
        };
        crate::audio::airpods_stereo::note_dictation_finished();
        self.leave();
        if bluetooth {
            self.teardown_bluetooth_environment(environment, announced);
        }
        if let Finish::Transcribe(clip) = &mut finish {
            clip.set_source(self.clip_source());
            if clip.is_digital_silence() {
                self.reopen_silent_stream();
            }
        }
        let _ = reply.send(finish);
        if let Some(event) = deferred {
            self.handle_input(event);
        }
    }

    pub(super) fn teardown_bluetooth_environment(
        &mut self,
        environment: Option<RecordingEnvironmentSession>,
        announced: bool,
    ) {
        let now = Instant::now();
        let paused_media = environment
            .as_ref()
            .is_some_and(RecordingEnvironmentSession::paused_media);
        let window = self.bluetooth_idle_window();
        let close_now = paused_media
            || self.away
            || window.is_zero()
            || (!self.bluetooth_policy.keeps_warm()
                && self.bluetooth_policy.other_output_running(now));
        if !self.capture_sink_open() {
            if close_now {
                self.linger.clear();
                self.bluetooth_policy.clear();
                if self.input.is_active() {
                    self.close_input();
                }
            } else if self.input.is_open() {
                if self.closes_for_bluetooth() {
                    self.bluetooth_policy.arm(now, window);
                } else {
                    let _ = self.linger.may_close(now, false);
                }
            }
        }
        match (environment, announced) {
            (Some(session), true) => session.end_then(feedback::deferred_stop()),
            (None, true) => feedback::deferred_stop()(),
            (Some(session), false) => drop(session),
            (None, false) => {}
        }
    }

    pub(super) fn reconcile_input_at(&mut self, now: Instant) {
        if self.is_bluetooth() {
            self.bluetooth_policy
                .refresh_warm(now, self.input.is_active());
        }
        self.reconcile_warm_hold();
        let stereo = crate::labs::airpods_stereo();
        if self.input_idle() {
            let changed = self
                .bluetooth_policy
                .stereo_enabled
                .replace(stereo)
                .is_some_and(|previous| previous != stereo);
            // Release the stream admission before changing profiles. An active
            // dictation keeps its stream until its normal finish path.
            if changed && self.is_bluetooth() && self.input.is_active() {
                self.close_input();
            }
        }
        self.input
            .request_voice_isolation(crate::labs::voice_isolation(), self.input_idle());
        let releases_idle = self.releases_idle();
        if self.capture_sink_open()
            || (!self.closes_for_bluetooth() && !releases_idle && !self.away)
        {
            if releases_idle || self.away {
                self.linger.may_close(now, true);
            }
            self.bluetooth_policy.clear();
            if !self.input.is_active() {
                self.input.request_recovery();
                self.state.recovering.store(true, Ordering::Release);
            }
            self.note_open();
            return;
        }
        let busy = !self.capture_idle();
        if !self.closes_for_bluetooth() {
            if self.input.is_active() && ((self.away && !busy) || self.linger.may_close(now, busy))
            {
                self.linger.clear();
                self.close_input();
            }
        } else if busy {
            self.linger.may_close(now, true);
            self.bluetooth_policy.clear();
        } else if self.input.is_active() {
            let window = self.bluetooth_idle_window();
            if !self.input.is_open()
                || self.away
                || self.bluetooth_policy.may_close_when_idle(now, window)
            {
                self.linger.clear();
                self.bluetooth_policy.clear();
                self.close_input();
            }
        }
        self.note_open();
    }
}

#[cfg(test)]
mod tests;
