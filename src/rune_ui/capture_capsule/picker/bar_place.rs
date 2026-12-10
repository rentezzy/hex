//! Where the unified capture bar rests (macOS): centred on the edge the
//! dictation HUD uses, in the place Annotate's capsule takes there. Under
//! the menu bar it steps below a meeting capsule or that capsule when one is
//! already there; over the Dock it rests where the HUD's plate would and
//! steps above them (`desktop::overlay_dock`).

#[cfg(target_os = "macos")]
use super::super::{PANEL_MARGIN, surface};
use super::PickerState;
#[cfg(target_os = "macos")]
use super::unified::BarAction;
#[cfg(target_os = "macos")]
use crate::desktop::overlay_dock::{self, Align, Claim, Display, Edge, Surface};
#[cfg(target_os = "macos")]
use crate::rune_ui::controls::CAPSULE;

/// Where the bar rests on its display.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct BarPlace {
    /// The display it's on, and that display's width.
    on: Option<(Option<u32>, f32)>,
    /// From the bar's edge of the display to the bar, with nothing in its
    /// way: its top under the menu bar, its bottom over the Dock.
    natural: f32,
    /// How much further from its edge it sits, past a meeting capsule or
    /// Annotate's capsule in its place.
    drop: f32,
    /// On the bottom edge, from the display's top to the bar's top when it
    /// touches the display's bottom. `None` under the menu bar.
    floor_y: Option<f32>,
    /// Last claim sent to the overlay dock, so polling skips redundant writes.
    #[cfg(target_os = "macos")]
    claimed: Option<Claim>,
}

impl BarPlace {
    /// From the display's top to the bar's.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub(super) fn top(&self) -> f32 {
        match self.floor_y {
            Some(floor_y) => floor_y - self.natural - self.drop,
            None => self.natural + self.drop,
        }
    }

    /// Whether the bar rests over the Dock rather than under the menu bar.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub(super) fn on_bottom(&self) -> bool {
        self.floor_y.is_some()
    }
}

/// From a display's top to the bar at rest: where Annotate's capsule sits
/// under the menu bar, so the bar and the capsule it hands over to share a
/// place.
#[cfg(target_os = "macos")]
pub(crate) const BAR_TOP: f32 = PANEL_MARGIN + surface::TOP;
/// The bar is never nearer the menu bar, or the notch, than this.
#[cfg(target_os = "macos")]
const UNDER_MENU_BAR: f32 = overlay_dock::GAP;

/// From a display's top to the bar on one whose menu bar (the notch, where
/// there is one) is `menu_bar` tall.
#[cfg(target_os = "macos")]
pub(super) fn bar_top(menu_bar: f32) -> f32 {
    BAR_TOP.max(menu_bar + UNDER_MENU_BAR)
}

/// The menu bar's height on display `id`, shown or hidden: the notch's on a
/// display with one. 0 where it can't be read (off the main thread, or in
/// headless tests), and [`BAR_TOP`] clears a plain menu bar by itself.
#[cfg(target_os = "macos")]
fn menu_bar(id: Option<u32>) -> f32 {
    if let Some(id) = id
        && let Some(mtm) = objc2::MainThreadMarker::new()
        && let Some(screen) = crate::rune_hud::screen_by_id(mtm, id)
    {
        return screen.bar_height() as f32;
    }
    0.0
}

/// From a display's bottom to the bar over the Dock: where the dictation
/// HUD's plate and Annotate's capsule rest, `inset` (the Dock's) plus the
/// HUD's `gap`, kept inside the visible frame that ends `visible_top` up.
#[cfg(target_os = "macos")]
pub(super) fn bar_floor(inset: f32, gap: f32, visible_top: Option<f32>) -> f32 {
    let raw = inset + gap;
    match visible_top {
        Some(top) => raw.min(top - CAPSULE.island_h).max(inset),
        None => raw,
    }
}

/// The Dock's inset on display `id` and its visible frame's top, both from
/// the display's bottom. Nothing where it can't be read (off the main
/// thread, or in headless tests).
#[cfg(target_os = "macos")]
fn bottom_bounds(id: Option<u32>) -> (f32, Option<f32>) {
    if let Some(id) = id
        && let Some(mtm) = objc2::MainThreadMarker::new()
        && let Some(screen) = crate::rune_hud::screen_by_id(mtm, id)
    {
        let inset = (screen.visible.y - screen.frame.y).max(0.0) as f32;
        let top = (screen.visible.y + screen.visible.height - screen.frame.y) as f32;
        return (inset, Some(top.max(inset)));
    }
    (0.0, None)
}

/// The bar `margin` points from the `bottom` or top edge of display `id`,
/// `display_width` wide and `bar_width` across, as the overlay dock
/// measures it.
#[cfg(target_os = "macos")]
pub(crate) fn bar_claim(
    id: Option<u32>,
    display_width: f32,
    bar_width: f32,
    margin: f32,
    bottom: bool,
) -> Claim {
    Claim {
        display: id.map_or(Display::Primary, |id| Display::Id(id.to_string())),
        display_width: Some(display_width),
        edge: if bottom { Edge::Bottom } else { Edge::Top },
        align: Align::Center,
        inset: 0.0,
        margin,
        size: (bar_width, CAPSULE.island_h),
    }
}

#[cfg(target_os = "macos")]
impl PickerState {
    /// The bar goes to display `id`, a global frame, on the edge the
    /// dictation HUD uses: under its menu bar, or over its Dock.
    pub(super) fn place_bar(&mut self, id: Option<u32>, display: [f32; 4]) {
        if self.unified.is_none() {
            self.bar_place = BarPlace::default();
            return;
        }
        let bottom = crate::app_settings::indicator_position()
            == crate::app_settings::IndicatorPosition::Bottom;
        let (natural, floor_y) = if bottom {
            let (inset, visible_top) = bottom_bounds(id);
            let gap = crate::labs::hud_bottom_gap() as f32;
            (
                bar_floor(inset, gap, visible_top),
                Some(display[3] - CAPSULE.island_h),
            )
        } else {
            (bar_top(menu_bar(id)), None)
        };
        self.bar_place = BarPlace {
            on: Some((id, display[2])),
            natural,
            drop: 0.0,
            floor_y,
            claimed: None,
        };
        self.dock_bar();
    }

    /// Claims the bar's place in the overlay dock, past a meeting capsule
    /// or Annotate's capsule that's in it. True when the bar moved for one,
    /// or back once it went.
    pub(super) fn dock_bar(&mut self) -> bool {
        let (Some(bar), Some((id, display_width))) = (&self.unified, self.bar_place.on) else {
            return false;
        };
        let bar_width = super::unified_bar::bar_width(bar);
        let natural = bar_claim(
            id,
            display_width,
            bar_width,
            self.bar_place.natural,
            self.bar_place.on_bottom(),
        );
        let drop = overlay_dock::clearance(Surface::CaptureBar, &natural);
        let placed = Claim {
            margin: natural.margin + drop,
            ..natural
        };
        if self.bar_place.claimed.as_ref() != Some(&placed) {
            self.bar_place.claimed = Some(placed.clone());
            self.bar_act(BarAction::Dock(Some(placed)));
        }
        // Half a point either way is the same place.
        let moved = (drop - self.bar_place.drop).abs() >= 0.5;
        if moved {
            self.bar_place.drop = drop;
        }
        moved
    }
}

/// Only macOS draws the bar.
#[cfg(not(target_os = "macos"))]
impl PickerState {
    pub(super) fn place_bar(&mut self, _: Option<u32>, _: [f32; 4]) {}

    pub(super) fn dock_bar(&mut self) -> bool {
        false
    }
}
