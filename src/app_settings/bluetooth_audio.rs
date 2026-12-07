//! General › Bluetooth audio, graduated from Labs on macOS:
//! `airpods_high_quality` holds AirPods Pro 2, AirPods 4, and later in 48 kHz
//! Stereo HFP while Hex records from them, `keep_bluetooth_mic_warm` keeps a
//! Bluetooth dictation microphone open between dictations, and
//! `bluetooth_warm_timeout_minutes` lets a warm headset go once the person has
//! been away from the keyboard and mouse that long with nothing playing.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::Duration;

use super::AppSettings;

/// The warm timeouts Bluetooth audio offers, in minutes; `0` is Never.
pub const BLUETOOTH_WARM_TIMEOUT_MINUTES: [u32; 4] = [5, 10, 30, 0];

/// Ten minutes, as Airband defaults its Idle Pause.
pub(super) const fn default_bluetooth_warm_timeout_minutes() -> u32 {
    10
}

/// The two Labs switches move to their own settings once, keeping what was
/// chosen there.
pub(super) const BLUETOOTH_AUDIO_GRADUATION_MIGRATION: &str = "bluetooth-audio-graduation";

static AIRPODS_HIGH_QUALITY: AtomicBool = AtomicBool::new(false);
static KEEP_BLUETOOTH_MIC_WARM: AtomicBool = AtomicBool::new(false);
static WARM_TIMEOUT_MINUTES: AtomicU32 = AtomicU32::new(default_bluetooth_warm_timeout_minutes());
static LOADED: AtomicBool = AtomicBool::new(false);

pub(crate) fn apply_bluetooth_audio(settings: &AppSettings) {
    let airpods_before = AIRPODS_HIGH_QUALITY.swap(settings.airpods_high_quality, Ordering::AcqRel);
    let warm_before =
        KEEP_BLUETOOTH_MIC_WARM.swap(settings.keep_bluetooth_mic_warm, Ordering::AcqRel);
    let timeout_before =
        WARM_TIMEOUT_MINUTES.swap(settings.bluetooth_warm_timeout_minutes, Ordering::AcqRel);
    let loaded = LOADED.swap(true, Ordering::AcqRel);
    let airpods_changed = loaded && airpods_before != settings.airpods_high_quality;
    let warm_changed = loaded
        && (warm_before != settings.keep_bluetooth_mic_warm
            || timeout_before != settings.bluetooth_warm_timeout_minutes);
    // Turning High-quality AirPods audio on or off changes which input
    // System default resolves to, and whether an open headset's stream
    // still matches, so inputs resolve again.
    #[cfg(target_os = "macos")]
    {
        if airpods_changed {
            // Keep AirPods in stereo stands down while this is on, and
            // `labs::apply` ran before this flag changed.
            crate::audio::airpods_stereo::reconcile();
            crate::audio::notify_input_route_changed();
        }
        if airpods_changed || warm_changed {
            crate::dictation::audio::notify_policy_changed();
        }
    }
    #[cfg(not(target_os = "macos"))]
    let _ = (airpods_changed, warm_changed);
}

/// Whether High-quality AirPods audio is on (macOS).
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn airpods_high_quality() -> bool {
    AIRPODS_HIGH_QUALITY.load(Ordering::Acquire)
}

/// Whether Keep Bluetooth microphone warm is on (macOS).
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn keep_bluetooth_mic_warm() -> bool {
    KEEP_BLUETOOTH_MIC_WARM.load(Ordering::Acquire)
}

/// How long the person may be away from the keyboard and mouse, with
/// nothing playing, before a warm Bluetooth headset is let go. `None` is
/// Never. A value outside [`BLUETOOTH_WARM_TIMEOUT_MINUTES`] (a hand-edited
/// file) reads as the default rather than guessing.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn bluetooth_warm_timeout() -> Option<Duration> {
    timeout_for(WARM_TIMEOUT_MINUTES.load(Ordering::Acquire))
}

fn timeout_for(minutes: u32) -> Option<Duration> {
    let minutes = if BLUETOOTH_WARM_TIMEOUT_MINUTES.contains(&minutes) {
        minutes
    } else {
        default_bluetooth_warm_timeout_minutes()
    };
    (minutes != 0).then(|| Duration::from_secs(u64::from(minutes) * 60))
}

impl AppSettings {
    /// A `labs.airpods_high_quality` or `labs.keep_bluetooth_mic_warm` saved
    /// while they were Labs reads into the graduated settings once. A later
    /// choice sticks, and the Labs keys are never written again.
    pub(super) fn migrate_bluetooth_audio_labs(&mut self) {
        if !self.has_migration(BLUETOOTH_AUDIO_GRADUATION_MIGRATION) {
            self.airpods_high_quality |= self.labs.airpods_high_quality == Some(true);
            self.keep_bluetooth_mic_warm |= self.labs.keep_bluetooth_mic_warm == Some(true);
            self.migrations
                .push(BLUETOOTH_AUDIO_GRADUATION_MIGRATION.into());
        }
        self.labs.airpods_high_quality = None;
        self.labs.keep_bluetooth_mic_warm = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bluetooth_audio_defaults_off_with_a_ten_minute_warm_timeout() {
        let settings = AppSettings::default();
        assert!(!settings.airpods_high_quality);
        assert!(!settings.keep_bluetooth_mic_warm);
        assert_eq!(settings.bluetooth_warm_timeout_minutes, 10);
        assert_eq!(timeout_for(10), Some(Duration::from_secs(600)));
    }

    #[test]
    fn never_and_hand_edited_timeouts_read_as_expected() {
        assert_eq!(timeout_for(0), None);
        assert_eq!(timeout_for(5), Some(Duration::from_secs(300)));
        assert_eq!(timeout_for(30), Some(Duration::from_secs(1800)));
        assert_eq!(timeout_for(7), Some(Duration::from_secs(600)));
    }

    #[test]
    fn the_graduated_labs_switches_carry_over_once() {
        let mut settings = AppSettings::default();
        assert!(
            settings.has_migration(BLUETOOTH_AUDIO_GRADUATION_MIGRATION),
            "new settings never had the Labs switches"
        );
        settings.migrations.clear();
        settings.labs.airpods_high_quality = Some(true);
        settings.labs.keep_bluetooth_mic_warm = Some(true);
        settings.migrate_bluetooth_audio_labs();
        assert!(settings.airpods_high_quality);
        assert!(settings.keep_bluetooth_mic_warm);
        assert_eq!(settings.labs.airpods_high_quality, None);

        settings.airpods_high_quality = false;
        settings.labs.airpods_high_quality = Some(true);
        settings.migrate_bluetooth_audio_labs();
        assert!(
            !settings.airpods_high_quality,
            "a choice made after graduating sticks"
        );
    }
}
