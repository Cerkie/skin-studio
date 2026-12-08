use super::*;

#[test]
fn pressing_the_logo_bounces_it_and_tells_when_there_is_nothing_to_play() {
    let ctx = egui::Context::default();
    let mut st = Studio::new(ctx.clone());
    st.cfg.muted = true; // the test must not make a sound
    let at = Pos2::new(28.0, 28.0);
    let run = |st: &mut Studio, events: Vec<egui::Event>| {
        let mut raw = egui::RawInput::default();
        raw.screen_rect = Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(400.0, 100.0)));
        raw.events = events;
        let out = ctx.run_ui(raw, |ui| logo(ui, st));
        out.shapes.len()
    };
    let btn = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
    run(&mut st, vec![egui::Event::PointerMoved(at)]);
    assert!(st.logo.pressed.is_none());
    let resting = run(&mut st, vec![]);
    run(&mut st, vec![btn(true)]);
    let shapes = run(&mut st, vec![btn(false)]);
    assert!(st.logo.pressed.is_some(), "the press is noted");
    assert!(st.logo.tex.is_some(), "the logo picture is loaded");
    assert!(st.status.contains("turn it on"), "muted: says where the sound is: {}", st.status);
    assert!(shapes > resting, "the ring is drawn on top of the bounce ({shapes} shapes vs {resting})");
}

#[test]
fn the_hit_sound_of_the_picked_skin_is_found_in_a_skin_folder() {
    let dir = std::env::temp_dir().join(format!("ss-skin-hit-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("skin.ini"), "[General]\nName: t\nVersion: 2.5\n").unwrap();
    std::fs::write(dir.join("normal-hitnormal.wav"), b"RIFF").unwrap();
    let mut st = Studio::new(egui::Context::default());
    st.cfg.skin = dir.to_string_lossy().to_string();
    st.cfg.sound_skin = String::new();
    let found = st.skin_hitsound().expect("found");
    assert!(found.ends_with("normal-hitnormal.wav"), "{found:?}");
    // a skin without one (Argon) and no fallback: nothing
    st.cfg.skin = "argon".into();
    assert!(st.skin_hitsound().is_none());
    let _ = std::fs::remove_dir_all(&dir);
}
