//! Corner bloom: the recording pill's listening field. The dictation HUD's
//! own dots cover the whole dark plate, and rings bloom out of its top-left
//! corner along a curve that falls to the bottom-right one, reaching farther
//! as the voice grows. Only the dots' brightness changes; the HUD's shader
//! and painter draw them, so the field keeps the HUD's dither and colours.

use std::f32::consts::{SQRT_2, TAU};

use crate::dictation::indicator::DotFrame;
use crate::rune_hud::dot_scope::MAX_DOTS;

/// How far the field keeps from the pill's walls, pt, across and down.
const INSET_X: f32 = 4.0;
const INSET_Y: f32 = 3.0;
/// Where the dots stop inside the pill's rounded silhouette, pt.
const MASK_INSET: f32 = 4.0;
/// Rings per corner-to-corner run, and how fast they travel out, per s.
const RINGS: f32 = 3.0;
const RING_SPEED: f32 = 1.1;
/// One ring's travel, s: the clock wraps on it, so a long recording keeps
/// its phase exact in `f32`.
pub(super) const PERIOD: f64 = 1.0 / RING_SPEED as f64;
/// The brightness a full dot reaches, before its dither.
const GAIN: f32 = 1.35;

/// Where the curve sits at `u` (0 left, 1 right) as a fraction of the
/// plate's height from its top: it falls fast out of the top-left corner and
/// flattens into the bottom-right one.
fn curve(u: f32) -> f32 {
    1.0 - (1.0 - u.clamp(0.0, 1.0)).powf(1.8)
}

fn slope(u: f32) -> f32 {
    1.8 * (1.0 - u.clamp(0.0, 1.0)).powf(0.8)
}

/// A 4 × 4 ordered-dither threshold, 0 to 1: the field's grain.
fn bayer(i: usize, j: usize) -> f32 {
    const M: [[f32; 4]; 4] = [
        [0.0, 8.0, 2.0, 10.0],
        [12.0, 4.0, 14.0, 6.0],
        [3.0, 11.0, 1.0, 9.0],
        [15.0, 7.0, 13.0, 5.0],
    ];
    (M[j % 4][i % 4] + 0.5) / 16.0
}

fn gauss(x: f32, width: f32) -> f32 {
    (-(x / width.max(1e-3)).powi(2)).exp()
}

/// Brightness and freshness (the hot core) at plate point `(u, v)` (0 to 1
/// from the top left) of a plate `aspect` times wider than tall, `t`
/// seconds in, the voice at `level` (0 to 1).
pub(super) fn shade(u: f32, v: f32, aspect: f32, t: f32, level: f32) -> (f32, f32) {
    let level = level.clamp(0.0, 1.0);
    // Distance across the curve, in plate heights.
    let across = (v - curve(u)) / (1.0 + (slope(u) / aspect).powi(2)).sqrt();
    let r = (u * u + v * v).sqrt() / SQRT_2;
    let rings = (0.5 + 0.5 * (TAU * (r * RINGS - t * RING_SPEED)).cos()).powi(6);
    let reach = (-r * (1.8 - 1.4 * level)).exp();
    let fan = gauss(across, 0.55 + 0.35 * level);
    let light = rings * reach * fan * (0.80 + 0.40 * level) + 0.12 * gauss(across, 0.05);
    (light, rings * fan * level)
}

/// Rewrites `frame` to cover a pill `w` × `h` points with the bloom at `t`
/// seconds, lit by the frame's own voice level.
pub(super) fn fill(frame: &mut DotFrame, w: f32, h: f32, t: f32) {
    let spacing = frame.tuning.spacing.max(1.0);
    // A pill caught mid-entry can be almost nothing; the field keeps a
    // couple of dots' room so its shape never divides by zero.
    let floor = 4.0 * spacing + 2.0 * MASK_INSET;
    let (w, h) = (w.max(floor), h.max(floor));
    let (field_w, field_h) = (w - 2.0 * INSET_X, h - 2.0 * INSET_Y);
    // A wide pill (the source chips, a long Keep / Discard) spreads its dots
    // rather than cropping the field, so the bloom still starts in its
    // corner.
    let pitch = spacing.max((field_w * field_h / MAX_DOTS as f32).sqrt());
    let rows = ((field_h / pitch).floor() as usize).clamp(2, MAX_DOTS / 2);
    let columns = ((field_w / pitch).floor() as usize).clamp(2, MAX_DOTS / rows);
    frame.tuning.spacing = pitch;
    frame.columns = columns;
    frame.rows = rows;
    frame.tuning.columns = columns as f32;
    frame.tuning.rows = rows as f32;
    frame.tuning.width = field_w;
    frame.tuning.height = field_h;
    frame.pose.width = field_w;
    frame.pose.height = field_h;
    frame.pose.shift = 0.0;
    frame.pose.live = 1.0;
    // The bloom draws its own resting shape: no flat centreline.
    frame.pose.grid = -1.0;
    let level = frame.pose.level;
    let (half_w, half_h) = (w * 0.5 - MASK_INSET, h * 0.5 - MASK_INSET);
    let radius = half_h.min(half_w);
    let aspect = half_w / half_h;
    frame.dots.clear();
    frame.dots.reserve(columns * rows);
    for j in 0..rows {
        for i in 0..columns {
            let x = (i as f32 - (columns - 1) as f32 * 0.5) * pitch;
            let y = (j as f32 - (rows - 1) as f32 * 0.5) * pitch;
            let qx = (x.abs() - (half_w - radius)).max(0.0);
            let outside = (qx * qx + y * y).sqrt() - radius;
            let mask = (1.0 - (outside + 2.0) / 3.0).clamp(0.0, 1.0);
            let u = (x + half_w) / (2.0 * half_w);
            let v = (y + half_h) / (2.0 * half_h);
            let (light, fresh) = shade(u, v, aspect, t, level);
            let grain = 0.72 + 0.28 * bayer(i, j);
            let light = (light * GAIN * grain * mask).clamp(0.0, 1.0);
            let fresh = (fresh * mask).clamp(0.0, 1.0);
            frame
                .dots
                .push([(light * 65535.0) as u16, (fresh * 65535.0) as u16]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Light runs along the curve from the top-left corner, not across the
    /// plate's middle, and a voice carries it farther toward the
    /// bottom-right.
    #[test]
    fn the_bloom_follows_the_corner_curve_and_reaches_with_the_voice() {
        let on_curve = |u: f32, level| {
            (0..12)
                .map(|k| shade(u, curve(u), 3.4, k as f32 / 12.0, level).0)
                .fold(0.0_f32, f32::max)
        };
        let off_curve = (0..12)
            .map(|k| shade(0.1, 0.95, 3.4, k as f32 / 12.0, 0.0).0)
            .fold(0.0_f32, f32::max);
        assert!(on_curve(0.1, 0.0) > 4.0 * off_curve);
        assert!(on_curve(0.9, 1.0) > 1.5 * on_curve(0.9, 0.0));
    }

    /// A pill as wide as the source chips keeps the whole field within the
    /// dots the shader holds, at a wider pitch.
    #[test]
    fn a_wide_pill_spreads_its_dots_instead_of_cropping() {
        let mut frame = super::super::scope::heard(vec![0.1; 30], 120.0)
            .take()
            .expect("a field that heard a voice has a frame");
        let spacing = frame.tuning.spacing;
        fill(&mut frame, 380.0, 40.0, 1.0);
        assert!(frame.columns * frame.rows <= MAX_DOTS);
        assert!(frame.tuning.spacing > spacing);
        let span = (frame.columns - 1) as f32 * frame.tuning.spacing;
        assert!(span > 380.0 - 2.0 * INSET_X - 2.0 * frame.tuning.spacing);
    }

    /// A pill caught at almost no size still fills a small, finite field.
    #[test]
    fn a_tiny_pill_still_fills_a_finite_field() {
        let mut frame = super::super::scope::heard(vec![0.1; 30], 120.0)
            .take()
            .expect("a field that heard a voice has a frame");
        fill(&mut frame, 0.0, 0.0, 1.0);
        assert!(frame.columns >= 2 && frame.rows >= 2);
        assert_eq!(frame.dots.len(), frame.columns * frame.rows);
        assert!(frame.pose.width.is_finite() && frame.pose.width > 0.0);
    }
}
