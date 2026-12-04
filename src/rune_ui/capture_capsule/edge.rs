//! Which screen edge the capsule rests on. It follows the dictation HUD's
//! position: on the bottom edge it rests where the HUD does, over the Dock,
//! and its panel turns over so the pill sits at the panel's bottom and the
//! routing list and Always… popover open upward. [`super::surface`] lays the
//! pill out under the panel's top either way; these move it down to the
//! bottom.

use super::surface::{ISLAND_H, LIST_Y, PANEL_H, TOP};

/// Whether the capsule shows on the bottom edge: the HUD sits there.
/// macOS only, where the Dock's inset is read from the display; elsewhere
/// it stays under the top edge, which the Linux ink's hole assumes.
pub(super) fn bottom() -> bool {
    cfg!(target_os = "macos")
        && crate::app_settings::indicator_position()
            == crate::app_settings::IndicatorPosition::Bottom
}

/// How far down the panel the pill and its contents move on the bottom
/// edge: from [`TOP`] under the panel's top to [`TOP`] over its bottom.
pub(super) const fn drop(bottom: bool) -> f32 {
    if bottom {
        PANEL_H - 2.0 * TOP - ISLAND_H
    } else {
        0.0
    }
}

/// The pill `shell` where it shows in the panel.
pub(super) fn pill(shell: [f32; 4], bottom: bool) -> [f32; 4] {
    let [x, y, w, h] = shell;
    [x, y + drop(bottom), w, h]
}

/// How far down from [`LIST_Y`] something `height` tall that hangs from the
/// pill (the list, the Always… popover) goes. On the bottom edge it stands
/// over the pill, as far above it as it hangs below it on the top edge.
pub(super) fn hanging(bottom: bool, height: f32) -> f32 {
    if bottom {
        PANEL_H - LIST_Y - height - LIST_Y
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Turned over, the pill keeps `TOP` from the panel's bottom, and a list
    /// keeps the same 6 pt from the pill's top as it does from its bottom
    /// under the menu bar.
    #[test]
    fn the_bottom_edge_mirrors_the_pill_and_what_hangs_from_it() {
        let shell = [200.0, TOP, 240.0, ISLAND_H];
        assert_eq!(pill(shell, false), shell);
        let [_, y, _, h] = pill(shell, true);
        assert_eq!(PANEL_H - (y + h), TOP);
        let height = 180.0;
        let below = LIST_Y - (TOP + ISLAND_H);
        assert_eq!(hanging(false, height), 0.0);
        let top = LIST_Y + hanging(true, height);
        assert_eq!(y - (top + height), below);
        assert!(top >= 0.0);
    }
}
