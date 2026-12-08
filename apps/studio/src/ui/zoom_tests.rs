use super::*;

fn studio_with_frames() -> Studio {
    let mut st = Studio::new(egui::Context::default());
    let img = engine::img::Img::new(100, 50);
    st.frames = vec![Some(img); 257];
    st.fps = 240.0;
    st
}

#[test]
fn the_preview_starts_at_real_size_and_steps_only_as_far_as_it_can_grow() {
    let ctx = egui::Context::default();
    let mut st = studio_with_frames();
    st.anim.limit = (500.0, 340.0);
    assert_eq!(st.anim.zoom, 1.0);
    let (k, fit) = card_scale(&st);
    assert_eq!(k, 1.0, "real size by default");
    assert!(fit >= 3.0);
    // ten presses on + change nothing beyond the largest size; one press on - goes down one step, not ten
    for _ in 0..10 {
        let (k, fit) = card_scale(&st);
        st.anim.zoom = next_anim_zoom(k, true, fit);
    }
    let (k, fit) = card_scale(&st);
    assert_eq!(k, fit);
    let one_down = next_anim_zoom(k, false, fit);
    st.anim.zoom = one_down;
    assert_eq!(card_scale(&st).0, one_down);
    // the picture is as big as the zoom says: 100 px wide at real size
    st.anim.zoom = 1.0;
    let size = anim_card_size(&ctx, &st);
    assert!(size.x >= card_min_width(&st) && size.x < 300.0, "{size:?}");
}

#[test]
fn the_smallest_card_has_room_for_all_its_controls() {
    let st = studio_with_frames();
    // play button, 12 + "238/257 · 240 fps" + the speed button: the counter must end before the speed button starts
    let need = 12.0 + 38.0 + 12.0 + 19.0 * 6.9 + 10.0 + 52.0 + 12.0;
    assert!(card_min_width(&st) >= need - 0.5, "{} < {need}", card_min_width(&st));
}
