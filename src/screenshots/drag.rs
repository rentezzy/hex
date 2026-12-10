//! Whether an area drag is in progress in the unified picker (macOS): the
//! session tap reads it to leave keys alone while one is.

use std::sync::atomic::{AtomicBool, Ordering};

static PICKER_DRAGGING: AtomicBool = AtomicBool::new(false);

pub(super) fn set_dragging(dragging: bool) {
    PICKER_DRAGGING.store(dragging, Ordering::Release);
}

pub(super) fn is_dragging() -> bool {
    PICKER_DRAGGING.load(Ordering::Acquire)
}
