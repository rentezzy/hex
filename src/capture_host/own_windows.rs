//! Hex's own windows: which a capture leaves out of its recording, and
//! which it looks through for clicks.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex};

use scrawl_capture::capture::OwnWindows;

/// Hex's windows a capture leaves out of its recording, one per role. A
/// capture reads them when it starts.
pub(super) static OWN_WINDOWS: Mutex<OwnWindowIds> = Mutex::new(OwnWindowIds {
    capsule: None,
    ink: None,
    picker: None,
    dims: [None; DIM_WINDOWS],
});

/// How many displays a Screenshots recording dims: one overlay each.
pub const DIM_WINDOWS: usize = 6;

/// The window holding each [`OwnWindow`] role.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct OwnWindowIds {
    pub(super) capsule: Option<u32>,
    pub(super) ink: Option<u32>,
    pub(super) picker: Option<u32>,
    pub(super) dims: [Option<u32>; DIM_WINDOWS],
}

impl OwnWindowIds {
    /// Every window held, which a recording leaves out.
    pub(super) fn excluded(self) -> Vec<u32> {
        let Self {
            capsule,
            ink,
            picker,
            dims,
        } = self;
        [capsule, ink, picker]
            .into_iter()
            .chain(dims)
            .flatten()
            .collect()
    }
}

/// The capsule's pill `[x, y, w, h]` in its panel's points while it shows.
pub(super) static CAPSULE_PILL: Mutex<Option<[f32; 4]>> = Mutex::new(None);
/// Bumped whenever the capsule's pill geometry, window id, or screen
/// placement changes, so the macOS ink overlay refreshes its hole without
/// polling the window list on every frame.
static CAPSULE_PILL_REV: AtomicU64 = AtomicU64::new(0);

/// Where the capsule's pill is in its panel while it shows, `None` when it
/// hides: the capsule's panel is far larger than the pill and lets clicks
/// through everywhere else.
pub fn set_capsule_pill(pill: Option<[f32; 4]>) {
    let mut slot = CAPSULE_PILL
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    if *slot != pill {
        *slot = pill;
        CAPSULE_PILL_REV.fetch_add(1, Ordering::Release);
    }
}

/// Notes that the capsule panel moved on screen (e.g. docked or switched
/// displays), so the ink overlay refreshes its hole over the pill.
pub fn capsule_pill_moved() {
    CAPSULE_PILL_REV.fetch_add(1, Ordering::Release);
}

/// Monotonic revision of the capsule pill's on-screen geometry.
#[cfg(target_os = "macos")]
pub fn capsule_pill_revision() -> u64 {
    CAPSULE_PILL_REV.load(Ordering::Acquire)
}

/// Whether the capsule currently reports a shown pill rect.
#[cfg(target_os = "macos")]
pub fn capsule_pill_shown() -> bool {
    CAPSULE_PILL
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .is_some()
}

/// The capsule's pill in its panel's points, while it shows.
#[cfg(target_os = "linux")]
pub fn capsule_pill() -> Option<[f32; 4]> {
    *CAPSULE_PILL
        .lock()
        .unwrap_or_else(|error| error.into_inner())
}

/// The capsule's pill on screen while it shows, `[x, y, w, h]` in global
/// points from the top left: where the ink leaves the pointer to the
/// capsule. Reads the window list, so call it when drawing starts or the
/// pill/target moves, not per frame.
#[cfg(target_os = "macos")]
pub fn capsule_pill_on_screen() -> Option<[f32; 4]> {
    let pill = (*CAPSULE_PILL
        .lock()
        .unwrap_or_else(|error| error.into_inner()))?;
    let window = OWN_WINDOWS
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .capsule?;
    let [x, y] = super::panel_origin(&scrawl_capture::windows::raw_windows(), window)?;
    Some([x as f32 + pill[0], y as f32 + pill[1], pill[2], pill[3]])
}

/// Which of Hex's windows a capture leaves out.
#[derive(Clone, Copy, Debug)]
pub enum OwnWindow {
    /// A panel far larger than the pill: click-through but for the pill
    /// ([`super::set_capsule_pill`]).
    Capsule,
    /// Click-through, so a click on it never counts as a click on Hex.
    Ink,
    /// The on-screen picker, hidden before the capture it starts records.
    Picker,
    /// A Screenshots recording's dim over display `n`: click-through, so a
    /// click on it is a click on what it dims.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    Dim(usize),
}

/// Leaves `window` out of every later capture's recording, replacing the
/// window that last held `role`. Rune makes the overlays' windows for each
/// show (#1315), so one made while a capture records joins it too.
pub fn exclude_window(role: OwnWindow, window: u32) {
    let mut own = OWN_WINDOWS
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let slot = match role {
        OwnWindow::Capsule => &mut own.capsule,
        OwnWindow::Ink => &mut own.ink,
        OwnWindow::Picker => &mut own.picker,
        OwnWindow::Dim(n) => match own.dims.get_mut(n) {
            Some(dim) => dim,
            None => return,
        },
    };
    let capsule_changed = matches!(role, OwnWindow::Capsule) && *slot != Some(window);
    *slot = Some(window);
    if capsule_changed {
        CAPSULE_PILL_REV.fetch_add(1, Ordering::Release);
    }
    let joined = own_windows_of(&own);
    drop(own);
    let Some(source) = super::ink_source() else {
        return;
    };
    for (ids, list) in [
        (&*source.telemetry.excluded_window_ids, joined.excluded),
        (&source.telemetry.passthrough_window_ids, joined.passthrough),
    ] {
        let mut ids = ids.lock().unwrap_or_else(|error| error.into_inner());
        for id in list {
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
    }
}

/// What a capture leaves out of its recording (every window Hex named) and
/// looks through for clicks: the ink overlay, and the capsule's panel, which
/// lets clicks through everywhere but its pill. Clicks on the pill never
/// reach the engine ([`super::CapsulePill`]).
pub(super) fn own_windows_of(own: &OwnWindowIds) -> OwnWindows {
    OwnWindows {
        excluded: own.excluded(),
        passthrough: [own.ink, own.capsule]
            .into_iter()
            .chain(own.dims)
            .flatten()
            .collect(),
        recorded: Arc::clone(&OWN_WINDOWS_RECORDED),
    }
}

/// `capture.show_overlays_in_recordings`: while set, a capture records every
/// window of Hex's, its overlays included. A recording capture follows a
/// change at once.
static OWN_WINDOWS_RECORDED: LazyLock<Arc<AtomicBool>> = LazyLock::new(Arc::default);

/// Lets captures record Hex's own windows, or leaves them out again.
pub fn record_own_windows(recorded: bool) {
    OWN_WINDOWS_RECORDED.store(recorded, Ordering::Release);
}

/// Whether screen recordings may show Hex's overlays, as last saved.
pub fn own_windows_recorded() -> bool {
    OWN_WINDOWS_RECORDED.load(Ordering::Acquire)
}
