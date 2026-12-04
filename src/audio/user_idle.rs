//! How long since the person last typed, clicked, moved the pointer, or
//! scrolled, from the HID system's event source (macOS). Bluetooth audio's
//! warm timeout lets a warm headset go once this passes the chosen time.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn CGEventSourceSecondsSinceLastEventType(state_id: i32, event_type: u32) -> f64;
}

/// `kCGEventSourceStateHIDSystemState`: hardware input only, never events
/// apps post.
const HID_SYSTEM_STATE: i32 = 1;
/// `kCGAnyInputEventType`.
const ANY_INPUT: u32 = u32::MAX;
/// How often a parked warm headset checks whether it may be held again.
#[cfg_attr(test, allow(dead_code))]
const WATCH_POLL: Duration = Duration::from_secs(1);
/// Input this recent means the person is back.
#[cfg_attr(test, allow(dead_code))]
const RETURNED_WITHIN: Duration = Duration::from_secs(3);

/// The time since the last keyboard, mouse, trackpad, or scroll input. A
/// reading CoreGraphics can't give (before any input, it may report
/// `DBL_MAX`) counts as none.
pub(crate) fn since_last_input() -> Duration {
    // SAFETY: a plain CoreGraphics query with constant arguments.
    let seconds = unsafe { CGEventSourceSecondsSinceLastEventType(HID_SYSTEM_STATE, ANY_INPUT) };
    Duration::try_from_secs_f64(seconds).unwrap_or(Duration::ZERO)
}

/// Whether the person used the keyboard or mouse in the last few seconds.
#[cfg_attr(test, allow(dead_code))]
pub(crate) fn returned() -> bool {
    since_last_input() < RETURNED_WITHIN
}

#[cfg_attr(test, allow(dead_code))]
static WATCHING: AtomicBool = AtomicBool::new(false);
/// What the running watch waits for; the latest call replaces it, so a
/// headset parked for another reason waits for the right thing.
#[cfg_attr(test, allow(dead_code))]
static UNTIL: Mutex<Option<fn() -> bool>> = Mutex::new(None);

/// Calls `wake` once, from a background thread, as soon as `until` holds, so
/// an owner that parked a warm headset reconciles. One watch runs at a time;
/// a later call changes what it waits for.
#[cfg_attr(test, allow(dead_code))]
pub(crate) fn wake_when(until: fn() -> bool, wake: fn()) {
    *UNTIL.lock().unwrap_or_else(|error| error.into_inner()) = Some(until);
    if WATCHING.swap(true, Ordering::AcqRel) {
        return;
    }
    let spawned = std::thread::Builder::new()
        .name("hex-user-idle".into())
        .spawn(move || {
            loop {
                let until = *UNTIL.lock().unwrap_or_else(|error| error.into_inner());
                if until.is_none_or(|until| until()) {
                    break;
                }
                std::thread::sleep(WATCH_POLL);
            }
            WATCHING.store(false, Ordering::Release);
            wake();
        });
    if spawned.is_err() {
        WATCHING.store(false, Ordering::Release);
    }
}
