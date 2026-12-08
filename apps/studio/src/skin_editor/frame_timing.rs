use super::*;
use crate::studio::Studio;

/// `cargo test --release -p studio frame_timing -- --ignored --nocapture`: the CPU time of one frame of the skin editor.
#[test]
#[ignore]
fn one_frame_of_the_editor() {
    let ctx = egui::Context::default();
    ctx.set_pixels_per_point(1.6);
    let mut st = Studio::new(ctx.clone());
    let d = std::env::temp_dir().join("ss-frame-timing");
    std::fs::create_dir_all(&d).unwrap();
    let mut rgba = vec![];
    for y in 0..900usize {
        for x in 0..900usize {
            rgba.extend([(x / 4) as u8, (y / 4) as u8, 128, 255]);
        }
    }
    let img = Img::from_straight_u8(900, 900, &rgba);
    edit::save_png(&d.join("big.png"), &img).unwrap();
    for i in 0..160 {
        edit::save_png(&d.join(format!("a{i:03}.png")), &Img::new(32, 32)).unwrap();
    }
    st.skin_ed.open_skin(&d).unwrap();
    st.skin_ed.open_picture(&d.join("big.png"), None).unwrap();
    st.skin_ed.set_ops(vec![Op::Resize { w: 1800, h: 1800, mode: Resample::Smooth }, Op::deband(0.5, 0.0)]);
    let (r, dims) = compute(st.skin_ed.source.as_ref().unwrap(), &st.skin_ed.active_ops());
    st.skin_ed.dims = dims;
    st.skin_ed.result = Some(Arc::new(r));
    let run = |st: &mut Studio| {
        let mut raw = egui::RawInput::default();
        raw.screen_rect = Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(2576.0 / 1.6, 1408.0 / 1.6)));
        let t = std::time::Instant::now();
        let out = ctx.run_ui(raw, |ui| st.with_editor(|ed, h| draw(ui, ed, h)));
        let ran = t.elapsed();
        let t = std::time::Instant::now();
        let prims = ctx.tessellate(out.shapes, out.pixels_per_point);
        let tess = t.elapsed();
        (ran, tess, prims.len())
    };
    let first = run(&mut st);
    eprintln!("first frame: run {:?}, tessellate {:?}, {} primitives", first.0, first.1, first.2);
    let mut total = (std::time::Duration::ZERO, std::time::Duration::ZERO);
    for _ in 0..20 {
        let f = run(&mut st);
        total.0 += f.0;
        total.1 += f.1;
    }
    eprintln!("steady frame: run {:?}, tessellate {:?}", total.0 / 20, total.1 / 20);
    let _ = std::fs::remove_dir_all(&d);
}
