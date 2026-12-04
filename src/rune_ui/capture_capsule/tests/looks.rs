// ── Appearance options (wave behind controls, no timer) and bottom edge ──

/// A recording still in `look`, its background wave having heard `levels`.
fn look_still(look: super::looks::Look, levels: &[f32], dark: bool) -> Runtime<CapsuleState> {
    let (_, pres) = stills()
        .into_iter()
        .find(|(name, _)| *name == "recording")
        .unwrap();
    super::looks::set(look);
    let mut state = CapsuleState::still(pres, "0:07", None);
    state.surface.metered = true;
    super::looks::compact_for(&mut state, look);
    state.scope = Some(super::scope::heard(
        levels.iter().copied(),
        state.surface.shell[2],
    ));
    let mut rt =
        crate::rune_ui::offscreen::runtime(state, view, (PANEL_W, PANEL_H), env(dark), text());
    rt.settle_all();
    rt.frame(0.0);
    rt
}

/// `HEX_ANNOTATE_OPTIONS=<folder>` draws the recording capsule's v2
/// wave-behind-controls appearance options at 2×, quiet and speaking, dark
/// and light:
/// - Option A (`option-a-subtle-wave`): wired live
/// - Option B (`option-b-hud-plate`): dictation-HUD dark obsidian plate
/// - Option C (`option-c-scrim-controls`): frosted scrim buttons over vivid wave
#[test]
#[ignore = "writes previews only when asked"]
fn annotate_look_options() {
    use super::looks::{Look, LookFrames};
    let Some(folder) = std::env::var_os("HEX_ANNOTATE_OPTIONS") else {
        return;
    };
    let folder = std::path::PathBuf::from(folder);
    std::fs::create_dir_all(&folder).unwrap();
    let Ok(gpu) = rune::render::Gpu::try_new(rune::render::Gpu::instance(), None) else {
        eprintln!("skipping the appearance options: no GPU adapter");
        return;
    };
    let height = TOP + 40.0 + 36.0;
    for (level, levels) in [
        ("quiet", vec![0.0; 90]),
        ("speaking", super::scope::phrase(90, 0.14)),
    ] {
        for dark in [true, false] {
            let theme = if dark { "dark" } else { "light" };
            let options: [(&str, Look); 3] = [
                ("option-a-subtle-wave", Look::SubtleWave),
                ("option-b-hud-plate", Look::HudPlate),
                ("option-c-scrim-controls", Look::ScrimControls),
            ];
            for (name, look) in options {
                let mut rt = look_still(look, &levels, dark);
                let mut frames = LookFrames::for_look(look);
                let (w, h, pixels) = composed(&gpu, &mut rt, &mut frames, height);
                let path = folder.join(format!("{name}-{level}-{theme}.png"));
                rune::render::write_png(&path, w, h, &pixels).unwrap();
            }
        }
    }
    super::looks::set(Look::SubtleWave);
}

/// `HEX_CAPSULE_BOTTOM=<folder>` draws the capsule over the Dock, the whole
/// panel, light and dark: recording (its background wave speaking), the
/// routing list open above the pill, and the Always… popover.
#[test]
#[ignore = "writes previews only when asked"]
fn renders_the_bottom_edge() {
    let Some(folder) = std::env::var_os("HEX_CAPSULE_BOTTOM") else {
        return;
    };
    super::surface::FIXTURE_SHORTCUT.set(true);
    let folder = std::path::PathBuf::from(folder);
    std::fs::create_dir_all(&folder).unwrap();
    let Ok(gpu) = rune::render::Gpu::try_new(rune::render::Gpu::instance(), None) else {
        eprintln!("skipping the bottom edge: no GPU adapter");
        return;
    };
    for (name, from) in [
        ("recording", "recording"),
        ("list", "list-guess"),
        ("always", "always-open"),
        ("sent", "sent"),
    ] {
        let (_, pres) = stills().into_iter().find(|(n, _)| *n == from).unwrap();
        for dark in [false, true] {
            let theme = if dark { "dark" } else { "light" };
            let mut state = CapsuleState::still(pres.clone(), "0:07", thumb());
            if name == "recording" {
                state = state.hearing(super::scope::phrase(90, 0.14));
            }
            state.surface.bottom = true;
            let mut rt = crate::rune_ui::offscreen::runtime(
                state,
                view,
                (PANEL_W, PANEL_H),
                env(dark),
                text(),
            );
            rt.settle_all();
            rt.frame(0.0);
            let mut frames = super::TraceFrames::default();
            let (w, h, pixels) = composed(&gpu, &mut rt, &mut frames, PANEL_H);
            let path = folder.join(format!("bottom-{name}-{theme}.png"));
            rune::render::write_png(&path, w, h, &pixels).unwrap();
        }
    }
}

/// `HEX_ANNOTATE_SWEEP=<folder>` draws Option B's dark plate with each
/// corner-sweep shape (`sweep.rs`) through the real Dot scope painter:
/// quiet and speaking stills, dark and light desktops, and a 2 s motion
/// sequence per shape (`<name>-motion-NN.png`, dark).
#[test]
#[ignore = "writes previews only when asked"]
fn annotate_sweep_options() {
    use super::looks::{Look, LookFrames};
    use super::sweep::{self, Sweep};
    let Some(folder) = std::env::var_os("HEX_ANNOTATE_SWEEP") else {
        return;
    };
    let folder = std::path::PathBuf::from(folder);
    std::fs::create_dir_all(&folder).unwrap();
    let Ok(gpu) = rune::render::Gpu::try_new(rune::render::Gpu::instance(), None) else {
        eprintln!("skipping the sweep options: no GPU adapter");
        return;
    };
    let height = TOP + 40.0 + 36.0;
    let voice = super::scope::phrase(90, 0.14);
    let shapes = [
        ("option-1-ribbon", Sweep::Ribbon),
        ("option-2-corner-bloom", Sweep::Bloom),
        ("option-3-tide", Sweep::Tide),
        ("option-4-cascade", Sweep::Cascade),
    ];
    let mut draw = |name: String, shape: Sweep, t: f32, level: f32, dark: bool| {
        sweep::set(Some((shape, t, level)));
        let mut rt = look_still(Look::HudPlate, &voice, dark);
        let mut frames = LookFrames::for_look(Look::HudPlate);
        let (w, h, pixels) = composed(&gpu, &mut rt, &mut frames, height);
        rune::render::write_png(&folder.join(format!("{name}.png")), w, h, &pixels).unwrap();
    };
    for (name, shape) in shapes {
        for dark in [true, false] {
            let theme = if dark { "dark" } else { "light" };
            draw(format!("{name}-quiet-{theme}"), shape, 1.0, 0.0, dark);
            draw(format!("{name}-speaking-{theme}"), shape, 1.0, 0.8, dark);
        }
        for step in 0..24 {
            let t = step as f32 / 12.0;
            let level = (0.5 + 0.5 * (t * 2.6).sin()).powf(1.5) * 0.9;
            draw(format!("{name}-motion-{step:02}"), shape, t, level, true);
        }
    }
    sweep::set(None);
    super::looks::set(Look::SubtleWave);
}
