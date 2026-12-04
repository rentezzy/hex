//! Bluetooth audio's status note for High-quality AirPods audio.

use std::sync::Mutex;
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::{Duration, Instant};

use super::hardware;

/// What Bluetooth audio's status note says about High-quality AirPods
/// audio right now.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Status {
    /// Nothing worth a note.
    Quiet,
    /// A connected headset supports Stereo HFP, but macOS has it turned
    /// off (`shen` or `shal` reads 0), which a Bluetooth LE mouse or
    /// keyboard macOS can't share the radio with usually causes.
    BlockedByMacos,
    /// Hex waits for playback to pause before switching the headset, since
    /// switching while it plays lands in 24 kHz.
    WaitingForPlayback,
    /// The headset settled in 24 kHz Low Stereo; Hex switches it again at
    /// the next pause in playback.
    LowStereo,
}

static STATUS: AtomicU8 = AtomicU8::new(0);

pub(super) fn set_status(status: Status) {
    STATUS.store(status as u8, Ordering::Release);
}

/// Bluetooth audio's status note. Reads CoreAudio at most every few seconds,
/// so a pane may call it on every frame.
pub(crate) fn status() -> Status {
    if !crate::app_settings::airpods_high_quality() {
        return Status::Quiet;
    }
    match STATUS.load(Ordering::Acquire) {
        2 => return Status::WaitingForPlayback,
        3 => return Status::LowStereo,
        _ => {}
    }
    if blocked_by_macos() {
        Status::BlockedByMacos
    } else {
        Status::Quiet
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
