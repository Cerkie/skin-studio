use super::*;
use crate::studio::Studio;

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("ss-skined-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn picture(w: usize, h: usize) -> Img {
    let mut rgba = vec![];
    for y in 0..h {
        for x in 0..w {
            rgba.extend([(x * 255 / w.max(1)) as u8, (y * 255 / h.max(1)) as u8, 128, if (x + y) % 5 == 0 { 120 } else { 255 }]);
        }
    }
    Img::from_straight_u8(w, h, &rgba)
}

#[test]
fn the_wheel_zooms_in_steps_that_land_on_whole_multiples() {
    // up from 100 % by 25 to 400, then by 50 to 800, then by 100
    let mut p = 100.0;
    let mut seen = vec![];
    for _ in 0..24 {
        p = zoom_step(p, true);
        seen.push(p);
    }
    for z in [200.0, 400.0, 800.0, 1200.0] {
        assert!(seen.contains(&z), "{z} in {seen:?}");
    }
    assert_eq!(&seen[..3], &[125.0, 150.0, 175.0]);
    assert_eq!(zoom_step(400.0, true), 450.0);
    assert_eq!(zoom_step(400.0, false), 375.0);
    assert_eq!(zoom_step(800.0, false), 750.0);
    // an odd zoom (Fit) goes to the next step either way
    assert_eq!(zoom_step(137.0, true), 150.0);
    assert_eq!(zoom_step(137.0, false), 125.0);
    assert_eq!(zoom_step(25.0, false), 20.0);
    assert_eq!(zoom_step(5.0, false), 5.0);
}

#[test]
fn an_osk_opens_from_its_list_and_is_unpacked_as_it_is_used() {
    let d = tmp("lazyosk");
    let osk = d.join(format!("lazy-{}.osk", std::process::id()));
    {
        use std::io::Write;
        let mut z = zip::ZipWriter::new(std::fs::File::create(&osk).unwrap());
        let o = zip::write::SimpleFileOptions::default();
        z.start_file("skin.ini", o).unwrap();
        z.write_all(b"[General]\nName: Lazy\n").unwrap();
        for name in ["hitcircle.png", "fonts/score-0.png"] {
            z.start_file(name, o).unwrap();
            let p = d.join("pic.png");
            edit::save_png(&p, &picture(6, 4)).unwrap();
            z.write_all(&std::fs::read(&p).unwrap()).unwrap();
        }
        z.start_file("normal-hitnormal.wav", o).unwrap();
        z.write_all(b"RIFF").unwrap();
        z.finish().unwrap();
    }
    let mut ed = SkinEditor::default();
    ed.open_skin(&osk).unwrap();
    let dir = ed.dir.clone().unwrap();
    // listed at once, skin.ini read, the pictures not there yet
    assert_eq!(ed.files.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), vec!["hitcircle.png", "fonts/score-0.png"]);
    assert_eq!(ed.ini.name, "Lazy");
    assert!(!dir.join("hitcircle.png").exists());
    // a picture opened first is unpacked then
    ed.open_picture(&dir.join("hitcircle.png"), None).unwrap();
    assert_eq!(ed.source.as_ref().unwrap().w, 6);
    // packing finishes it: everything is there, and the next open uses the folder as it is
    ed.filling().unwrap().finish().unwrap();
    assert!(dir.join("fonts").join("score-0.png").is_file() && dir.join("normal-hitnormal.wav").is_file());
    std::fs::write(dir.join("hitcircle.png"), b"edited").unwrap();
    let mut again = SkinEditor::default();
    again.open_skin(&osk).unwrap();
    assert!(again.filling().is_none());
    assert_eq!(std::fs::read(dir.join("hitcircle.png")).unwrap(), b"edited");
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn going_between_1x_and_2x_keeps_the_picture_where_it_is() {
    let d = tmp("pair");
    edit::save_png(&d.join("cursor@2x.png"), &picture(40, 20)).unwrap();
    edit::save_png(&d.join("cursor.png"), &picture(20, 10)).unwrap();
    edit::save_png(&d.join("hitcircle.png"), &picture(20, 10)).unwrap();
    let mut ed = SkinEditor::default();
    ed.open_skin(&d).unwrap();
    ed.open_picture(&d.join("cursor@2x.png"), None).unwrap();
    (ed.zoom, ed.pan) = (8.0, Vec2::new(30.0, -12.0));
    // the 1x is shown twice as large, in the same place: the same size on the screen
    ed.open_picture(&d.join("cursor.png"), None).unwrap();
    assert_eq!((ed.zoom, ed.pan), (16.0, Vec2::new(30.0, -12.0)));
    ed.open_picture(&d.join("cursor@2x.png"), None).unwrap();
    assert_eq!(ed.zoom, 8.0);
    // another picture is fit anew, and so is the pair with the switch off
    ed.open_picture(&d.join("hitcircle.png"), None).unwrap();
    assert_eq!((ed.zoom, ed.pan), (0.0, Vec2::ZERO));
    ed.open_picture(&d.join("cursor@2x.png"), None).unwrap();
    (ed.zoom, ed.pair_zoom) = (8.0, false);
    ed.open_picture(&d.join("cursor.png"), None).unwrap();
    assert_eq!(ed.zoom, 0.0);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_skin_folder_lists_its_pictures_with_their_sizes() {
    let d = tmp("list");
    edit::save_png(&d.join("hitcircle.png"), &picture(20, 10)).unwrap();
    edit::save_png(&d.join("hitcircle@2x.png"), &picture(40, 20)).unwrap();
    std::fs::create_dir_all(d.join("extra")).unwrap();
    edit::save_png(&d.join("extra").join("cursor.png"), &picture(8, 8)).unwrap();
    std::fs::write(d.join("skin.ini"), "[General]").unwrap();
    let mut ed = SkinEditor::default();
    ed.open_skin(&d).unwrap();
    let names: Vec<&str> = ed.files.iter().map(|f| f.name.as_str()).collect();
    // the skin's own pictures first, then those of its sub folders
    assert_eq!(names, vec!["hitcircle.png", "hitcircle@2x.png", "extra/cursor.png"]);
    // the sizes come with the thumbnails (reading every picture's header first made a large skin take seconds to open)
    assert_eq!(ed.files[1].size, None);
    ed.got_thumb(&egui::Context::default(), ed.thumb_gen, ed.files[1].path.clone(), (40, 20), [1, 1], vec![0; 4]);
    assert_eq!(ed.files[1].size, Some((40, 20)));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn edits_save_over_the_file_keep_a_backup_and_pack_into_an_osk() {
    let d = tmp("save");
    let file = d.join("hitcircle@2x.png");
    let original = picture(40, 20);
    edit::save_png(&file, &original).unwrap();
    let mut ed = SkinEditor::default();
    ed.open_skin(&d).unwrap();
    ed.open_picture(&file, None).unwrap();
    // the @2x picture made into the @1x one
    ed.set_ops(vec![Op::Resize { w: 20, h: 10, mode: Resample::Smooth }]);
    let (img, dims) = compute(ed.source.as_ref().unwrap(), &ed.active_ops());
    assert_eq!(dims, vec![(20, 10)]);
    ed.got_result(0, Arc::new(img.clone()), dims, None);
    ed.gen = 0;
    ed.got_result(0, Arc::new(img), vec![(20, 10)], None);
    let saved = ed.save().unwrap();
    assert_eq!(saved, file);
    let back = edit::load_png(&file).unwrap();
    assert_eq!((back.w, back.h), (20, 10));
    // the first original is kept, and kept as it was after a second save
    let kept = d.join(".skin-studio-backup").join("hitcircle@2x.png");
    assert_eq!(edit::load_png(&kept).unwrap().w, 40);
    ed.save().unwrap();
    assert_eq!(edit::load_png(&kept).unwrap().w, 40, "the backup is not overwritten");
    // save as another name lists it
    ed.save_as(&d.join("hitcircle.png")).unwrap();
    assert!(ed.files.iter().any(|f| f.name == "hitcircle.png"));
    // an .osk of the folder has the pictures and not the backup
    let osk = d.join("out.osk");
    std::fs::write(d.join("skin.ini"), "[General]\nName: x\n").unwrap();
    let n = SkinEditor::pack_osk(ed.dir.as_deref().unwrap(), &osk).unwrap();
    assert!(n >= 3);
    let mut zip = zip::ZipArchive::new(std::fs::File::open(&osk).unwrap()).unwrap();
    let names: Vec<String> = (0..zip.len()).map(|i| zip.by_index(i).unwrap().name().to_string()).collect();
    assert!(names.contains(&"hitcircle.png".to_string()) && names.contains(&"skin.ini".to_string()), "{names:?}");
    assert!(!names.iter().any(|n| n.contains("backup")), "{names:?}");
    // and an .osk opens again as a skin
    let mut ed2 = SkinEditor::default();
    ed2.open_skin(&osk).unwrap();
    assert!(ed2.files.iter().any(|f| f.name == "hitcircle.png"));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn undo_and_redo_walk_the_edit_list() {
    let (tx, _rx) = std::sync::mpsc::channel();
    let mut ed = SkinEditor::default();
    ed.source = Some(Arc::new(Img::new(8, 8)));
    // three changes spaced out in time are three steps; changes that follow at once are one
    let blur = |s| Op::Blur { sigma: s };
    for (i, ops) in [vec![blur(1.0)], vec![blur(1.0), Op::Invert], vec![blur(1.0), Op::Invert, Op::Flip { horizontal: true }]].into_iter().enumerate() {
        let before = ed.steps.clone();
        ed.set_ops(ops);
        ed.push_undo(before, true);
        ed.last_edit = Some(std::time::Instant::now() - std::time::Duration::from_secs(2));
        assert_eq!(ed.undo.len(), i + 1);
    }
    ed.undo(&tx);
    assert_eq!(ed.steps.len(), 2);
    ed.undo(&tx);
    ed.undo(&tx);
    assert!(ed.steps.is_empty());
    ed.undo(&tx);
    assert!(ed.steps.is_empty() && ed.undo.is_empty(), "nothing left to undo");
    ed.redo(&tx);
    ed.redo(&tx);
    assert_eq!(ed.steps.len(), 2);
    // a new change drops what could have been redone
    let before = ed.steps.clone();
    ed.steps.push(Step::new(blur(2.0)));
    ed.last_edit = None;
    ed.push_undo(before, true);
    assert!(ed.redo.is_empty());
    // a slider dragged over a second is one step
    ed.last_edit = Some(std::time::Instant::now() - std::time::Duration::from_secs(2));
    let n = ed.undo.len();
    for s in 0..20 {
        let before = ed.steps.clone();
        ed.steps.last_mut().unwrap().op = blur(3.0 + s as f32 * 0.1);
        ed.push_undo(before, true);
    }
    assert_eq!(ed.undo.len(), n + 1, "{} steps", ed.undo.len() - n);
}

#[test]
fn a_thumbnail_fits_its_box_and_keeps_the_proportions() {
    let (size, rgba) = thumbnail(&picture(200, 100), 48);
    assert_eq!(size, [48, 24]);
    assert_eq!(rgba.len(), 48 * 24 * 4);
    let (small, _) = thumbnail(&picture(10, 20), 48);
    assert_eq!(small, [10, 20], "small pictures are not enlarged");
}

#[test]
fn thumbnails_of_an_older_list_are_thrown_away() {
    let ctx = egui::Context::default();
    let mut ed = SkinEditor::default();
    ed.thumb_gen = 3;
    ed.got_thumb(&ctx, 2, PathBuf::from("a.png"), (1, 1), [1, 1], vec![0, 0, 0, 255]);
    assert!(ed.thumbs.is_empty());
    ed.got_thumb(&ctx, 3, PathBuf::from("a.png"), (1, 1), [1, 1], vec![0, 0, 0, 255]);
    assert_eq!(ed.thumbs.len(), 1);
    ed.got_thumb(&ctx, 3, PathBuf::from("b.png"), (2, 2), [2, 2], vec![0; 3]);
    assert_eq!(ed.thumbs.len(), 1, "a broken one is ignored");
}

#[test]
fn the_worker_makes_only_the_newest_request_and_never_runs_twice() {
    let (tx, rx) = std::sync::mpsc::channel();
    let mut ed = SkinEditor::default();
    let big = Img::new(900, 900);
    ed.source = Some(Arc::new(big));
    // thirty requests in a row, as when a slider is dragged
    for i in 0..30 {
        ed.set_ops(vec![Op::Blur { sigma: 1.0 + i as f32 * 0.1 }, Op::deband(0.5, 0.0)]);
        ed.recompute(&tx);
    }
    let last = ed.gen;
    let mut got = vec![];
    let t = std::time::Instant::now();
    while t.elapsed().as_secs() < 20 {
        if let Ok(Msg::SkinResult(g, _, _, d)) = rx.recv_timeout(std::time::Duration::from_millis(200)) {
            got.push(g);
            assert_eq!(d.size, [900, 900]);
            if g == last {
                break;
            }
        }
    }
    assert_eq!(got.last(), Some(&last), "the newest request was made: {got:?}");
    assert!(got.len() <= 6, "only a few of the thirty were made: {got:?}");
    assert!(got.windows(2).all(|w| w[0] < w[1]));
}

#[test]
fn the_screen_picture_is_made_from_the_result_and_shrunk_when_huge() {
    let mut im = Img::new(3, 2);
    im.px[0] = [0.5, 0.25, 0.0, 0.5];
    let d = make_display(&im, edit::Output { dither: false });
    assert_eq!(d.size, [3, 2]);
    assert_eq!(&d.rgba[0..4], &[128, 64, 0, 128]);
    let huge = Img::new(5000, 100);
    let d = make_display(&huge, edit::Output::default());
    assert_eq!(d.size, [4096, 82]);
}

#[test]
fn a_result_from_an_older_list_of_edits_is_ignored() {
    let mut ed = SkinEditor::default();
    ed.gen = 5;
    ed.got_result(4, Arc::new(Img::new(3, 3)), vec![], None);
    assert!(ed.result.is_none());
    ed.got_result(5, Arc::new(Img::new(3, 3)), vec![(3, 3)], None);
    assert!(ed.result.is_some() && !ed.busy);
}

#[test]
fn the_editor_draws_empty_and_with_a_picture_at_any_size() {
    let ctx = egui::Context::default();
    let mut st = Studio::new(ctx.clone());
    for (w, h) in [(400.0, 300.0), (1280.0, 720.0), (2560.0, 1440.0)] {
        for show in [Show::After, Show::Before, Show::Split] {
            st.skin_ed.show = show;
            let mut raw = egui::RawInput::default();
            raw.screen_rect = Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(w, h)));
            let _ = ctx.run_ui(raw, |ui| st.with_editor(|ed, h| draw(ui, ed, h)));
        }
    }
    let d = tmp("draw");
    let file = d.join("a.png");
    edit::save_png(&file, &picture(64, 32)).unwrap();
    st.skin_ed.open_skin(&d).unwrap();
    st.skin_ed.open_picture(&file, None).unwrap();
    st.skin_ed.set_ops(vec![Op::Adjust { brightness: 0.1, contrast: 0.0, saturation: 0.0, hue: 0.0 }, Op::deband(0.5, 0.0), Op::Trim { threshold: 0.0, keep_center: true }, Op::Tint { rgb: [1.0, 0.0, 0.0], strength: 0.3 }, Op::Rotate { quarter_turns: 1 }, Op::Crop { x: 0, y: 0, w: 5, h: 5 }]);
    let (img, dims) = compute(st.skin_ed.source.as_ref().unwrap(), &st.skin_ed.active_ops());
    st.skin_ed.dims = dims;
    st.skin_ed.result = Some(Arc::new(img));
    for (w, h) in [(400.0, 300.0), (1280.0, 720.0), (2560.0, 1440.0)] {
        for show in [Show::After, Show::Before, Show::Split] {
            for bg in [Bg::Grey, Bg::Dark, Bg::Light, Bg::Check] {
                st.skin_ed.show = show;
                st.skin_ed.bg = bg;
                let mut raw = egui::RawInput::default();
                raw.screen_rect = Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(w, h)));
                let _ = ctx.run_ui(raw, |ui| st.with_editor(|ed, h| draw(ui, ed, h)));
            }
        }
    }
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_batch_fits_each_picture_brings_the_1x_along_and_can_be_undone() {
    let ctx = egui::Context::default();
    let mut st = Studio::new(ctx.clone());
    st.cfg.save_1x = true;
    let d = tmp("batch");
    let (hd, sd, other) = (d.join("hitcircle@2x.png"), d.join("hitcircle.png"), d.join("approachcircle.png"));
    edit::save_png(&hd, &picture(64, 64)).unwrap();
    edit::save_png(&sd, &picture(32, 32)).unwrap();
    edit::save_png(&other, &picture(40, 40)).unwrap();
    let bytes = |p: &Path| std::fs::read(p).unwrap();
    let (b_hd, b_sd, b_other) = (bytes(&hd), bytes(&sd), bytes(&other));
    st.skin_ed.open_skin(&d).unwrap();
    st.skin_ed.open_picture(&hd, None).unwrap();
    st.with_editor(|ed, h| run_batch(ed, h, vec![hd.clone(), sd.clone(), other.clone()], vec![Op::Blur { sigma: 2.0 }]));
    // (the thumbnails of the list come in too)
    let modified = loop {
        if let Msg::SkinReloadFiles { modified, .. } = st.rx.recv_timeout(std::time::Duration::from_secs(30)).unwrap() {
            break modified;
        }
    };
    st.skin_ed.after_disk_mutation(&modified, None, &st.tx.clone());
    // the 1x is the @2x of the batch made small, not the old 1x blurred
    let new_hd = edit::load_png(&hd).unwrap();
    let want_sd = edit::resize(&new_hd, 32, 32, Resample::Smooth);
    let got_sd = edit::load_png(&sd).unwrap();
    let far = |a: &Img, b: &Img| a.px.iter().zip(&b.px).map(|(p, q)| (p[0] - q[0]).abs().max((p[3] - q[3]).abs())).fold(0.0f32, f32::max) * 255.0;
    // (on average: the dither of each saved file moves single pixels by up to a level and a half)
    let mean = |a: &Img, b: &Img| a.px.iter().zip(&b.px).map(|(p, q)| (p[0] - q[0]).abs().max((p[3] - q[3]).abs())).sum::<f32>() * 255.0 / a.px.len() as f32;
    assert!(mean(&got_sd, &want_sd) <= 1.0, "{}", mean(&got_sd, &want_sd));
    // a 1x picture set up from an @2x gets half the blur
    let src = picture(40, 40);
    let got = edit::load_png(&other).unwrap();
    let (half, full) = (edit::apply(&src, &Op::Blur { sigma: 1.0 }), edit::apply(&src, &Op::Blur { sigma: 2.0 }));
    assert!(far(&got, &half) < far(&got, &full), "half {} full {}", far(&got, &half), far(&got, &full));
    // and it all goes back
    assert!(st.skin_ed.last_batch);
    st.with_editor(|ed, h| undo_batch(ed, h, &d));
    assert_eq!((bytes(&hd), bytes(&sd), bytes(&other)), (b_hd, b_sd, b_other));
    assert!(!st.skin_ed.last_batch && !d.join(".skin-studio-backup").join("last-batch").exists());
    let _ = std::fs::remove_dir_all(&d);
}
