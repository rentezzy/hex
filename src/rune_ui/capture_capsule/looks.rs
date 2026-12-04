//! Previews of the recording capsule's other appearance options, for
//! `annotate_look_options` only: none of this ships. The shipping lead
//! (option 1, the scope after the timer) is the view's own.
//!
//! - Option 2, HUD twin: the lead is the dictation HUD's plate itself, its
//!   dots tinted toward the recording's coral, then the timer.
//! - Option 3, quiet island: the field and the timer alone at rest; the
//!   controls come back under the pointer.

use std::cell::Cell;
use std::time::{Duration, Instant};

use rune::El;
use rune::compose::{Compositor, Frame};

use super::surface::{CHIP_H, ISLAND_H, ISLAND_INSET, Id, Shown, TOP, clock_width};
use super::view::{label, placed};
use super::{CapsuleState, Paint, TraceFrames};
use crate::rune_hud::dot_scope::{Hold, PLATE_HEIGHT};
use crate::rune_hud::{Painter, Target};
use crate::rune_ui::meeting_capsules::waveform::Listening;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Look {
    Ship,
    Twin,
    Island,
}

thread_local! {
    static LOOK: Cell<Look> = const { Cell::new(Look::Ship) };
}

pub(super) fn set(look: Look) {
    LOOK.set(look);
}

const TWIN_KEY: &str = "annotate-twin";
/// The HUD plate in the lead: 7 pt in from the shell's walls all round.
const TWIN_X: f32 = 3.0;
const TWIN_W: f32 = 64.0;
/// How far the twin's dots lean toward the recording's coral.
const TWIN_TINT: f32 = 0.55;
/// The island's field, 12 pt in from the shell's wall.
const ISLAND_X: f32 = 8.0;
const TRAIL: f32 = 12.0;

/// The lead an option draws in place of the shipping one.
pub(super) fn lead(p: Paint, surface: &super::Surface, shown: &Shown) -> Option<El> {
    let clock = |x: f32| {
        rune::row()
            .center_y()
            .absolute(x, 0.0)
            .h(CHIP_H)
            .child(label(&surface.clock, p.clock(), p.text()).w(clock_width(&surface.clock)))
    };
    let base = placed(rune::el(), shown).trace_name("lead");
    match LOOK.get() {
        Look::Ship => None,
        Look::Twin => Some(
            base.child(
                rune::el()
                    .key(TWIN_KEY)
                    .absolute(TWIN_X, (CHIP_H - PLATE_HEIGHT) * 0.5)
                    .size(TWIN_W, PLATE_HEIGHT),
            )
            .child(clock(TWIN_X + TWIN_W + super::scope::GAP)),
        ),
        Look::Island => Some(
            base.child(super::scope::slot(ISLAND_X))
                .child(clock(ISLAND_X + super::scope::WIDTH + super::scope::GAP)),
        ),
    }
}

/// The lead's width for `look`.
pub(super) fn lead_width(look: Look, clock: &str) -> f32 {
    let at = match look {
        Look::Ship => return 0.0,
        Look::Twin => TWIN_X + TWIN_W,
        Look::Island => ISLAND_X + super::scope::WIDTH,
    };
    at + super::scope::GAP + clock_width(clock) + TRAIL
}

/// Lays `state`'s recording out again around a lead `look` draws: its
/// chips move with the lead's end and the capsule stays centred; `rest`
/// keeps the lead alone, as the quiet island rests.
pub(super) fn relead(state: &mut CapsuleState, look: Look, rest: bool) {
    let surface = &mut state.surface;
    let width = lead_width(look, &surface.clock);
    let Some(at) = surface.items.iter().position(|s| s.id == Id::Lead) else {
        return;
    };
    if rest {
        surface.items.retain(|s| s.id == Id::Lead);
        let w = width + 2.0 * ISLAND_INSET;
        let l = super::surface::CX - w * 0.5;
        surface.shell = [l, TOP, w, ISLAND_H];
        surface.items[0].rect[0] = l + ISLAND_INSET;
        surface.items[0].rect[2] = width;
        return;
    }
    let delta = width - surface.items[at].rect[2];
    surface.items[at].rect[2] = width;
    for shown in surface.items.iter_mut().skip(at + 1) {
        shown.rect[0] += delta;
    }
    surface.shell[2] += delta;
    surface.shell[0] -= delta * 0.5;
    for shown in &mut surface.items {
        shown.rect[0] -= delta * 0.5;
    }
}

/// The shipping frame, then the twin's plate over its slot, as the
/// dictation HUD draws itself: its own dark plate, rim and shadow.
pub(super) struct TwinFrames {
    frames: TraceFrames,
    wave: Box<Listening>,
    painter: Option<Painter>,
}

impl TwinFrames {
    pub(super) fn new(levels: &[f32]) -> Self {
        let start = Instant::now();
        let mut wave = Box::new(Listening::new(start));
        wave.fit(TWIN_W, Hold::Left);
        for (i, level) in levels.iter().enumerate() {
            let at = start + Duration::from_secs_f64((i + 1) as f64 / 60.0);
            wave.sample(at, [*level, 0.0]);
        }
        Self {
            frames: TraceFrames::default(),
            wave,
            painter: None,
        }
    }
}

impl Compositor<CapsuleState> for TwinFrames {
    fn render(&mut self, f: &mut Frame<'_, CapsuleState>) {
        self.frames.render(f);
        let Some(([x, y, w, h], opacity)) = f.rt.presented(TWIN_KEY) else {
            return;
        };
        let Some(mut drawn) = self.wave.take() else {
            return;
        };
        drawn.pose.fail = TWIN_TINT;
        drawn.pose.opacity = opacity;
        // Room for the plate's shadow, kept inside the capsule's walls.
        let pad = 48.0;
        let scale = f.rt.env.scale;
        let Some((shell, _)) = f.rt.presented("shell") else {
            return;
        };
        let [sx, sy, sw, sh] = shell.map(|v| v * scale);
        let target = Target {
            viewport: [x - pad, y - pad, w + 2.0 * pad, h + 2.0 * pad].map(|v| v * scale),
            clip: [sx as u32, sy as u32, sw as u32, sh as u32],
            scale,
        };
        let painter = self
            .painter
            .get_or_insert_with(|| Painter::new(f.device, f.format));
        let uniforms = painter.write(&drawn, Default::default(), target, |buf, bytes| {
            f.queue.write_buffer(buf, 0, bytes)
        });
        painter.draw_over(f.encoder, f.target, target, &uniforms);
        self.wave.put(drawn);
    }
}
