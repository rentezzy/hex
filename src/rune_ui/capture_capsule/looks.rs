//! Previews of the recording capsule's wave-behind-controls appearance
//! options, for `annotate_look_options_v2` only: none of this ships.
//! Option A (full-bleed subtle wave behind icon controls) is the shipping
//! view itself.
//!
//! - Option A (`SubtleWave`): theme-following pill, breathing red dot + icon
//!   controls, subtle centered dithered wave spanning the full pill behind
//!   the controls.
//! - Option B (`HudPlate`): the dictation HUD's signature dark obsidian plate
//!   (dark even on light desktops), warm coral-leaned dithered wave behind
//!   bright controls, no red dot needed (ultra-compact 4-icon pill).
//! - Option C (`ScrimControls`): vivid dithered wave across the full pill
//!   background with frosted circular-rounded scrims behind each control icon
//!   for maximum contrast at peak volume.

use std::cell::Cell;

use rune::compose::{Compositor, Frame};
use rune::{Color, El, el};

use super::scope::{self, Backdrop, Style};
use super::surface::{CHIP_H, ISLAND_INSET, Id, Surface, corner};
use super::view::{BUTTON_H, ICON_BUTTON_RADIUS, rim};
use super::{CapsuleState, Meter, Paint, edge, icon_button};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Look {
    /// Option A (wired live): theme-following pill, subtle full-bleed wave.
    SubtleWave,
    /// Option B: dictation-HUD dark obsidian plate (always dark), no dot.
    HudPlate,
    /// Option C: vivid wave behind frosted scrim control pills.
    ScrimControls,
}

thread_local! {
    static LOOK: Cell<Look> = const { Cell::new(Look::SubtleWave) };
}

pub(super) fn set(look: Look) {
    LOOK.set(look);
}

/// Option B's obsidian plate shell: matches the dictation HUD's dark surface
/// even in light mode, using the dark theme's own tokens.
pub(super) fn shell(p: Paint, surface: &Surface, meter: &Meter) -> Option<El> {
    if LOOK.get() != Look::HudPlate {
        return None;
    }
    let dark = Paint::new(true, 1.0 / p.hair);
    let k = dark.k;
    let [x, y, w, h] = edge::pill(surface.shell, surface.bottom);
    let mut body = el()
        .key("shell")
        .trace_name("shell")
        .absolute(x, y)
        .size(w, h)
        .radius(corner(h))
        .fill(k.c.bg_base);
    for shadow in &k.elevation.overlay {
        body = body.box_shadow(*shadow);
    }
    body = body
        .child(
            el().key("glow")
                .absolute(0.0, 0.0)
                .size(w, h)
                .radius(corner(h))
                .box_shadow(rune::Shadow {
                    y: 1.5,
                    blur: 8.0,
                    color: k.alpha(k.c.text_base, 0.10),
                    inset: true,
                    ..Default::default()
                })
                .live_opacity(&meter.glow)
                .motion(surface.shell_motion),
        )
        .child(rim(k, w, h, corner(h)).motion(surface.shell_motion));
    Some(
        body.opacity(if surface.shell_on { 1.0 } else { 0.0 })
            .motion(surface.shell_motion)
            .opacity_motion(surface.shell_fade)
            .role("group")
            .label(crate::desktop::i18n::tr("Annotate")),
    )
}

/// Foreground ink colour for recording icons under the active preview look.
pub(super) fn recording_ink(p: Paint, _strong: bool) -> Option<Color> {
    match LOOK.get() {
        Look::SubtleWave | Look::ScrimControls => None,
        Look::HudPlate => Some(Paint::new(true, 1.0 / p.hair).text()),
    }
}

/// Recording button container: standard icon button for A/B, frosted scrim
/// chip for C so buttons stay razor-sharp over a vivid wave.
pub(super) fn recording_button(p: Paint, child: El) -> El {
    match LOOK.get() {
        Look::SubtleWave => icon_button(p, child),
        Look::HudPlate => {
            let dark = Paint::new(true, 1.0 / p.hair);
            rune::row()
                .key("box")
                .center()
                .size(BUTTON_H, BUTTON_H)
                .radius(ICON_BUTTON_RADIUS)
                .fill(dark.k.alpha(dark.k.c.bg_base, 0.45))
                .hover(dark.k.c.hover)
                .press(dark.k.c.pressed)
                .child(child)
        }
        Look::ScrimControls => {
            let k = p.k;
            rune::row()
                .key("box")
                .center()
                .size(BUTTON_H, BUTTON_H)
                .radius(ICON_BUTTON_RADIUS)
                .fill(k.alpha(k.c.bg_base, if k.dark { 0.72 } else { 0.80 }))
                .border(
                    p.hair,
                    k.alpha(k.c.text_base, if k.dark { 0.14 } else { 0.10 }),
                )
                .hover(k.c.hover)
                .press(k.c.pressed)
                .child(child)
        }
    }
}

/// For Option B (`HudPlate`), drops the red dot so the coral-tinted wave
/// itself is the recording indicator on an ultra-compact 4-icon pill.
pub(super) fn compact_for(state: &mut CapsuleState, look: Look) {
    if look != Look::HudPlate {
        return;
    }
    let surface = &mut state.surface;
    let Some(lead_idx) = surface.items.iter().position(|s| s.id == Id::Lead) else {
        return;
    };
    let removed_right = surface.items.get(lead_idx + 1).map_or(CHIP_H, |next| {
        next.rect[0] - surface.items[lead_idx].rect[0]
    });
    surface.items.remove(lead_idx);
    surface.shell[2] -= removed_right;
    surface.shell[0] += removed_right * 0.5;
    for shown in &mut surface.items {
        shown.rect[0] -= removed_right * 0.5;
    }
    let _ = ISLAND_INSET;
}

/// Compositor wrapper that paints the background dithered wave using the
/// look's opacity/tint settings.
pub(super) struct LookFrames {
    backdrop: Backdrop,
    style: Style,
}

impl LookFrames {
    pub(super) fn for_look(look: Look) -> Self {
        let style = match look {
            Look::SubtleWave => Style::default(),
            Look::HudPlate => Style {
                opacity_dark: 0.70,
                opacity_light: 0.70,
                tint_dark: 0.45,
                tint_light: 0.45,
            },
            Look::ScrimControls => Style {
                opacity_dark: 0.85,
                opacity_light: 0.75,
                tint_dark: 0.0,
                tint_light: 1.0,
            },
        };
        Self {
            backdrop: Backdrop::default(),
            style,
        }
    }
}

impl Compositor<CapsuleState> for LookFrames {
    fn features(&self) -> wgpu::Features {
        crate::rune_hud::Painter::FEATURES
    }

    fn render(&mut self, f: &mut Frame<'_, CapsuleState>) {
        scope::render_frame_with(&mut self.backdrop, f, self.style);
    }
}
