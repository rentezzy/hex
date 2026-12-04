// ── The bottom edge ──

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
