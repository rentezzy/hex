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
//! Bluetooth microphone warm** (`keep_bluetooth_mic_warm`) on, Hex keeps the
//! Bluetooth input open across dictations so every utterance starts in `<100 ms`
//! without profile switching or spatial recentering, at the cost of keeping
//! headset audio quality active while open.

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
/// How often the warm headset checks the person's idle time and playback.
const WARM_CHECK_INTERVAL: Duration = Duration::from_secs(1);

/// Why a warm Bluetooth headset is let go for now.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Parked {
    /// The person has been away from the keyboard and mouse past the warm
    /// timeout, with nothing playing, as Airband's Idle Pause.
    Away,
    /// High-quality AirPods audio waits for playback to pause before the
    /// warm hold opens, so the switch never lands in 24 kHz.
    ForPlayback,
}

#[derive(Default)]
pub(super) struct BluetoothPolicy {
    deadline: Option<Instant>,
    last_output_check: Option<Instant>,
    parked: Option<Parked>,
    last_warm_check: Option<Instant>,
    #[cfg(test)]
    keep_warm: Option<bool>,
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

    /// Whether the warm headset is held open now: Keep Bluetooth microphone
    /// warm is on and nothing parks it.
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
    /// timeout with nothing playing, or while High-quality AirPods audio
    /// waits for playback to pause before a closed warm hold opens, and
    /// wakes the owner once either ends.
    pub(super) fn refresh_warm(&mut self, now: Instant, input_active: bool) {
        if !self.warm_chosen() {
            self.parked = None;
            return;
        }
        // A parked headset is looked at on every pass: the owner only passes
        // here when a command or the watch below wakes it, and a wake must
        // never be dropped.
        if self.parked.is_none()
            && self
                .last_warm_check
                .is_some_and(|at| now.saturating_duration_since(at) < WARM_CHECK_INTERVAL)
        {
            return;
        }
        self.last_warm_check = Some(now);
        let (idle, playing) = self.warm_probe();
        let away = crate::app_settings::bluetooth_warm_timeout()
            .is_some_and(|timeout| idle >= timeout)
            && !playing;
        let parked = if away {
            Some(Parked::Away)
        } else if !input_active && playing && crate::app_settings::airpods_high_quality() {
            Some(Parked::ForPlayback)
        } else {
            None
        };
        if parked != self.parked {
            tracing::info!(?parked, "the warm Bluetooth microphone's hold changed");
            self.parked = parked;
        }
        #[cfg(all(target_os = "macos", not(test)))]
        if let Some(parked) = self.parked {
            let until: fn() -> bool = match parked {
                Parked::Away => crate::audio::user_idle::returned,
                Parked::ForPlayback => {
                    || crate::microphone_activity::any_other_process_running_output() != Some(true)
                }
            };
            crate::audio::user_idle::wake_when(
                until,
                crate::dictation::audio::notify_policy_changed,
            );
        }
    }

    fn warm_probe(&self) -> (Duration, bool) {
        // Tests never read the machine's idle time or playback.
        #[cfg(test)]
        return self
            .warm_probe
            .as_ref()
            .map_or((Duration::ZERO, false), |probe| probe());
        #[cfg(all(target_os = "macos", not(test)))]
        return (
            crate::audio::user_idle::since_last_input(),
            crate::microphone_activity::any_other_process_running_output() == Some(true),
        );
        #[cfg(not(any(target_os = "macos", test)))]
        (Duration::ZERO, false)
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
        crate::app_settings::keep_bluetooth_mic_warm() && !warm_waits_for_playback(),
        bluetooth_lookup,
    )
}

/// Whether a warm headset starts closed because something plays: High-quality
/// AirPods audio switches only on idle output, so the warm hold opens at the
/// next pause instead of dropping the music into call audio at launch.
fn warm_waits_for_playback() -> bool {
    crate::app_settings::airpods_high_quality()
        && crate::microphone_activity::any_other_process_running_output() == Some(true)
}

pub(super) fn open_initial_input_with(
    device_override: Option<&str>,
    selection_revision: u64,
    selected_device: Option<&str>,
    release_while_idle: bool,
    keep_bluetooth_warm: bool,
    bluetooth_lookup: impl FnOnce(Option<&str>, Option<&str>) -> Option<String>,
) -> (RecoveringAudioInput, Option<String>) {
    if release_while_idle && !keep_bluetooth_warm {
        return (
            RecoveringAudioInput::closed(device_override, selection_revision, selected_device),
            None,
        );
    }
    // A warm headset starts closed as well when Turn off the mic when not
    // dictating is on, and the owner's first pass opens it: the warm choice
    // keeps a Bluetooth headset open, while any other microphone stays off.
    if (!keep_bluetooth_warm || release_while_idle)
        && let Some(name) = bluetooth_lookup(device_override, selected_device)
    {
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

impl super::Owner {
    /// Whether the input is let go between dictations: Turn off the mic
    /// when not dictating, except for a Bluetooth headset that Keep
    /// Bluetooth microphone warm holds. That narrower choice wins, or the
    /// warm hold would close after every dictation and the headset would
    /// switch in and out of Stereo HFP each time.
    pub(super) fn releases_idle(&self) -> bool {
        self.release_while_idle && !(self.is_bluetooth() && self.bluetooth_policy.keeps_warm())
    }

    pub(super) fn closes_for_bluetooth(&self) -> bool {
        self.is_bluetooth() && !self.bluetooth_policy.keeps_warm()
    }

    /// Whether ending or cancelling a capture on a Bluetooth microphone must
    /// sequence stream close / burst window before resuming paused media.
    pub(super) fn teardowns_bluetooth(&self) -> bool {
        self.is_bluetooth()
            && (!self.bluetooth_policy.keeps_warm() || self.releases_idle() || self.away)
    }

    pub(super) fn on_open_failed(&mut self, error: &str) {
        if !self.input.is_active() && (self.capture_sink_open() || !self.releases_while_idle()) {
            self.input.back_off_open_failure(error);
            self.state.recovering.store(true, Ordering::Release);
        }
        self.reconcile_input();
    }

    pub(super) fn after_selecting_microphone(&mut self, was_bluetooth: bool, device: Option<&str>) {
        if was_bluetooth
            && !self.releases_idle()
            && !self.away
            && self.input_idle()
            && !self.input.is_active()
        {
            if !self.bluetooth_policy.keeps_warm()
                && let Some(name) = crate::audio::bluetooth_idle_device(None, device)
            {
                *self
                    .state
                    .device_name
                    .lock()
                    .unwrap_or_else(|error| error.into_inner()) = name;
            } else {
                self.input.request_open();
            }
        }
    }

    fn bluetooth_idle_window(&self) -> Duration {
        if self.away
            || self.bluetooth_policy.parked()
            || self
                .bluetooth_policy
                .ends_stereo_hfp_with_dictation(self.input.holds_stereo_hfp())
        {
            return Duration::ZERO;
        }
        if !self.releases_idle() {
            return BLUETOOTH_BURST_WINDOW;
        }
        if self.bluetooth_policy.keeps_warm() {
            return self.linger.configured_window().unwrap_or(Duration::ZERO);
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
        let keep_bluetooth_warm = self.bluetooth_policy.keeps_warm();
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
                if self.is_bluetooth() && keep_bluetooth_warm && !self.capture_sink_open() {
                    self.input.request_open();
                } else {
                    self.input.request_recovery();
                    self.state.recovering.store(true, Ordering::Release);
                }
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
