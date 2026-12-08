use super::*;

fn studio() -> Studio {
    let mut st = Studio::new(egui::Context::default());
    st.motion.open = true; // the editor these tests are about (a first start has it folded)
    let mut v = engine::presets::default_settings();
    v["props"]["x"] = serde_json::json!([[0, 0.0, "linear"], [100, 1.0, "linear"], [200, 0.5, "linear"], ["end", 0.0, "linear"]]);
    st.settings = Settings::from_json(&v);
    st.motion.prop = 0;
    st
}
fn xs(st: &Studio) -> Vec<(Option<f64>, f64)> {
    read(&st.settings, "x").iter().map(|k| (k.t, k.v)).collect()
}

#[test]
fn nudge_moves_selected_keys_within_their_neighbours() {
    let mut st = studio();
    let total = st.settings.design_length();
    st.motion.sel = vec![(0, 1), (0, 2)];
    nudge(&mut st, 30.0, 0.25, total);
    let k = xs(&st);
    assert_eq!(k[1], (Some(130.0), 1.25));
    assert_eq!(k[2], (Some(230.0), 0.75));
    // a big nudge stops short of the end key and keeps the order
    nudge(&mut st, 10_000.0, 0.0, total);
    let k = xs(&st);
    assert!(k[2].0.unwrap() < total as f64 && k[1].0 < k[2].0, "{k:?}");
    // the first key at zero and the end key do not move in time
    st.motion.sel = vec![(0, 0), (0, 3)];
    nudge(&mut st, 50.0, 0.0, total);
    let k = xs(&st);
    assert_eq!(k[0].0, Some(0.0));
    assert_eq!(k[3].0, None);
}

#[test]
fn delete_keeps_at_least_one_key_and_undo_brings_them_back() {
    let mut st = studio();
    st.motion.sel = vec![(0, 1), (0, 2)];
    delete_selected(&mut st);
    assert_eq!(xs(&st).len(), 2);
    st.motion.sel = (0..2).map(|i| (0, i)).collect();
    delete_selected(&mut st);
    assert_eq!(xs(&st).len(), 1);
    undo(&mut st);
    assert_eq!(xs(&st).len(), 2);
    undo(&mut st);
    assert_eq!(xs(&st).len(), 4);
    redo(&mut st);
    assert_eq!(xs(&st).len(), 2);
}

#[test]
fn reverse_flip_and_ease_all() {
    let mut st = studio();
    let total = st.settings.design_length() as f64;
    let before = xs(&st);
    reverse(&mut st);
    let after = xs(&st);
    assert_eq!(after.len(), before.len());
    // the first value is now the last and the times are mirrored
    assert_eq!(after.first().map(|k| k.1), before.last().map(|k| k.1));
    assert_eq!(after.last().map(|k| k.1), before.first().map(|k| k.1));
    assert!(after.windows(2).all(|w| w[0].0.unwrap_or(f64::MAX) <= w[1].0.unwrap_or(f64::MAX)));
    assert!(after.iter().all(|k| k.0.is_none_or(|t| t >= 0.0 && t <= total)));
    flip(&mut st);
    let flipped = xs(&st);
    let (lo, hi) = (after.iter().map(|k| k.1).fold(f64::MAX, f64::min), after.iter().map(|k| k.1).fold(f64::MIN, f64::max));
    assert!(flipped.iter().zip(&after).all(|(f, a)| (f.1 - (lo + hi - a.1)).abs() < 1e-6));
    ease_all(&mut st, "smoother");
    assert!(read(&st.settings, "x").iter().all(|k| k.e == "smoother"));
    reset(&mut st);
    assert_eq!(read(&st.settings, "x"), read(&Settings::from_json(&engine::presets::base_settings()), "x"));
}

#[test]
fn a_key_goes_in_at_the_playhead_with_the_curve_value() {
    let mut st = studio();
    let total = st.settings.design_length();
    st.fps = 100.0;
    seek_tau(&mut st, 150.0);
    let at = playhead(&st).unwrap();
    let want = val_at(&st, "x", at.round()) as f64;
    add_key_at_playhead(&mut st, total);
    let k = xs(&st);
    assert!((at - 150.0).abs() < 5.0, "{at}");
    assert!(k.iter().any(|k| k.0 == Some(at.round() as f64) && (k.1 - want).abs() < 2e-3), "{k:?} at {at}");
    assert_eq!(st.motion.sel.len(), 1);
}

/// Run one frame of the editor with the given events and the pointer over it.
fn frame(ctx: &egui::Context, st: &mut Studio, events: Vec<egui::Event>) {
    let mut raw = egui::RawInput::default();
    raw.screen_rect = Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1400.0, 500.0)));
    let mut all = vec![];
    if let Some(egui::Event::Key { modifiers, .. }) = events.first() {
        all.push(egui::Event::ModifiersChanged(*modifiers));
    }
    all.extend(events);
    raw.events = all;
    let _ = ctx.run_ui(raw, |ui| {
        let r = ui.max_rect();
        editor(ui, st, r);
    });
}
fn key(k: Key, mods: egui::Modifiers) -> Vec<egui::Event> {
    vec![egui::Event::Key { key: k, physical_key: Some(k), pressed: true, repeat: false, modifiers: mods }]
}

#[test]
fn keyboard_and_ruler_drive_the_editor() {
    let ctx = egui::Context::default();
    let mut st = studio();
    st.fps = 100.0;
    st.anim.playing = false;
    // the animation starts after its lead-in (the default has one), so the moment 370 ms into it is later on the clock
    st.anim.pos = 370.0 + st.settings.lead;
    let hover = vec![egui::Event::PointerMoved(Pos2::new(900.0, 300.0))];
    frame(&ctx, &mut st, hover.clone());
    frame(&ctx, &mut st, hover.clone());
    // K adds a key at the playhead
    let n0 = xs(&st).len();
    frame(&ctx, &mut st, key(Key::K, egui::Modifiers::NONE));
    assert_eq!(xs(&st).len(), n0 + 1, "{:?}", xs(&st));
    // Delete removes the selection (the new key)
    frame(&ctx, &mut st, key(Key::Delete, egui::Modifiers::NONE));
    assert_eq!(xs(&st).len(), n0);
    // Ctrl+Z brings it back, Ctrl+Y removes it again
    frame(&ctx, &mut st, key(Key::Z, egui::Modifiers::COMMAND));
    assert_eq!(xs(&st).len(), n0 + 1);
    frame(&ctx, &mut st, key(Key::Y, egui::Modifiers::COMMAND));
    assert_eq!(xs(&st).len(), n0);
    // Ctrl+A selects all, arrows move them (the first key at zero and the end key stay)
    frame(&ctx, &mut st, key(Key::A, egui::Modifiers::COMMAND));
    assert_eq!(st.motion.sel.len(), 4);
    // Space toggles the animation card
    let playing = st.anim.playing;
    frame(&ctx, &mut st, key(Key::Space, egui::Modifiers::NONE));
    assert_ne!(st.anim.playing, playing);
    // clicking the ruler scrubs: the ruler is the strip at the top of the plot area
    let at = Pos2::new(700.0, 40.0 + 14.0);
    let before = st.anim.pos;
    frame(&ctx, &mut st, vec![egui::Event::PointerMoved(at)]);
    frame(&ctx, &mut st, vec![egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: true, modifiers: Default::default() }]);
    frame(&ctx, &mut st, vec![egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: false, modifiers: Default::default() }]);
    assert_ne!(st.anim.pos, before, "the ruler click should move the playhead");
}

#[test]
fn box_select_then_drag_moves_every_selected_key() {
    let ctx = egui::Context::default();
    let mut st = studio();
    st.fps = 100.0;
    st.anim.playing = false;
    let btn = |pos, pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
    let (a, b) = (Pos2::new(258.0, 74.0), Pos2::new(1392.0, 486.0));
    frame(&ctx, &mut st, vec![egui::Event::PointerMoved(a)]);
    frame(&ctx, &mut st, vec![btn(a, true)]);
    frame(&ctx, &mut st, vec![egui::Event::PointerMoved(Pos2::new(800.0, 300.0))]);
    frame(&ctx, &mut st, vec![egui::Event::PointerMoved(b)]);
    frame(&ctx, &mut st, vec![btn(b, false)]);
    frame(&ctx, &mut st, vec![]);
    assert_eq!(st.motion.sel.len(), 4, "box select: {:?}", st.motion.sel);
}

#[test]
fn copy_and_paste_put_keys_at_the_playhead() {
    let ctx = egui::Context::default();
    let mut st = studio();
    st.fps = 100.0;
    st.anim.playing = false;
    let hover = vec![egui::Event::PointerMoved(Pos2::new(900.0, 300.0))];
    frame(&ctx, &mut st, hover.clone());
    st.motion.sel = vec![(0, 1)];
    frame(&ctx, &mut st, key(Key::C, egui::Modifiers::COMMAND));
    seek_tau(&mut st, 300.0);
    frame(&ctx, &mut st, key(Key::V, egui::Modifiers::COMMAND));
    let k = xs(&st);
    let at = playhead(&st).unwrap().round() as f64;
    assert!(k.iter().any(|k| k.0 == Some(at) && (k.1 - 1.0).abs() < 1e-9), "{k:?} at {at}");
    assert_eq!(k.len(), 5);
}

/// A mouse drag of the key at (`from`) to (`to`) over several frames.
fn drag(ctx: &egui::Context, st: &mut Studio, from: Pos2, to: Pos2, mods: egui::Modifiers) {
    let btn = |pos, pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: mods };
    let mut first = vec![egui::Event::PointerMoved(from)];
    if mods != egui::Modifiers::NONE {
        first.insert(0, egui::Event::ModifiersChanged(mods));
    }
    frame(ctx, st, first);
    frame(ctx, st, vec![btn(from, true)]);
    for i in 1..=6 {
        let q = Pos2::new(from.x + (to.x - from.x) * i as f32 / 6.0, from.y + (to.y - from.y) * i as f32 / 6.0);
        frame(ctx, st, vec![egui::Event::PointerMoved(q)]);
    }
    frame(ctx, st, vec![btn(to, false)]);
    frame(ctx, st, vec![]);
}

/// Where the editor puts key `t` ms with value `v` in a 1400x500 frame (see `editor`'s layout).
fn at(st: &Studio, t: f32, v: f32) -> Pos2 {
    let parsed = &st.settings;
    let total = parsed.design_length().max(1.0);
    let (lo, hi) = value_range(st, "x", total);
    let (left, right, top, bottom) = (266.0, 1382.0, 71.0, 488.0);
    Pos2::new(left + t / total * (right - left), bottom - (v - lo) / (hi - lo) * (bottom - top))
}

#[test]
fn dragging_a_selected_key_moves_the_whole_selection() {
    let ctx = egui::Context::default();
    let mut st = studio();
    st.fps = 100.0;
    st.anim.playing = false;
    frame(&ctx, &mut st, vec![]);
    st.motion.sel = vec![(0, 1), (0, 2)];
    st.motion.snap_ms = 0.0;
    let start = at(&st, 100.0, 1.0);
    let (px_per_ms, _) = (at(&st, 1.0, 0.0).x - at(&st, 0.0, 0.0).x, 0);
    drag(&ctx, &mut st, start, Pos2::new(start.x - 40.0 * px_per_ms, start.y + 30.0), egui::Modifiers::NONE);
    let k = xs(&st);
    assert_eq!(k[1].0, Some(60.0), "{k:?}");
    assert_eq!(k[2].0, Some(160.0), "{k:?}");
    // both moved by the same value too
    assert!(k[1].1 < 1.0 && ((1.0 - k[1].1) - (0.5 - k[2].1)).abs() < 1e-6, "{k:?}");
}

#[test]
fn shift_locks_a_drag_to_one_axis_and_snapping_rounds_times() {
    let ctx = egui::Context::default();
    let mut st = studio();
    st.fps = 100.0;
    st.anim.playing = false;
    frame(&ctx, &mut st, vec![]);
    st.motion.snap_ms = 0.0;
    // mostly sideways with shift: the value must not change
    let start = at(&st, 100.0, 1.0);
    let px = at(&st, 1.0, 0.0).x - at(&st, 0.0, 0.0).x;
    drag(&ctx, &mut st, start, Pos2::new(start.x + 20.0 * px, start.y + 8.0), egui::Modifiers::SHIFT);
    let k = xs(&st);
    assert_eq!(k[1].1, 1.0, "{k:?}");
    assert_eq!(k[1].0, Some(120.0), "{k:?}");
    // with snapping on, a drag to 133 ms lands on a round time
    st.motion.snap_ms = 10.0;
    st.motion.sel.clear();
    let start = at(&st, 120.0, 1.0);
    drag(&ctx, &mut st, start, Pos2::new(start.x + 13.0 * px, start.y), egui::Modifiers::NONE);
    let t = xs(&st)[1].0.unwrap();
    assert!(t != 133.0 && (t % 5.0 == 0.0 || t % 10.0 == 0.0 || t % 2.0 == 0.0), "snapped to {t}");
}

#[test]
fn the_ruler_snaps_the_playhead_to_the_chosen_resolution() {
    let ctx = egui::Context::default();
    let mut st = studio();
    st.fps = 240.0;
    st.anim.playing = false;
    frame(&ctx, &mut st, vec![]);
    let total = st.settings.design_length();
    // x of 137 ms on the ruler (the plot runs from 266 to 1382 over the whole animation)
    let x = 266.0 + 137.0 / total * (1382.0 - 266.0);
    let at = Pos2::new(x, 40.0 + 14.0);
    for (res, want) in [(25.0, 125.0), (50.0, 150.0), (100.0, 100.0), (5.0, 135.0)] {
        st.motion.snap_ms = res;
        let btn = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
        frame(&ctx, &mut st, vec![egui::Event::PointerMoved(at)]);
        frame(&ctx, &mut st, vec![btn(true)]);
        frame(&ctx, &mut st, vec![btn(false)]);
        frame(&ctx, &mut st, vec![]);
        let h = playhead(&st).unwrap();
        assert_eq!(h, want, "snap {res}: playhead at {h}, wanted {want}");
    }
    // snapping off: the click lands where it was made
    st.motion.snap_ms = 0.0;
    let btn = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
    frame(&ctx, &mut st, vec![egui::Event::PointerMoved(at)]);
    frame(&ctx, &mut st, vec![btn(true)]);
    frame(&ctx, &mut st, vec![btn(false)]);
    assert!((playhead(&st).unwrap() - 137.0).abs() < 4.0);
}

#[test]
fn the_dock_draws_open_and_folded() {
    let ctx = egui::Context::default();
    let mut st = studio();
    st.frames = vec![None; 10];
    let run = |ctx: &egui::Context, st: &mut Studio| {
        let mut raw = egui::RawInput::default();
        raw.screen_rect = Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1400.0, 800.0)));
        let _ = ctx.run_ui(raw, |ui| dock(ui, st));
    };
    assert!(st.motion.open, "the dock starts open");
    run(&ctx, &mut st);
    st.motion.open = false;
    run(&ctx, &mut st);
    st.motion.open = true;
    run(&ctx, &mut st);
}

#[test]
fn dragging_the_top_edge_resizes_the_dock_and_it_stays() {
    let ctx = egui::Context::default();
    let mut st = studio();
    st.motion.height = 360.0;
    let run = |ctx: &egui::Context, st: &mut Studio, events: Vec<egui::Event>| {
        let mut raw = egui::RawInput::default();
        raw.screen_rect = Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1400.0, 900.0)));
        raw.events = events;
        let _ = ctx.run_ui(raw, |ui| dock(ui, st));
    };
    assert_eq!(st.motion.height, 360.0);
    let btn = |pos, pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
    let top = 900.0 - 360.0;
    let a = Pos2::new(700.0, top + 3.0);
    run(&ctx, &mut st, vec![egui::Event::PointerMoved(a)]);
    run(&ctx, &mut st, vec![btn(a, true)]);
    for i in 1..=5 {
        run(&ctx, &mut st, vec![egui::Event::PointerMoved(Pos2::new(700.0, a.y - 10.0 * i as f32))]);
    }
    run(&ctx, &mut st, vec![btn(Pos2::new(700.0, a.y - 50.0), false)]);
    run(&ctx, &mut st, vec![]);
    assert!((st.motion.height - 410.0).abs() < 1.0, "height {}", st.motion.height);
    // and frames later it is still that tall
    for _ in 0..3 {
        run(&ctx, &mut st, vec![]);
    }
    assert!((st.motion.height - 410.0).abs() < 1.0);
    // never smaller than usable, never taller than the window leaves room for
    st.motion.height = 5000.0;
    run(&ctx, &mut st, vec![]);
    let top2 = 900.0 - 660.0;
    let b = Pos2::new(700.0, top2 + 3.0);
    run(&ctx, &mut st, vec![egui::Event::PointerMoved(b)]);
    run(&ctx, &mut st, vec![btn(b, true)]);
    run(&ctx, &mut st, vec![egui::Event::PointerMoved(Pos2::new(700.0, b.y + 20.0))]);
    run(&ctx, &mut st, vec![egui::Event::PointerMoved(Pos2::new(700.0, b.y + 400.0))]);
    run(&ctx, &mut st, vec![btn(Pos2::new(700.0, b.y + 400.0), false)]);
    assert!(st.motion.height >= 300.0 && st.motion.height <= 660.0, "{}", st.motion.height);
}

#[test]
fn the_key_strip_edits_the_selected_key() {
    let ctx = egui::Context::default();
    let mut st = studio();
    st.motion.sel = vec![(0, 1)];
    frame(&ctx, &mut st, vec![]);
    // the strip filled its boxes from the key (100 ms, 1)
    assert_eq!(st.bufs.get("mkey:0:1:0").map(String::as_str), Some("100"));
    assert_eq!(st.bufs.get("mkey:0:1:1").map(String::as_str), Some("1"));
    // typing into the boxes goes through the same edit the old rows used
    crate::state::edit_key(&mut st.settings, "x", 1, 0, "120");
    crate::state::edit_key(&mut st.settings, "x", 1, 1, "0.8");
    crate::state::edit_key(&mut st.settings, "x", 1, 2, "bounce");
    let k = read(&st.settings, "x");
    assert_eq!((k[1].t, k[1].v as f32, k[1].e.as_str()), (Some(120.0), 0.8, "bounce"));
}

#[test]
fn any_window_size_draws_without_running_away() {
    let ctx = egui::Context::default();
    let mut st = studio();
    st.frames = vec![None; 50];
    st.fps = 100.0;
    for (w, h) in [(120.0, 90.0), (420.0, 300.0), (900.0, 500.0), (1000.0, 600.0), (1280.0, 720.0), (1600.0, 940.0), (2560.0, 1440.0), (3840.0, 2160.0)] {
        for open in [true, false] {
            st.motion.open = open;
            for card in [1.0, 3.0, 12.0] {
                st.anim.zoom = card;
                let mut raw = egui::RawInput::default();
                raw.screen_rect = Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(w, h)));
                let out = ctx.run_ui(raw, |ui| dock(ui, &mut st));
                assert!(out.shapes.len() < 20_000, "{w}x{h} open {open} zoom {card}: {} shapes", out.shapes.len());
            }
        }
    }
    st.motion.open = true;
}

#[test]
fn the_time_field_moves_the_playhead_to_what_is_typed() {
    let ctx = egui::Context::default();
    let mut st = studio();
    st.fps = 240.0;
    st.anim.playing = true;
    let at = Pos2::new(1290.0, 20.0);
    let btn = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
    frame(&ctx, &mut st, vec![egui::Event::PointerMoved(at)]);
    frame(&ctx, &mut st, vec![btn(true)]);
    frame(&ctx, &mut st, vec![btn(false)]);
    // clear what is there, then type 250
    frame(&ctx, &mut st, vec![egui::Event::Key { key: Key::A, physical_key: Some(Key::A), pressed: true, repeat: false, modifiers: egui::Modifiers::COMMAND }]);
    frame(&ctx, &mut st, vec![egui::Event::Text("250".into())]);
    frame(&ctx, &mut st, vec![]);
    let h = playhead(&st).unwrap();
    assert_eq!(h, 250.0, "playhead {h}, field {:?}", st.bufs.get("motion-time"));
    assert!(!st.anim.playing, "typing a time pauses the preview");
}

#[test]
fn a_big_preview_never_squeezes_the_graph() {
    let ctx = egui::Context::default();
    let mut st = studio();
    st.frames = vec![None; 50];
    st.fps = 100.0;
    for (w, h) in [(1280.0, 720.0), (1600.0, 940.0), (2560.0, 1440.0)] {
        st.anim.zoom = 12.0;
        let mut raw = egui::RawInput::default();
        raw.screen_rect = Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(w, h)));
        let _ = ctx.run_ui(raw, |ui| dock(ui, &mut st));
        // the list (214) and the graph (at least 300) keep their room; the preview gets at most 45% and fits in the dock's height
        assert!(st.anim.limit.0 <= w * 0.45 + 0.5, "{w}: {:?}", st.anim.limit);
        assert!(st.anim.limit.0 <= w - 214.0 - 300.0 - 24.0 + 0.5 || st.anim.limit.0 < crate::ui::card_min_width(&st), "{w}: {:?}", st.anim.limit);
        assert!(st.anim.limit.1 <= st.motion.height, "{h}: {:?}", st.anim.limit);
        let size = crate::ui::anim_card_size(&ctx, &st);
        assert!((size.x <= st.anim.limit.0 + 16.0 + 0.5 || size.x <= crate::ui::card_min_width(&st) + 0.5) && size.y <= st.anim.limit.1 + 100.0, "card {size:?} limit {:?}", st.anim.limit);
    }
}

#[test]
fn baking_the_shift_keeps_the_animation_and_zeroes_the_shift() {
    for shift in [-100.0f64, 80.0, -250.0, 37.0] {
        let mut st = Studio::new(egui::Context::default());
        let mut v = engine::presets::default_settings();
        v["color_on"] = serde_json::json!(true);
        v["color_keys"] = serde_json::json!([[0, "#ffffff", "linear"], [200, "#ff8487", "smoother"], ["end", "#3060ff", "linear"]]);
        v["shift"] = serde_json::json!(shift);
        st.settings = Settings::from_json(&v);
        let before = st.settings.clone();
        let total = before.design_length();
        assert!(bake_shift(&mut st));
        let after = st.settings.clone();
        assert_eq!(after.shift, 0.0);
        assert!((after.design_length() - total).abs() < 0.01, "length {} -> {}", total, after.design_length());
        // the picture at every moment of the loop is the same: old curve at clamp(t + shift), new curve at t
        for step in 0..=220 {
            let t = step as f32 / 220.0 * total;
            let tau = (t + shift as f32).clamp(0.0, total);
            for pid in ["x", "y", "sx", "sy", "rot", "alpha", "blur"] {
                let (a, b) = (keys::eval(before.prop(pid), tau, total), keys::eval(after.prop(pid), t, total));
                assert!((a - b).abs() < 0.01 * (1.0 + a.abs()), "shift {shift} {pid} at {t}: {a} vs {b}");
            }
            let (ca, cb) = (keys::eval_color(&before.color_keys, tau, total), keys::eval_color(&after.color_keys, t, total));
            assert!((0..3).all(|k| (ca[k] - cb[k]).abs() < 1.5), "shift {shift} colour at {t}: {ca:?} vs {cb:?}");
        }
        // the frames themselves agree, not only the curves
        let fa = engine::gen::build_frames(&before, 1, &Default::default());
        let fb = engine::gen::build_frames(&after, 1, &Default::default());
        assert_eq!(fa.len(), fb.len());
        let (mut worst, mut sum, mut cnt) = (0.0f32, 0.0f64, 0usize);
        for (x, y) in fa.iter().zip(&fb) {
            match (x, y) {
                (Some(x), Some(y)) => {
                    for (p, q) in x.px.iter().zip(&y.px) {
                        let d = (0..4).map(|c| (p[c] - q[c]).abs()).fold(0.0, f32::max);
                        worst = worst.max(d);
                        sum += d as f64;
                        cnt += 1;
                    }
                }
                (None, None) => {}
                (Some(x), None) | (None, Some(x)) => worst = worst.max(x.px.iter().map(|p| p[3]).fold(0.0, f32::max)),
            }
        }
        // a picture is a few rounded sizes and soft edges: a rounded size can flip by a pixel in one frame, so the worst pixel may move by a few percent, the average by nothing
        let mean = sum / cnt.max(1) as f64;
        assert!(worst < 0.2 && mean < 0.001, "shift {shift}: frames differ by {worst} (mean {mean})");
        // undo gives the shift and the old keys back
        undo(&mut st);
        assert_eq!(st.settings.shift as f64, shift);
        assert_eq!(st.settings.prop("blur").len(), before.prop("blur").len());
    }
}

#[test]
fn baking_leaves_few_points_to_work_with() {
    let mut st = Studio::new(egui::Context::default());
    st.settings = engine::presets::startup();
    st.settings.shift = -100.0;
    assert!(bake_shift(&mut st));
    let count = |pid: &str| read(&st.settings, pid).len();
    eprintln!("points after baking: {:?}", ["x", "y", "sx", "sy", "rot", "alpha", "blur"].map(|p| (p, count(p))));
    // a straight step cut by the window stays a straight step: the position has its ends and the hold, nothing more
    assert_eq!(count("x"), 3, "{:?}", read(&st.settings, "x"));
    // the eased ones keep a handful of points, not a point every 5 ms
    for pid in ["y", "rot", "sx", "sy", "alpha", "blur"] {
        assert!(count(pid) <= 14, "{pid} has {} points", count(pid));
    }
}

#[test]
fn baking_does_nothing_without_a_shift() {
    let mut st = Studio::new(egui::Context::default());
    st.settings = engine::presets::startup();
    st.settings.shift = 0.0;
    let keep = st.settings.props.clone();
    assert!(!bake_shift(&mut st));
    assert_eq!(st.settings.props, keep);
}

#[test]
fn steps_are_round() {
    assert_eq!(nice_step(7.0), 10.0);
    assert_eq!(nice_step(0.3), 0.5);
    assert_eq!(nice_step(21.0), 25.0);
}
