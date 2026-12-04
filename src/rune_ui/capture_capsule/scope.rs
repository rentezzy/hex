//! The recording's listening field: the dictation HUD's Dot scope after the
//! timer, lit by the microphone the recording hears. It is the meeting
//! capsule's header field (`meeting_capsules::waveform`), narrower, drawn
//! over the lead by the overlay's compositor.

use std::time::{Duration, Instant};

use rune::compose::Frame;

use super::CapsuleState;
use super::flow::Pres;
use super::surface::CHIP_H;
use crate::rune_hud::dot_scope::{Hold, PLATE_HEIGHT};
use crate::rune_ui::meeting_capsules::waveform::{Field, Listening};

const KEY: &str = "annotate-scope";
/// The field after the timer: 18 of the HUD's columns at its own pitch.
pub(crate) const WIDTH: f32 = 48.0;
/// From the digits to the field's first column.
pub(crate) const GAP: f32 = 8.0;
/// Light, the HUD's warm dots vanish on the capsule's light surface, so
/// the field takes the recording's coral, which the HUD keeps for a
/// failure. Dark, it keeps the HUD's own colours.
const LIGHT_TINT: f32 = 1.0;

/// The field's place in the lead, `x` from the lead's left.
pub(super) fn slot(x: f32) -> rune::El {
    rune::el()
        .key(KEY)
        .absolute(x, (CHIP_H - PLATE_HEIGHT) * 0.5)
        .size(WIDTH, PLATE_HEIGHT)
        .transition(rune::Transition::none())
        .a11y_hidden()
}

/// A field `WIDTH` wide, held by its left end beside the timer.
fn field(now: Instant) -> Box<Listening> {
    let mut wave = Listening::new(now);
    wave.fit(WIDTH, Hold::Left);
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
    let wave = s.scope.get_or_insert_with(|| field(now));
    wave.set_reduced(s.surface.reduced);
    let changed = wave.sample(now, [level.unwrap_or(0.0), 0.0]);
    tx.wake_after(Duration::from_millis(if wave.moving() { 16 } else { 50 }));
    changed
}

/// Paints the field over its slot after the UI, as the slot presents (its
/// lead's entry and exit fades included). Once a recording ends and its
/// lead has gone, the field goes with it.
pub(super) fn paint(painter: &mut Field, f: &mut Frame<'_, CapsuleState>) {
    let Some((rect, opacity)) = f.rt.presented(KEY) else {
        *painter = Field::default();
        if !matches!(f.rt.state.surface.pres, Pres::Recording { .. }) || !f.rt.state.surface.metered
        {
            f.rt.state.scope = None;
        }
        return;
    };
    let dark = f.rt.env.system_dark;
    let reduced = f.rt.reduced_motion || f.rt.state.surface.reduced;
    let Some(wave) = f.rt.state.scope.as_mut() else {
        return;
    };
    wave.set_reduced(reduced);
    let Some(mut drawn) = wave.take() else {
        return;
    };
    drawn.pose.fail = if dark { 0.0 } else { LIGHT_TINT };
    painter.paint(f, rect, opacity, &mut drawn);
    if let Some(wave) = f.rt.state.scope.as_mut() {
        wave.put(drawn);
    }
}

/// A field that has heard `levels`, one a frame at 60 Hz, for stills.
#[cfg(test)]
pub(super) fn heard(levels: impl IntoIterator<Item = f32>) -> Box<Listening> {
    let start = Instant::now();
    let mut wave = field(start);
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
        let speaking = heard(phrase(90, 0.12));
        assert!(speaking.moving());
        let quiet = heard(vec![0.0; 90]);
        assert!(!quiet.moving());
    }
}
