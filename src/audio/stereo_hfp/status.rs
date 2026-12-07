//! Bluetooth audio's live status for High-quality AirPods audio: what the
//! headset is doing right now, as General › Bluetooth audio shows it.

use std::sync::Mutex;
use std::sync::atomic::{AtomicU8, AtomicU32, Ordering};
use std::time::{Duration, Instant};

use super::hardware;

/// High-quality AirPods audio's state right now.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Status {
    /// The setting is off.
    Off,
    /// On, and no headset is held in Stereo HFP: Hex isn't recording from
    /// one, or the warm microphone is parked.
    Idle,
    /// A headset is held in Stereo HFP at this sample rate, in kHz.
    Active { khz: u32 },
    /// Hex waits for playback to pause before switching the headset, since
    /// switching while it plays lands in 24 kHz.
    WaitingForPlayback,
    /// The headset settled in 24 kHz Low Stereo.
    LowStereo,
    /// A connected headset supports Stereo HFP, but macOS has it turned off
    /// (`shen` or `shal` reads 0), which a Bluetooth LE mouse macOS can't
    /// share the radio with usually causes.
    BlockedByMacos,
}

/// What the worker last published.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Live {
    Idle,
    Active(f64),
    WaitingForPlayback,
    LowStereo,
    Blocked,
}

static LIVE: AtomicU8 = AtomicU8::new(0);
static RATE_HZ: AtomicU32 = AtomicU32::new(0);

pub(super) fn set_status(live: Live) {
    let code = match live {
        Live::Idle => 0,
        Live::Active(rate) => {
            RATE_HZ.store(rate.round() as u32, Ordering::Release);
            1
        }
        Live::WaitingForPlayback => 2,
        Live::LowStereo => 3,
        Live::Blocked => 4,
    };
    LIVE.store(code, Ordering::Release);
}

/// The live status. Reads CoreAudio at most every few seconds, so a pane
/// may call it on every frame.
pub(crate) fn status() -> Status {
    if !crate::app_settings::airpods_high_quality() {
        return Status::Off;
    }
    match LIVE.load(Ordering::Acquire) {
        1 if blocked_by_macos() => Status::BlockedByMacos,
        1 => Status::Active {
            khz: (RATE_HZ.load(Ordering::Acquire) + 500) / 1000,
        },
        2 => Status::WaitingForPlayback,
        3 => Status::LowStereo,
        4 => Status::BlockedByMacos,
        _ if blocked_by_macos() => Status::BlockedByMacos,
        _ => Status::Idle,
    }
}

fn blocked_by_macos() -> bool {
    static CHECKED: Mutex<Option<(Instant, bool)>> = Mutex::new(None);
    const FRESH: Duration = Duration::from_secs(3);
    let mut checked = CHECKED.lock().unwrap_or_else(|error| error.into_inner());
    if let Some((at, blocked)) = *checked
        && at.elapsed() < FRESH
    {
        return blocked;
    }
    let blocked = hardware::stereo_hfp_blocked();
    *checked = Some((Instant::now(), blocked));
    blocked
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_active_rate_reads_back_in_whole_kilohertz() {
        set_status(Live::Active(48_000.0));
        assert_eq!(LIVE.load(Ordering::Acquire), 1);
        assert_eq!((RATE_HZ.load(Ordering::Acquire) + 500) / 1000, 48);
        set_status(Live::Idle);
    }
}
