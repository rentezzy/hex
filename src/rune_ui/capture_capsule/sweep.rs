//! Previews of corner-sweep shapes for Option B's dark plate, for
//! `annotate_sweep_options` only: none of this ships. Each shape fills the
//! real Dot scope field (the HUD's own shader and painter) across the whole
//! plate, following the curve from its top-left corner down to its
//! bottom-right one. A shape is a brightness per dot, so wiring the chosen
//! one is a CPU field change, not a shader change.

use std::cell::Cell;
use std::f32::consts::TAU;

use crate::dictation::indicator::DotFrame;
use crate::rune_hud::dot_scope::MAX_DOTS;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Sweep {
    /// A dithered ribbon riding the curve, a ripple running along it.
    Ribbon,
    /// Rings blooming out of the top-left corner, strongest on the curve.
    Bloom,
    /// The region under the curve filled like a tide, its crest lit.
    Tide,
    /// Bright packets cascading down the curve over a faint trace.
    Cascade,
}

thread_local! {
    static SWEEP: Cell<Option<(Sweep, f32, f32)>> = const { Cell::new(None) };
}

/// Shapes the next painted field as `sweep` at `time` seconds with the voice
/// at `level` (0 to 1); `None` paints the field as it ships.
pub(super) fn set(sweep: Option<(Sweep, f32, f32)>) {
    SWEEP.set(sweep);
}

/// Where the sketch's curve sits at `u` (0 at the left, 1 at the right), as
/// a fraction of the plate's height from its top: it falls fast out of the
/// top-left corner and flattens into the bottom-right one.
fn curve(u: f32) -> f32 {
    1.0 - (1.0 - u.clamp(0.0, 1.0)).powf(1.8)
}

/// The curve's slope at `u`, for distances measured across it.
fn slope(u: f32) -> f32 {
    1.8 * (1.0 - u.clamp(0.0, 1.0)).powf(0.8)
}

/// A 4 × 4 ordered-dither threshold, 0 to 1.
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

/// Brightness and freshness (the hot core) at plate point `(u, v)`, `aspect`
/// being the plate's width over its height.
fn shade(sweep: Sweep, u: f32, v: f32, aspect: f32, t: f32, level: f32) -> (f32, f32) {
    let l = level.clamp(0.0, 1.0);
    // Distance across the curve, in plate heights.
    let along = v - curve(u);
    let across = along / (1.0 + (slope(u) / aspect).powi(2)).sqrt();
    match sweep {
        Sweep::Ribbon => {
            let crest = 0.05 + 0.10 * l;
            let wobble = l * 0.10 * (TAU * (u * 2.0 - t * 0.9)).sin();
            let band = gauss(across - wobble, crest);
            let ripple = 0.55 + 0.45 * (TAU * (u * 3.0 - t * 0.8)).sin();
            let b = band * (0.55 + 0.45 * l) * ripple;
            (b, band * l)
        }
        Sweep::Bloom => {
            let _ = aspect;
            let r = (u * u + v * v).sqrt() / std::f32::consts::SQRT_2;
            let rings = (0.5 + 0.5 * (TAU * (r * 3.0 - t * 1.1)).cos()).powi(6);
            let reach = (-r * (1.8 - 1.4 * l)).exp();
            let fan = gauss(across, 0.55 + 0.35 * l);
            let b = rings * reach * fan * (0.80 + 0.40 * l) + 0.12 * gauss(across, 0.05);
            (b, rings * fan * l)
        }
        Sweep::Tide => {
            let wave = l * 0.08 * (TAU * (u * 2.5 - t * 1.0)).sin();
            let depth = across - wave;
            let crest = gauss(depth, 0.045 + 0.04 * l);
            let body = if depth > 0.0 {
                (-depth / (0.10 + 0.35 * l)).exp() * 0.55
            } else {
                0.0
            };
            let b = (crest + body) * (0.50 + 0.50 * l);
            (b, crest * l)
        }
        Sweep::Cascade => {
            let trace = 0.24 * gauss(across, 0.04);
            let mut packets = 0.0_f32;
            for k in 0..3 {
                let at = (t * (0.32 + 0.18 * l) + k as f32 / 3.0).fract();
                let size = 0.07 + 0.08 * l;
                packets += gauss(u - at, size) * gauss(across, 0.05 + 0.08 * l);
            }
            let b = trace + packets * (0.55 + 0.45 * l);
            (b, packets * l)
        }
    }
}

/// Rewrites `frame` to cover a plate `w` × `h` points with the set sweep.
pub(super) fn reshape(frame: &mut DotFrame, w: f32, h: f32) {
    let Some((sweep, t, level)) = SWEEP.get() else {
        return;
    };
    let pitch = frame.tuning.spacing.max(1.0);
    let (fw, fh) = (w - 8.0, h - 6.0);
    let mut columns = (fw / pitch).floor().max(2.0) as usize;
    let rows = (fh / pitch).floor().max(2.0) as usize;
    while columns * rows > MAX_DOTS {
        columns -= 1;
    }
    frame.columns = columns;
    frame.rows = rows;
    frame.tuning.columns = columns as f32;
    frame.tuning.rows = rows as f32;
    frame.tuning.width = fw;
    frame.tuning.height = fh;
    frame.pose.width = fw;
    frame.pose.height = fh;
    frame.pose.shift = 0.0;
    frame.pose.live = 1.0;
    frame.pose.grid = -1.0;
    let (half_w, half_h) = (w * 0.5 - 4.0, h * 0.5 - 4.0);
    let radius = half_h;
    let aspect = half_w / half_h;
    let mut dots = Vec::with_capacity(columns * rows);
    for j in 0..rows {
        for i in 0..columns {
            let x = (i as f32 - (columns - 1) as f32 * 0.5) * pitch;
            let y = (j as f32 - (rows - 1) as f32 * 0.5) * pitch;
            // Inside the pill's rounded silhouette, softly.
            let qx = (x.abs() - (half_w - radius)).max(0.0);
            let qy = y.abs();
            let outside = (qx * qx + qy * qy).sqrt() - radius;
            let mask = (1.0 - (outside + 2.0) / 3.0).clamp(0.0, 1.0);
            let u = (x + half_w) / (2.0 * half_w);
            let v = (y + half_h) / (2.0 * half_h);
            let (b, fresh) = shade(sweep, u, v, aspect, t, level);
            let dither = 0.72 + 0.28 * bayer(i, j);
            let b = (b * 1.35 * dither * mask).clamp(0.0, 1.0);
            let fresh = (fresh * mask).clamp(0.0, 1.0);
            dots.push([(b * 65535.0) as u16, (fresh * 65535.0) as u16]);
        }
    }
    frame.dots = dots;
}
