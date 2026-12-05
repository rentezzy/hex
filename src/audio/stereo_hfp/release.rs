//! Switching a headset back from Stereo HFP to A2DP, in Airband's order:
//! wait for input IO to stop, `btfo = 0`, then wait for the headset to leave
//! call audio, retrying while another app holds the microphone.

use std::time::Instant;

use objc2_core_audio::AudioObjectID;

use super::{
    A2DP, A2DP_WAIT, Format, HeadsetVolumes, INPUT_IDLE_WAIT, RELEASE_ATTEMPTS, RETRY, SCO, SETTLE,
    Worker, hardware, poll,
};

impl Worker {
    pub(super) fn release(&mut self, output: AudioObjectID) {
        let Some(input) = self.engaged.get(&output).map(|engaged| engaged.input) else {
            return;
        };
        if !hardware::is_alive(output) {
            self.forget(output);
            return;
        }
        // `btfo = 0` is ignored while any input IO runs. Another app's
        // microphone can hold the headset for as long as it likes, so this
        // wait is retried without a limit.
        if hardware::has_input(input) && !poll(INPUT_IDLE_WAIT, || !hardware::is_running(input)) {
            tracing::info!(
                "another app is using the headset's microphone; switching it back to A2DP later"
            );
            self.retry_later(output);
            return;
        }
        std::thread::sleep(SETTLE);
        let target = self.volume.before_release(&HeadsetVolumes, output);
        let status = hardware::set_format(output, Format::A2dp);
        if status != 0 {
            tracing::warn!(status, "the headset refused to switch back to A2DP");
            self.release_failed(output);
            return;
        }
        // Any profile but call audio means the headset left it, whether
        // for A2DP or another profile the plugin chose.
        if !poll(A2DP_WAIT, || {
            !hardware::is_alive(output)
                || hardware::profile(output).is_some_and(|profile| profile != SCO)
        }) {
            tracing::info!("the headset is still in call audio after switching back");
            self.release_failed(output);
            return;
        }
        self.remove(output);
        if hardware::profile(output) == Some(A2DP) {
            self.volume
                .after_release(&HeadsetVolumes, output, target, Instant::now());
        } else {
            self.volume.forget(output);
        }
        tracing::info!("the headset switched back from Stereo HFP");
    }

    pub(super) fn retry_later(&mut self, output: AudioObjectID) {
        if let Some(engaged) = self.engaged.get_mut(&output) {
            engaged.retry_at = Some(Instant::now() + RETRY);
        }
    }

    pub(super) fn release_failed(&mut self, output: AudioObjectID) {
        let Some(engaged) = self.engaged.get_mut(&output) else {
            return;
        };
        engaged.failed_releases += 1;
        if engaged.failed_releases >= RELEASE_ATTEMPTS {
            tracing::warn!(
                attempts = RELEASE_ATTEMPTS,
                "the headset would not leave Stereo HFP; leaving it as it is"
            );
            self.forget(output);
        } else {
            self.retry_later(output);
        }
    }
}
