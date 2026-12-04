//! The recording's listening field: the dictation HUD's dithered Dot scope
//! drawn as the pill's background behind its controls via Rune's effect-mark
//! pass (`f.ui.draw_with`). The field tracks the pill's live animated width
//! and fades with `shell_fade` on entry and exit.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use rune::compose::{DeviceKey, Frame};

use super::CapsuleState;
use super::flow::Pres;
use crate::rune_hud::dot_scope::Hold;
use crate::rune_hud::hud_placement::Layout;
use crate::rune_hud::{Painter, Target};
use crate::rune_ui::meeting_capsules::waveform::Listening;

/// Rune effect mark for the recording pill's background dot-scope wave.
pub(super) const MARK: u32 = 0x4800_0100;
const KEY: &str = "annotate-scope";
/// Horizontal inset from the pill's curved ends so dots stay comfortably
/// inside the semicircle caps.
const END_INSET: f32 = 10.0;
/// Subtle backdrop opacity so icon controls remain crisp at peak volume.
const OPACITY_DARK: f32 = 0.44;
const OPACITY_LIGHT: f32 = 0.36;
/// On light surfaces the HUD's warm dots vanish against white, so the wave
/// takes the recording's coral tint; on dark surfaces it keeps the HUD's
/// warm voice colours.
const LIGHT_TINT: f32 = 1.0;

/// Options controlling how the background wave paints inside the pill.
#[derive(Clone, Copy)]
pub(super) struct Style {
    pub(super) opacity_dark: f32,
    pub(super) opacity_light: f32,
    pub(super) tint_dark: f32,
    pub(super) tint_light: f32,
}

impl Default for Style {
    fn default() -> Self {
        Self {
            opacity_dark: OPACITY_DARK,
            opacity_light: OPACITY_LIGHT,
            tint_dark: 0.0,
            tint_light: LIGHT_TINT,
        }
    }
}

/// The full-pill effect-mark slot placed inside `clip` before `inner`, so
/// the wave paints over the pill's shell and behind every control, fading
/// with `shell_on` / `fade` on entry and exit.
pub(super) fn backdrop(
    w: f32,
    h: f32,
    shell_on: bool,
    motion: rune::Spring,
    fade: rune::Spring,
) -> rune::El {
    rune::effect(MARK)
        .key(KEY)
        .role("none")
        .mark(MARK)
        .absolute(0.0, 0.0)
        .size(w, h)
        .opacity(if shell_on { 1.0 } else { 0.0 })
        .motion(motion)
        .opacity_motion(fade)
        .transition(rune::Transition::opacity().springs(rune::SpringPair::new(fade, fade)))
        .a11y_hidden()
}

/// Target field span inside a pill `pill_w` wide.
pub(super) fn span_for(pill_w: f32) -> f32 {
    (pill_w - 2.0 * END_INSET).max(32.0)
}

/// A centred listening field fitted to `span` points.
fn field(now: Instant, span: f32) -> Box<Listening> {
    let mut wave = Listening::new(now);
    wave.fit(span, Hold::Middle);
    Box::new(wave)
}

/// Samples the microphone into the field while a recording hears it,
/// waking for the next sample: every frame while it moves, and often
/// enough to catch a voice while it rests. True when what it draws changed.
pub(super) fn feed(
    s: &mut CapsuleState,
    now: Instant,
    level: Option<f32>,
    tx: &mut rune::Tx,
) -> bool {
    let hearing = matches!(s.surface.pres, Pres::Recording { .. }) && s.surface.metered;
    if !hearing {
        return false;
    }
    let span = span_for(s.surface.shell[2]);
    let wave = s.scope.get_or_insert_with(|| field(now, span));
    wave.set_reduced(s.surface.reduced);
    let changed = wave.sample(now, [level.unwrap_or(0.0), 0.0]);
    tx.wake_after(Duration::from_millis(if wave.moving() { 16 } else { 50 }));
    changed
}

/// Cached GPU pipelines for painting the pill's background wave in Rune's
/// effect-mark pass (supports both swapchain and isolated linear layers).
#[derive(Default)]
pub(super) struct Backdrop {
    device: Option<DeviceKey>,
    painters: HashMap<(wgpu::TextureFormat, bool), Painter>,
}

impl Backdrop {
    fn reset(&mut self) {
        self.device = None;
        self.painters.clear();
    }

    fn painter_for(
        &mut self,
        dev: DeviceKey,
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        linear: bool,
    ) -> &Painter {
        if self.device != Some(dev) {
            self.device = Some(dev);
            self.painters.clear();
        }
        self.painters
            .entry((format, linear))
            .or_insert_with(|| Painter::dots_only_with_color_space(device, format, linear))
    }
}

/// Renders the capsule frame, interleaving the dithered dot-scope wave at
/// [`MARK`] between the pill shell and its foreground controls.
pub(super) fn render_frame(backdrop: &mut Backdrop, f: &mut Frame<'_, CapsuleState>) {
    render_frame_with(backdrop, f, Style::default());
}

/// As [`render_frame`], with custom backdrop wave styling (used by visual
/// option previews).
pub(super) fn render_frame_with(
    backdrop: &mut Backdrop,
    f: &mut Frame<'_, CapsuleState>,
    style: Style,
) {
    let active =
        matches!(f.rt.state.surface.pres, Pres::Recording { .. }) && f.rt.state.surface.metered;
    if !active && f.rt.state.scope.is_none() {
        backdrop.reset();
        f.draw_ui();
        return;
    }

    let dark = f.rt.env.system_dark;
    let fallback_scale = f.rt.env.scale;
    let dev = f.device_key();
    let reduced = f.rt.reduced_motion || f.rt.state.surface.reduced;
    // Fit to the slot's live presented width so the wave tracks pill morphs
    // smoothly and stays inset inside the rounded caps.
    let live_span =
        f.rt.presented(KEY)
            .map(|([_, _, w, _], _)| span_for(w))
            .unwrap_or_else(|| span_for(f.rt.state.surface.shell[2]));
    let mut drawn = f.rt.state.scope.as_mut().and_then(|wave| {
        wave.fit(live_span, Hold::Middle);
        wave.set_reduced(reduced);
        wave.take()
    });
    if drawn.is_none() {
        backdrop.reset();
        if !active {
            f.rt.state.scope = None;
        }
        f.draw_ui();
        return;
    }
    let mut drew = false;
    let clear = f.rt.clear_color();
    f.ui.prepare(
        f.device,
        f.queue,
        &mut f.rt.text.atlas,
        &f.rt.instances,
        f.size,
    );
    let (device, queue) = (f.device, f.queue);
    f.ui.draw_with(f.encoder, f.target, clear, &mut |pass, site| {
        if site.mark != MARK {
            return;
        }
        let Some(frame) = drawn.as_mut() else {
            return;
        };
        let [x, y, w, h] = site.instance.rect;
        let [ox, oy] = site.origin;
        let [tw, th] = site.size.map(|v| v as f32);
        let [cx, cy, right, bottom] = site.instance.clip;
        let left = (cx.max(x) - ox).clamp(0.0, tw).floor();
        let top = (cy.max(y) - oy).clamp(0.0, th).floor();
        let right = (right.min(x + w) - ox).clamp(0.0, tw).ceil();
        let bottom = (bottom.min(y + h) - oy).clamp(0.0, th).ceil();
        if w < 1.0 || h < 1.0 || tw < 1.0 || th < 1.0 || right <= left || bottom <= top {
            return;
        }
        let opacity = if dark {
            style.opacity_dark
        } else {
            style.opacity_light
        };
        if opacity < 0.001 {
            return;
        }
        let scale = if site.scale > 0.0 {
            site.scale
        } else {
            fallback_scale
        };
        drew = true;
        #[cfg(all(test, target_os = "macos"))]
        super::sweep::reshape(frame, w / scale, h / scale);
        frame.pose.fail = if dark {
            style.tint_dark
        } else {
            style.tint_light
        };
        frame.pose.opacity = opacity;
        // Full-target viewport with clamped scissor and Layout::center avoids
        // wgpu viewport bounds failures when an isolated layer clips the slot.
        let vx = x - ox;
        let vy = y - oy;
        let layout = Layout {
            center: [
                (vx + w * 0.5 - tw * 0.5) / scale,
                (vy + h * 0.5 - th * 0.5) / scale,
            ],
            ..Layout::default()
        };
        let target = Target {
            viewport: [0.0, 0.0, tw, th],
            clip: [
                left as u32,
                top as u32,
                (right - left) as u32,
                (bottom - top) as u32,
            ],
            scale,
        };
        let painter = backdrop.painter_for(dev, device, site.format, !site.srgb_blend);
        let uniforms = painter.write(frame, layout, target, |buf, bytes| {
            queue.write_buffer(buf, 0, bytes)
        });
        painter.draw_slot(pass, target, &uniforms);
    });
    if !drew && !active {
        backdrop.reset();
        f.rt.state.scope = None;
    } else if let (Some(wave), Some(frame)) = (f.rt.state.scope.as_mut(), drawn) {
        wave.put(frame);
    }
}

/// A centred field that has heard `levels`, one a frame at 60 Hz, for stills.
#[cfg(test)]
pub(super) fn heard(levels: impl IntoIterator<Item = f32>, pill_w: f32) -> Box<Listening> {
    let start = Instant::now();
    let mut wave = field(start, span_for(pill_w));
    for (i, level) in levels.into_iter().enumerate() {
        let at = start + Duration::from_secs_f64((i + 1) as f64 / 60.0);
        wave.sample(at, [level, 0.0]);
    }
    wave
}

/// A spoken phrase's levels, frame by frame: syllables under a slower
/// swell, as the meeting fixture's voice is.
#[cfg(test)]
pub(super) fn phrase(frames: usize, loudness: f32) -> Vec<f32> {
    (0..frames)
        .map(|frame| {
            let t = frame as f32 / 60.0;
            let syllables = ((t * 13.0).sin().abs() * (t * 2.8).cos().abs()).sqrt();
            loudness * syllables.powi(3)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A voice lights the field and silence lets it rest on its centreline.
    #[test]
    fn a_voice_lights_the_field_and_silence_rests_it() {
        let speaking = heard(phrase(90, 0.12), 180.0);
        assert!(speaking.moving());
        let quiet = heard(vec![0.0; 90], 180.0);
        assert!(!quiet.moving());
    }
}
