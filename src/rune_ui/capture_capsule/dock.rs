//! Annotate's capsule in the overlay dock (`desktop::overlay_dock`). Under
//! the menu bar it ranks after the meeting capsules: when its pill would meet
//! one there (a wide list, a narrow display, a meeting panel thrown to the
//! middle), the panel drops just below it and comes back once it has gone.
//! It claims the pill it draws, so the dictation HUD clears it. Over the
//! Dock its pill rests where the HUD's plate would, so the HUD steps above
//! it.

use super::PANEL_MARGIN;
use super::edge;
use super::surface::{PANEL_H, PANEL_W, TOP};
use crate::desktop::overlay_dock::{self, Align, Claim, Display, Edge, Surface};

/// Where the capsule sits in the dock.
#[derive(Debug, Default)]
pub(super) struct Docked {
    /// The display it was last placed on and that display's width, as
    /// measured just before the placement.
    on: Option<(Display, Option<f32>)>,
    /// On the bottom edge, how far above the display's bottom the pill
    /// rests: the Dock's inset and the dictation HUD's gap above it. `None`
    /// under the menu bar.
    floor: Option<f32>,
    /// How far past its natural place it was put on its edge.
    shift: f32,
}

impl Docked {
    /// Reads the display under the pointer, which the placement about to
    /// happen puts the panel on, and on the `bottom` edge where its Dock
    /// ends.
    pub(super) fn measure(&mut self, bottom: bool) {
        self.on = Some(overlay_dock::pointer_display());
        self.floor = bottom.then(|| {
            let (inset, visible_top) = overlay_dock::pointer_bottom_bounds();
            clamp_floor(inset, crate::labs::hud_bottom_gap() as f32, visible_top)
        });
    }

    /// The edge the panel rests on.
    pub(super) fn edge(&self) -> rune::ScreenEdge {
        match self.floor {
            Some(_) => rune::ScreenEdge::Bottom,
            None => rune::ScreenEdge::Top,
        }
    }

    /// The panel's margin from its edge of the screen.
    pub(super) fn margin(&self) -> f32 {
        self.floor.map_or(PANEL_MARGIN, panel_floor) + self.shift
    }

    /// Claims the pill as it shows (`shell`, in panel points as
    /// [`super::surface`] lays it out under the panel's top, plus any open
    /// list or popover reaching `reach` in those points) and works out its
    /// shift. True when the capsule must be placed again: something in its
    /// way moved, showed, or went.
    pub(super) fn sync(&mut self, shown: bool, shell: [f32; 4], reach: Option<f32>) -> bool {
        let claim = match (shown, &self.on) {
            (true, Some((display, width))) => natural(shell, display, *width, self.floor),
            _ => None,
        };
        let Some(natural) = claim else {
            overlay_dock::claim(Surface::AnnotateCapsule, None);
            let moved = self.shift != 0.0 && shown;
            self.shift = 0.0;
            return moved;
        };
        let shift = overlay_dock::clearance(Surface::AnnotateCapsule, &natural);
        let claimed_h = reach.map_or(natural.size.1, |b| (b - shell[1]).max(natural.size.1));
        overlay_dock::claim(
            Surface::AnnotateCapsule,
            Some(Claim {
                margin: natural.margin + shift,
                size: (natural.size.0, claimed_h),
                ..natural
            }),
        );
        // Half a point either way is the same place.
        let moved = (shift - self.shift).abs() >= 0.5;
        if moved {
            self.shift = shift;
        }
        moved
    }
}

/// Clamps the bottom-edge pill floor so the panel (including upward-opening
/// routing lists and popovers) stays within the display's visible frame.
fn clamp_floor(inset: f32, gap: f32, visible_top: Option<f32>) -> f32 {
    let raw = inset + gap;
    match visible_top {
        Some(top) => raw.min((top - PANEL_H + TOP).max(inset)),
        None => raw,
    }
}

/// The panel's margin over the Dock: its pill `TOP` above the panel's
/// bottom rests `floor` above the display's. A gap smaller than `TOP` with
/// no Dock keeps the panel on the display.
fn panel_floor(floor: f32) -> f32 {
    (floor - TOP).max(0.0)
}

/// The pill `shell` (panel points) centred under the menu bar or, with a
/// `floor`, over the Dock.
fn natural(
    shell: [f32; 4],
    display: &Display,
    display_width: Option<f32>,
    floor: Option<f32>,
) -> Option<Claim> {
    let [x, y, width, height] = edge::pill(shell, floor.is_some());
    let (edge, margin) = match floor {
        None => (Edge::Top, PANEL_MARGIN + y),
        Some(floor) => (Edge::Bottom, panel_floor(floor) + PANEL_H - y - height),
    };
    Some(Claim {
        display: display.clone(),
        display_width,
        edge,
        align: Align::Center,
        inset: x + width / 2.0 - PANEL_W / 2.0,
        margin,
        size: (width, height.max(0.0)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::desktop::overlay_dock::GAP;

    fn laptop() -> Display {
        Display::Id("1".into())
    }

    /// A pill 300 wide, 44 tall, 20 pt into a panel centred under the bar.
    const SHELL: [f32; 4] = [PANEL_W / 2.0 - 150.0, 20.0, 300.0, 44.0];

    #[test]
    fn under_the_menu_bar_the_pill_is_centred_past_the_panel_margin() {
        let claim = natural(SHELL, &laptop(), Some(1512.0), None).unwrap();
        assert_eq!(claim.align, Align::Center);
        assert_eq!(claim.inset, 0.0);
        assert_eq!(claim.margin, PANEL_MARGIN + 20.0);
        assert_eq!(claim.size, (300.0, 44.0));
    }

    /// A meeting panel in the middle of the top edge moves the capsule down
    /// below it; once it goes, the capsule moves back, and both changes ask
    /// for a placement.
    #[test]
    fn the_capsule_drops_below_a_meeting_and_returns() {
        let meeting = Claim {
            display: laptop(),
            display_width: Some(1512.0),
            edge: Edge::Top,
            align: Align::Center,
            inset: 0.0,
            margin: 40.0,
            size: (360.0, 60.0),
        };
        let mut docked = Docked {
            on: Some((laptop(), Some(1512.0))),
            floor: None,
            shift: 0.0,
        };
        assert!(!docked.sync(true, SHELL, None));
        assert_eq!(docked.margin(), PANEL_MARGIN);
        overlay_dock::claim(Surface::MeetingPanel, Some(meeting));
        assert!(docked.sync(true, SHELL, None), "placed again");
        assert_eq!(docked.margin() + SHELL[1], 40.0 + 60.0 + GAP);
        assert!(!docked.sync(true, SHELL, None), "settled");
        overlay_dock::claim(Surface::MeetingPanel, None);
        assert!(docked.sync(true, SHELL, None), "back to its place");
        assert_eq!(docked.margin(), PANEL_MARGIN);
        // With an open list hanging down to y = 260, lower-ranked surfaces
        // (CaptureBar, Dictation HUD) step past the open list, while the
        // capsule itself stays anchored at the top.
        assert!(!docked.sync(true, SHELL, Some(260.0)));
        let below = Claim {
            display: laptop(),
            display_width: Some(1512.0),
            edge: Edge::Top,
            align: Align::Center,
            inset: 0.0,
            margin: PANEL_MARGIN + SHELL[1],
            size: (200.0, 40.0),
        };
        assert_eq!(
            overlay_dock::clearance(Surface::Dictation, &below),
            (260.0 - SHELL[1]) + GAP
        );
        // Hidden, it claims nothing.
        docked.sync(false, SHELL, None);
        overlay_dock::claim(Surface::AnnotateCapsule, None);
    }

    /// Over a 70 pt Dock with the HUD's 24 pt gap, the pill rests where the
    /// HUD's plate would, and its panel sits `TOP` lower so it does.
    #[test]
    fn over_the_dock_the_pill_rests_where_the_hud_would() {
        let shell = [PANEL_W / 2.0 - 150.0, TOP, 300.0, 40.0];
        let claim = natural(shell, &laptop(), Some(1512.0), Some(94.0)).unwrap();
        assert_eq!(claim.edge, Edge::Bottom);
        assert_eq!((claim.inset, claim.margin), (0.0, 94.0));
        let docked = Docked {
            on: None,
            floor: Some(94.0),
            shift: 0.0,
        };
        assert_eq!(docked.edge(), rune::ScreenEdge::Bottom);
        assert_eq!(docked.margin(), 94.0 - TOP);
        // A hidden Dock and a small gap never push the panel off the display.
        let low = Docked {
            floor: Some(8.0),
            ..docked
        };
        assert_eq!(low.margin(), 0.0);
    }

    /// The dictation HUD's plate on the same bottom edge steps above the
    /// pill, and above an open list standing over it.
    #[test]
    fn the_dictation_hud_steps_above_the_capsule_over_the_dock() {
        let display = Display::Id("bottom".into());
        let shell = [PANEL_W / 2.0 - 150.0, TOP, 300.0, 40.0];
        let mut docked = Docked {
            on: Some((display.clone(), Some(1512.0))),
            floor: Some(94.0),
            shift: 0.0,
        };
        assert!(!docked.sync(true, shell, None));
        let hud = Claim {
            display: display.clone(),
            display_width: Some(1512.0),
            edge: Edge::Bottom,
            align: Align::Center,
            inset: 0.0,
            margin: 94.0,
            size: (120.0, 26.0),
        };
        assert_eq!(
            overlay_dock::clearance(Surface::Dictation, &hud),
            40.0 + GAP
        );
        let reach = super::super::surface::LIST_Y + 200.0;
        assert!(!docked.sync(true, shell, Some(reach)));
        assert_eq!(
            overlay_dock::clearance(Surface::Dictation, &hud),
            reach - TOP + GAP
        );
        docked.sync(false, shell, None);
    }
}
