//! The dock and the editor's layout: the header, the time field, the list of properties and the strip of keys.
use super::*;

/// The dock itself; `root` is the window's top-level `Ui`. Call it between the transport bar and the central panel.
pub fn dock(root: &mut Ui, st: &mut Studio) {
    let window_h = root.ctx().content_rect().height();
    // a window too short for the editor shows the folded bar whatever was chosen
    let too_short = window_h < 560.0;
    // opening and folding slide the dock's top edge between the folded bar and the full height
    let secs = if crate::theme::reduce_motion() { 0.0 } else { 0.25 };
    let t = root.ctx().animate_bool_with_time_and_easing(egui::Id::NULL.with("motion-dock-open"), st.motion.open && !too_short, secs, egui::emath::easing::cubic_out);
    if t <= 0.0 {
        egui::Panel::bottom("motion_dock_folded").exact_size(40.0).frame(egui::Frame::new().fill(BACKGROUND5).inner_margin(egui::Margin::ZERO)).show(root, |ui| {
            let full = ui.max_rect();
            ui.painter().line_segment([full.left_top(), full.right_top()], Stroke::new(1.0, Color32::from_white_alpha(14)));
            let after = title_and_help(ui, st, full);
            fold_hint(ui, full, after);
            if fold_button(ui, Rect::from_center_size(Pos2::new(full.right() - 28.0, full.center().y), Vec2::new(34.0, 28.0)), false, 0.0) && !too_short {
                st.motion.open = true;
                st.cfg.dock_open = true;
            }
        });
        return;
    }
    // the dock is as tall as `height` says; its top edge is a handle that changes it (and the choice is remembered)
    let max_h = (window_h - 240.0).max(300.0);
    let height = st.motion.height.clamp(300.0, max_h);
    egui::Panel::bottom("motion_dock")
        .resizable(false)
        .exact_size(40.0 + (height - 40.0) * t)
        .frame(egui::Frame::new().fill(BACKGROUND5).inner_margin(egui::Margin::ZERO))
        .show(root, |ui| {
            // laid out at the full height while it slides, with what is below the edge cut off
            let shown = ui.max_rect();
            let full = Rect::from_min_size(shown.min, Vec2::new(shown.width(), height));
            let ui = &mut ui.new_child(egui::UiBuilder::new().max_rect(full));
            ui.set_clip_rect(shown.intersect(ui.clip_rect()));
            ui.painter().line_segment([full.left_top(), full.right_top()], Stroke::new(1.0, Color32::from_white_alpha(14)));
            let handle = Rect::from_min_size(full.left_top(), Vec2::new(full.width(), 7.0));
            let hresp = ui.interact(handle, ui.scope_id().with("motion-handle"), Sense::drag()).on_hover_cursor(egui::CursorIcon::ResizeVertical);
            if hresp.dragged() {
                st.motion.height = (height - hresp.drag_delta().y).clamp(300.0, max_h);
            }
            if hresp.drag_stopped() {
                st.cfg.dock_height = st.motion.height;
            }
            // nothing is drawn until the pointer is on the edge: then a thin line eases in to show that it can be dragged
            let hh = crate::theme::ease(ui, hresp.id.with("h"), hresp.hovered() || hresp.dragged());
            if hh > 0.01 {
                ui.painter().line_segment([full.left_top() + Vec2::new(0.0, 1.0), full.right_top() + Vec2::new(0.0, 1.0)], Stroke::new(2.0, Color32::from_rgba_unmultiplied(0x8c, 0x66, 0xff, (hh * 200.0) as u8)));
            }
            ui.data_mut(|d| d.insert_temp(egui::Id::NULL.with(REVEAL), t));
            editor(ui, st, full);
        });
}

/// How far the dock is open (0 folded, 1 open), for the header to bring its tools in and out with it.
const REVEAL: &str = "motion-dock-reveal";

/// The line the folded bar shows after the title.
fn fold_hint(ui: &Ui, bar: Rect, after: f32) {
    let sub_font = font(12.5);
    let sub_w = (bar.right() - 56.0 - after).max(0.0);
    if sub_w > 40.0 {
        let sub = crate::theme::fit_text(ui.painter(), "open it to fine-tune the animation with keyframes and curves", &sub_font, sub_w);
        ui.painter().text(Pos2::new(after, bar.center().y), Align2::LEFT_CENTER, sub, sub_font, LIGHT3);
    }
}

/// The arrow that folds the dock away (pointing down) or brings it back (pointing up); `reveal` turns it over between the two.
fn fold_button(ui: &mut Ui, r: Rect, open: bool, reveal: f32) -> bool {
    let resp = ui.interact(r, ui.scope_id().with(("mfold", open)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(if open { "Fold the motion editor away" } else { "Open the motion editor" });
    let h = crate::theme::ease(ui, resp.id.with("h"), resp.hovered());
    if h > 0.01 {
        ui.painter().rect_filled(r, CornerRadius::same(5), Color32::from_rgba_unmultiplied(DARK2.r(), DARK2.g(), DARK2.b(), (h * 255.0) as u8));
    }
    let (c, d) = (r.center(), reveal * 2.0 - 1.0);
    ui.painter().add(Shape::line(vec![c + Vec2::new(-6.0, -3.0 * d), c + Vec2::new(0.0, 3.0 * d), c + Vec2::new(6.0, -3.0 * d)], Stroke::new(2.2, crate::theme::lerp_c(LIGHT1, CONTENT1, h))));
    resp.clicked()
}

pub(super) fn editor(ui: &mut Ui, st: &mut Studio, full: Rect) {
    let parsed = &st.settings;
    let parsed_now = parsed.clone();
    let total = parsed.design_length().max(1.0);
    let n = st.frames.len();

    // ---- the animation preview lives in the dock, on the right (drawn first: it moves the playhead)
    let ctx_e = ui.ctx().clone();
    let mut right = full.right();
    // the graph keeps at least 300 points next to the property list; the preview gets the rest, up to 45% of the dock
    let spare = full.width() - 214.0 - 300.0 - 24.0;
    st.anim.limit = (spare.min(full.width() * 0.45), full.height() - 41.0 - 12.0);
    if n > 0 && spare >= crate::ui::card_min_width(st) {
        let size = crate::ui::anim_card_size(&ctx_e, st);
        // under the header bar, which runs the whole width of the dock
        let origin = Pos2::new(full.right() - size.x - 8.0, full.top() + 41.0 + 6.0);
        // a column of the dock, not a card: its own shade and a divider, flush with the dock's edges
        let col = Rect::from_min_max(Pos2::new(origin.x - 8.0, full.top() + 41.0), full.max);
        ui.painter().rect_filled(col, CornerRadius::ZERO, BACKGROUND6);
        ui.painter().line_segment([col.left_top(), col.left_bottom()], Stroke::new(1.0, Color32::from_white_alpha(10)));
        crate::ui::anim_card(&ctx_e, ui, st, origin);
        right = col.left();
        crate::tour::anchor(ui.ctx(), "m-card", col);
    }
    let head_tau = playhead(st);
    if let Some(t) = head_tau {
        st.motion.last_tau = t;
    }
    let tau_now = st.motion.last_tau;

    // ---- layout
    // the header bar runs the whole width of the dock, over the preview too (the preview is under it, on the right)
    let head = Rect::from_min_size(full.min + Vec2::new(0.0, 1.0), Vec2::new(full.width(), 40.0));
    ui.painter().line_segment([Pos2::new(full.left(), head.bottom()), Pos2::new(full.right(), head.bottom())], Stroke::new(1.0, Color32::from_white_alpha(10)));
    let list = Rect::from_min_max(Pos2::new(full.left(), head.bottom()), Pos2::new(full.left() + 214.0, full.bottom()));
    let main = Rect::from_min_max(Pos2::new(list.right(), head.bottom()), Pos2::new(right, full.bottom()));
    let ruler = Rect::from_min_size(main.min + Vec2::new(0.0, 0.0), Vec2::new(main.width(), 24.0));
    let strip = Rect::from_min_size(Pos2::new(main.left() + 8.0, main.bottom() - 42.0), Vec2::new(main.width() - 16.0, 36.0));
    let plot = Rect::from_min_max(Pos2::new(main.left() + 52.0, ruler.bottom() + 6.0), Pos2::new(main.right() - 18.0, strip.top() - 6.0));
    let p = ui.painter().clone();
    p.rect_filled(list, CornerRadius::ZERO, BACKGROUND6);
    p.line_segment([list.right_top(), list.right_bottom()], Stroke::new(1.0, Color32::from_white_alpha(10)));
    for (name, r) in [("m-head", head), ("m-lanes", list), ("m-plot", Rect::from_min_max(main.min, Pos2::new(main.right(), strip.top() - 2.0))), ("m-strip", strip)] {
        crate::tour::anchor(ui.ctx(), name, r);
    }

    if main.width() < 320.0 || full.height() < 220.0 {
        header(ui, st, head, total, (0.0, total));
        p.text(main.center(), Align2::CENTER_CENTER, "Make the window larger to edit the motion", font(14.0), LIGHT3);
        return;
    }

    // ---- time axis (zoomed and panned)
    let (t0, t1) = st.motion.view.unwrap_or((0.0, total));
    let (t0, t1) = if t1 - t0 < 5.0 { (t0, t0 + 5.0) } else { (t0, t1) };
    let to_x = |t: f32| plot.left() + (t - t0) / (t1 - t0) * plot.width();
    let from_x = |x: f32| t0 + (x - plot.left()) / plot.width() * (t1 - t0);
    let step_t = nice_step(70.0 / plot.width().max(1.0) * (t1 - t0));
    // the grid keys and the playhead snap to: the chosen resolution, or (snapping off) none at all
    let snap_step = st.motion.snap_ms;
    let nudge_step = if snap_step > 0.0 { snap_step } else { nice_step(10.0 / plot.width() * (t1 - t0)).max(1.0) };

    header(ui, st, head, total, (t0, t1));

    // ---- keyboard (only when the dock has the focus or the pointer is over it, and no text box is being typed in)
    let pointer = ui.input(|i| i.pointer.hover_pos());
    let over = pointer.is_some_and(|q| full.contains(q));
    let plot_id = ui.scope_id().with("motion-plot");
    let focused = ui.ctx().memory(|m| m.has_focus(plot_id));
    let typing = ui.ctx().memory(|m| m.focused().is_some()) && !focused;
    if (over || focused) && !typing {
        keyboard(ui, st, total, nudge_step);
    }

    // ---- the property list
    property_list(ui, st, list, tau_now);

    // ---- ruler
    let rresp = ui.interact(ruler, ui.scope_id().with("motion-ruler"), Sense::click_and_drag());
    p.rect_filled(ruler, CornerRadius::ZERO, BACKGROUND6);
    let mut tick = (t0 / step_t).ceil() * step_t;
    let mut guard = 0;
    while tick <= t1 && guard < 400 {
        guard += 1;
        let x = to_x(tick);
        p.line_segment([Pos2::new(x, ruler.bottom() - 7.0), Pos2::new(x, ruler.bottom())], Stroke::new(1.0, Color32::from_white_alpha(40)));
        let label = format!("{} ms", nice(tick));
        let w = p.layout_no_wrap(label.clone(), font(11.0), LIGHT3).size().x;
        if x + 4.0 + w <= ruler.right() - 2.0 {
            p.text(Pos2::new(x + 4.0, ruler.center().y - 1.0), Align2::LEFT_CENTER, label, font(11.0), LIGHT3);
        }
        tick += step_t;
    }
    if rresp.dragged() || rresp.clicked() {
        if let Some(m) = rresp.interact_pointer_pos() {
            if st.motion.scrub_resume.is_none() {
                st.motion.scrub_resume = Some(st.anim.playing);
            }
            st.anim.playing = false;
            let t = snapped(st, from_x(m.x)).clamp(0.0, total);
            seek_tau(st, t);
            st.motion.pinned = Some((st.anim.pos, t));
        }
    }
    if !rresp.dragged() && !rresp.is_pointer_button_down_on() {
        if let Some(was) = st.motion.scrub_resume.take() {
            st.anim.playing = was;
        }
    }

    // ---- the plot area and its input
    let bg = ui.interact(plot.expand2(Vec2::new(10.0, 4.0)), plot_id, Sense::click_and_drag());
    p.rect_filled(plot, CornerRadius::same(4), BACKGROUND6);
    zoom_and_pan(ui, st, &bg, plot, (t0, t1), total);

    // vertical grid
    let mut tick = (t0 / step_t).ceil() * step_t;
    let mut guard = 0;
    while tick <= t1 && guard < 400 {
        guard += 1;
        let x = to_x(tick);
        p.line_segment([Pos2::new(x, plot.top()), Pos2::new(x, plot.bottom())], Stroke::new(1.0, Color32::from_white_alpha(if (tick / step_t).round() as i64 % 5 == 0 { 14 } else { 7 })));
        tick += step_t;
    }
    // the part of the motion the animation never shows (the window shift moves what the frames cover): dimmed
    {
        let s_ = parsed_now.clone();
        let count = if st.frames.is_empty() { ((s_.lead + s_.real_length() + s_.tail) * s_.fps / 1000.0) as usize + 2 } else { st.frames.len() };
        let shown: Vec<f32> = (0..count).filter_map(|i| engine::gen::frame_tau(&s_, i)).collect();
        if let (Some(lo), Some(hi)) = (shown.iter().cloned().reduce(f32::min), shown.iter().cloned().reduce(f32::max)) {
            let dim = Color32::from_white_alpha(9);
            let clip = p.with_clip_rect(plot);
            if lo > 0.5 {
                let r = Rect::from_min_max(Pos2::new(to_x(0.0), plot.top()), Pos2::new(to_x(lo), plot.bottom()));
                clip.rect_filled(r, CornerRadius::ZERO, dim);
            }
            if hi < total - 0.5 {
                let r = Rect::from_min_max(Pos2::new(to_x(hi), plot.top()), Pos2::new(to_x(total), plot.bottom()));
                clip.rect_filled(r, CornerRadius::ZERO, dim);
                if r.width() > 190.0 {
                    clip.text(Pos2::new(r.center().x, plot.bottom() - 10.0), Align2::CENTER_CENTER, format!("not shown: the animation ends at {} ms", nice(hi.round())), font(11.5), LIGHT3);
                } else if r.width() > 60.0 {
                    clip.text(Pos2::new(r.center().x, plot.bottom() - 10.0), Align2::CENTER_CENTER, "not shown", font(11.5), LIGHT3);
                }
            }
        }
    }
    // the ends of the animation
    for t in [0.0, total] {
        if t >= t0 && t <= t1 {
            let x = to_x(t);
            p.line_segment([Pos2::new(x, plot.top()), Pos2::new(x, plot.bottom())], Stroke::new(1.5, Color32::from_white_alpha(38)));
        }
    }

    let mut ctx = Ctx { st, plot, total, t0, t1, snap_step };
    if ctx.st.motion.curves {
        curves(ui, &mut ctx, &bg, tau_now);
    } else {
        dope(ui, &mut ctx, &bg, tau_now);
    }

    // where a click on the ruler would put the playhead (snapped), with its time
    if let Some(m) = pointer.filter(|q| ruler.contains(*q) && !rresp.dragged()) {
        let t = snapped(ctx.st, from_x(m.x)).clamp(0.0, total);
        let x = to_x(t);
        p.line_segment([Pos2::new(x, ruler.top() + 12.0), Pos2::new(x, ruler.bottom())], Stroke::new(1.0, Color32::from_white_alpha(60)));
        stamp(&p, ruler, x, &format!("{} ms", nice(t)), Color32::from_white_alpha(120), BACKGROUND5);
    }
    key_strip(ui, ctx.st, strip);

    // the playhead, over everything, with its time on the ruler
    if let Some(t) = head_tau.filter(|t| *t >= t0 && *t <= t1) {
        let x = to_x(t);
        let pink = Color32::from_rgb(0xff, 0x66, 0x9d);
        p.line_segment([Pos2::new(x, ruler.top()), Pos2::new(x, plot.bottom())], Stroke::new(1.5, pink));
        stamp(&p, ruler, x, &format!("{} ms", nice(t.round())), Color32::WHITE, pink);
    }
}

/// A small timestamp tag hanging from the top of the ruler at `x`.
fn stamp(p: &egui::Painter, ruler: Rect, x: f32, text: &str, fg: Color32, bg: Color32) {
    let g = p.layout_no_wrap(text.to_string(), FontId::new(11.5, crate::theme::semibold()), fg);
    let size = g.size() + Vec2::new(12.0, 4.0);
    let mut r = Rect::from_min_size(Pos2::new(x - size.x * 0.5, ruler.top() + 1.0), size);
    if r.left() < ruler.left() + 2.0 {
        r = r.translate(Vec2::new(ruler.left() + 2.0 - r.left(), 0.0));
    }
    if r.right() > ruler.right() - 2.0 {
        r = r.translate(Vec2::new(ruler.right() - 2.0 - r.right(), 0.0));
    }
    p.rect_filled(r, CornerRadius::same(4), bg);
    p.galley(r.min + Vec2::new(6.0, 2.0), g, fg);
}

/// Under the graph: time, value and easing of the selected key to type or pick, a delete button, and the tools for the property.
fn key_strip(ui: &mut Ui, st: &mut Studio, strip: Rect) {
    let p = ui.painter().clone();
    p.rect_filled(strip, CornerRadius::same(8), BACKGROUND6);
    let prop = st.motion.prop.min(LANES.len() - 1);
    // the key being edited: the last one clicked, in the property being shown
    let target = st.motion.sel.iter().rev().find(|s| s.0 == prop).copied().or_else(|| st.motion.sel.last().copied());
    let mut x = strip.left() + 12.0;
    let cy = strip.center().y;
    match target {
        Some((tp, ti)) if read(&st.settings, LANES[tp].0).get(ti).is_some() => {
            let pid = LANES[tp].0;
            let k = read(&st.settings, pid)[ti].clone();
            // the room left of the tools: the strip is as wide as the curves, which the animation card can narrow, so the parts shrink in turn
            // (full labels, then short ones, then no title) and never run into the tools on the right
            let avail = strip.width() - 12.0 - 100.0 - if tp == COLOR_LANE { 32.0 } else { 0.0 };
            // five fits, from everything to the least that works: full labels / short labels / no title / the easing as a picture only /
            // and Delete only in the Tools menu
            let tier = if avail >= 650.0 { 0 } else if avail >= 460.0 { 1 } else if avail >= 368.0 { 2 } else if avail >= 308.0 { 3 } else { 4 };
            let full = tier == 0;
            let title = tier <= 1;
            if title {
                p.text(Pos2::new(x, cy), Align2::LEFT_CENTER, format!("{} · key {}", LANES[tp].1.split(' ').next().unwrap_or(""), ti + 1), FontId::new(12.5, crate::theme::semibold()), PROP_COLORS[tp]);
                x += if full { 120.0 } else { 92.0 };
            }
            let cur = [k.t.map(|t| nice(t as f32)).unwrap_or_else(|| "end".to_string()), value_text(pid, k.v)];
            let is_colour = tp == COLOR_LANE;
            let labels = if full { [("Time (ms)", 64.0f32, 66.0f32), (if is_colour { "Color" } else { "Value" }, 44.0, if is_colour { 84.0 } else { 76.0 })] } else { [("Time", 34.0, 56.0), (if is_colour { "Hex" } else { "Value" }, 38.0, if is_colour { 72.0 } else { 60.0 })] };
            let gap = if full { 14.0 } else { 8.0 };
            for (f, (label, lw, w)) in labels.into_iter().enumerate() {
                p.text(Pos2::new(x, cy), Align2::LEFT_CENTER, label, font(12.0), LIGHT3);
                x += lw;
                let key = format!("mkey:{tp}:{ti}:{f}");
                if is_colour && f == 1 {
                    // the colour, to pick from a palette; the field after it takes the hex code
                    let rgb = unpack_rgb(k.v);
                    if let Some(c) = crate::ui::swatch_picker(ui, &format!("mstrip{ti}"), Rect::from_min_size(Pos2::new(x, cy - 11.0), Vec2::new(26.0, 22.0)), rgb) {
                        st.motion.remember_coalesced(&st.settings);
                        edit_lane_key(&mut st.settings, pid, ti, 1, &hex_of(c));
                        st.bufs.insert(key.clone(), hex_of(c));
                        st.edited();
                    }
                    x += 32.0;
                }
                let buf = st.bufs.entry(key.clone()).or_insert_with(|| cur[f].clone());
                let field = Rect::from_min_size(Pos2::new(x, cy - 12.0), Vec2::new(w, 24.0));
                p.rect_filled(field, CornerRadius::same(5), CONTROL);
                let resp = crate::theme::put_free(ui, field.shrink2(Vec2::new(6.0, 2.0)), egui::TextEdit::singleline(buf).id(ui.scope_id().with(("mkeyedit", tp, ti, f))).frame(egui::Frame::NONE).desired_width(w - 12.0).font(font(14.0)).text_color(CONTENT1).margin(egui::Margin::ZERO));
                let text = buf.clone();
                if f == 0 {
                    // Time: commit on Enter or blur (not Escape) so typing multi-digit numbers never puts keys out of order mid-edit.
                    let esc = ui.input(|i| i.key_pressed(Key::Escape));
                    let enter = resp.has_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                    if esc && resp.lost_focus() {
                        st.bufs.insert(key, cur[0].clone());
                    } else if (enter || resp.lost_focus()) && text != cur[0] {
                        let trimmed = text.trim();
                        let parsed = if trimmed.eq_ignore_ascii_case("end") {
                            Some(None)
                        } else {
                            trimmed.parse::<f64>().ok().filter(|v| v.is_finite()).map(|v| Some(v.max(0.0)))
                        };
                        if let Some(new_t) = parsed {
                            let mut keys2 = read(&st.settings, pid);
                            if ti < keys2.len() && keys2[ti].t != new_t {
                                st.motion.remember(&st.settings);
                                keys2[ti].t = new_t;
                                let edited = keys2[ti].clone();
                                sort(&mut keys2);
                                let new_idx = keys2.iter().position(|k| *k == edited).unwrap_or(ti.min(keys2.len().saturating_sub(1)));
                                write(&mut st.settings, pid, &keys2);
                                st.motion.sel = vec![(tp, new_idx)];
                                commit(st);
                            } else {
                                st.bufs.insert(key, cur[0].clone());
                            }
                        } else {
                            st.bufs.insert(key, cur[0].clone());
                        }
                    } else if !resp.has_focus() && text != cur[0] {
                        st.bufs.insert(key, cur[0].clone());
                    }
                } else if resp.changed() {
                    st.motion.remember_coalesced(&st.settings);
                    edit_lane_key(&mut st.settings, pid, ti, f as i32, &text);
                    st.edited();
                } else if !resp.has_focus() && text != cur[f] {
                    st.bufs.insert(key, cur[f].clone());
                }
                x += w + gap;
            }
            // the easing of the step from this key
            if full {
                p.text(Pos2::new(x, cy), Align2::LEFT_CENTER, "Easing", font(12.0), LIGHT3);
                x += 46.0;
            }
            let ew = if full { 132.0 } else if tier <= 2 { 100.0 } else { 44.0 };
            // (nothing is drawn that would reach the tools: when even the smallest layout is too wide, the easing and Delete are left out)
            let room_end = strip.right() - 100.0;
            let er = Rect::from_min_size(Pos2::new(x, cy - 13.0), Vec2::new(ew, 26.0));
            if er.right() <= room_end {
            let eresp = ui.interact(er, ui.scope_id().with("mstrip-ease"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("The easing of the step from this key to the next");
            let eh = crate::theme::ease(ui, eresp.id.with("h"), eresp.hovered());
            p.rect_filled(er, CornerRadius::same(5), crate::theme::lerp_c(CONTROL, DARK3, eh));
            ease_thumb(&p, Rect::from_min_size(er.min + Vec2::new(8.0, 6.0), Vec2::new(22.0, 14.0)), &k.e, CONTENT1);
            if tier <= 2 {
                // (the name is cut to what is left of the box after the picture)
                let ename = crate::theme::fit_text(&p, &k.e, &font(13.0), ew - 44.0);
                p.text(er.left_center() + Vec2::new(38.0, 0.0), Align2::LEFT_CENTER, ename, font(13.0), CONTENT1);
            }
            let cur_e = k.e.clone();
            let mut picked = None;
            egui::Popup::menu(&eresp).gap(4.0).show(|ui| {
                picked = ease_picker(ui, &cur_e);
            });
            if let Some(e) = picked {
                st.motion.remember(&st.settings);
                edit_lane_key(&mut st.settings, pid, ti, 2, &e);
                commit(st);
            }
            }
            x += ew + if full { 12.0 } else { 8.0 };
            if tier <= 3 && x + 56.0 <= room_end {
                let dr = Rect::from_min_size(Pos2::new(x, cy - 13.0), Vec2::new(if full { 60.0 } else { 56.0 }, 26.0));
                if crate::theme::pill(ui, dr, "Delete", "Delete", false, true, "Remove the selected keys (Delete)") {
                    delete_selected(st);
                }
            }
        }
        _ => {
            let hint = crate::theme::fit_text(&p, "Select a key to type its time and value or to change its easing", &font(13.0), (strip.right() - 100.0 - x).max(20.0));
            p.text(Pos2::new(x, cy), Align2::LEFT_CENTER, hint, font(13.0), LIGHT3);
        }
    }
    // the tools of the property, on the right
    let tr = Rect::from_min_size(Pos2::new(strip.right() - 90.0, cy - 13.0), Vec2::new(80.0, 26.0));
    let tresp = ui.interact(tr, ui.scope_id().with("mpill-Tools"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Reverse, flip, smooth or reset the active lane");
    {
        let th = crate::theme::ease(ui, tresp.id.with("h"), tresp.hovered());
        p.rect_filled(tr, CornerRadius::same(5), crate::theme::lerp_c(BACKGROUND6, DARK3, th));
        let fg = crate::theme::lerp_c(LIGHT1, CONTENT1, th);
        p.text(Pos2::new(tr.center().x - 6.0, tr.center().y), Align2::CENTER_CENTER, "Tools", FontId::new(13.5, crate::theme::semibold()), fg);
        let c = Pos2::new(tr.right() - 13.0, tr.center().y + 0.5);
        p.add(Shape::line(vec![c + Vec2::new(-4.0, -2.0), c + Vec2::new(0.0, 2.0), c + Vec2::new(4.0, -2.0)], Stroke::new(1.8, fg)));
    }
    let lane_name = LANES[st.motion.prop].1;
    let is_colour_lane = st.motion.prop == COLOR_LANE;
    let has_shift = st.settings.shift.abs() >= 0.5;
    let has_sel = !st.motion.sel.is_empty();
    egui::Popup::menu(&tresp).gap(4.0).show(|ui| {
        ui.set_min_width(220.0);
        let items: [(String, u8, bool); 7] = [
            (format!("Reverse {lane_name} in time"), 0, true),
            (format!("Flip {lane_name} values"), 1, !is_colour_lane),
            (format!("Smooth every {lane_name} step"), 2, true),
            (format!("Linearize every {lane_name} step"), 3, true),
            (format!("Reset {lane_name} to a plain line"), 4, true),
            ("Make the time shift the base".into(), 5, has_shift),
            ("Delete the selected keys".into(), 6, has_sel),
        ];
        for (name, id, enabled) in items {
            let (r, mut resp) = ui.allocate_exact_size(Vec2::new(ui.available_width().max(210.0), 30.0), Sense::click());
            if enabled {
                resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
            }
            if resp.hovered() && enabled {
                ui.painter().rect_filled(r, CornerRadius::same(4), DARK3);
            }
            ui.painter().text(r.left_center() + Vec2::new(10.0, 0.0), Align2::LEFT_CENTER, &name, font(14.0), if enabled { CONTENT1 } else { LIGHT3 });
            if resp.clicked() && enabled {
                match id {
                    0 => reverse(st),
                    1 => flip(st),
                    2 => ease_all(st, "smoother"),
                    3 => ease_all(st, "linear"),
                    5 => {
                        bake_shift(st);
                    }
                    6 => delete_selected(st),
                    _ => reset(st),
                }
                ui.close();
            }
        }
    });
}

/// The space between the title, its "?" and what comes after them: a little more than between the buttons, so the three read as
/// one evenly spaced row.
const TITLE_GAP: f32 = 10.0;

/// "Motion" and its tour button at the left of `bar`; returns where the next thing may start.
fn title_and_help(ui: &mut Ui, st: &mut Studio, bar: Rect) -> f32 {
    let font = FontId::new(17.0, crate::theme::bold());
    let w = ui.painter().layout_no_wrap("Motion".into(), font.clone(), CONTENT1).size().x;
    ui.painter().text(Pos2::new(bar.left() + 16.0, bar.center().y), Align2::LEFT_CENTER, "Motion", font, CONTENT1);
    let help = Rect::from_min_size(Pos2::new(bar.left() + 16.0 + w + TITLE_GAP, bar.center().y - 10.0), Vec2::splat(20.0));
    crate::tour::help_button(ui, help, st, crate::tour::Which::Motion, "How the Motion editor works (a short tour)");
    help.right() + TITLE_GAP
}

fn header(ui: &mut Ui, st: &mut Studio, head: Rect, total: f32, view: (f32, f32)) {
    let after = title_and_help(ui, st, head);
    // while the dock opens, the folded bar's line fades out and the tools come in one after another from the left (and go from the
    // right first when it folds)
    let reveal = ui.data(|d| d.get_temp::<f32>(egui::Id::NULL.with(REVEAL))).unwrap_or(1.0);
    let base = ui.opacity();
    let bring = |ui: &mut Ui, k: f32| {
        let a = ((reveal - 0.3 - 0.05 * k) / 0.3).clamp(0.0, 1.0);
        ui.set_opacity(base * a);
        Vec2::new((a - 1.0) * 12.0, 0.0)
    };
    if reveal < 0.3 {
        ui.set_opacity(base * (1.0 - reveal / 0.3));
        fold_hint(ui, head, after);
    }
    ui.set_opacity(base);

    // on the right: the fold arrow, and the current time (type a number to move the playhead there)
    if fold_button(ui, Rect::from_center_size(Pos2::new(head.right() - 24.0, head.center().y), Vec2::new(34.0, 28.0)), true, reveal) {
        st.motion.open = false;
        st.cfg.dock_open = false;
    }
    let time_w = 132.0;
    let time_left = head.right() - 48.0 - time_w;
    let dx = bring(ui, 8.0);
    time_field(ui, st, Rect::from_min_size(Pos2::new(time_left, head.top() + 6.0), Vec2::new(time_w, 28.0)).translate(dx), total);

    // the buttons, left to right: those that fit, and the rest in a "..." menu at the end (so that nothing is lost when the window is narrow)
    let mut x = after;
    let limit = time_left - 8.0;
    // (label, width, how long it stays out of the menu: the larger, the sooner it goes into it)
    let snap_label = if st.motion.snap_ms > 0.0 { format!("Snap: {} ms", nice(st.motion.snap_ms)) } else { "Snap: off".to_string() };
    let buttons: [(&str, f32, u8); 7] = [("Curves", 72.0, 0), ("Keyframes", 90.0, 0), (snap_label.as_str(), 116.0, 2), ("+ Key", 66.0, 1), ("Fit", 44.0, 1), ("Undo", 56.0, 3), ("Redo", 56.0, 3)];
    let more_w = 44.0;
    let mut shown = [true; 7];
    let need = |shown: &[bool; 7]| buttons.iter().zip(shown).filter(|(_, s)| **s).map(|(b, _)| b.1 + 6.0).sum::<f32>() + if shown.iter().any(|s| !*s) { more_w + 6.0 } else { 0.0 } + 8.0;
    while x + need(&shown) > limit {
        let Some(k) = (0..7).filter(|k| shown[*k] && buttons[*k].2 > 0).max_by_key(|k| buttons[*k].2) else { break };
        shown[k] = false;
    }
    // Curves and Keyframes are one switch: the two sit in one dark track, and only the view that is on is filled
    let dx = bring(ui, 0.0);
    ui.painter().rect_filled(Rect::from_min_size(Pos2::new(x - 3.0, head.top() + 3.0), Vec2::new(buttons[0].1 + 6.0 + buttons[1].1 + 6.0, 34.0)).translate(dx), CornerRadius::same(8), BACKGROUND6);
    let mut action: Option<usize> = None;
    let mut nth = 0.0;
    for (k, (label, w, _)) in buttons.iter().enumerate() {
        if k == 2 {
            x += 8.0;
        }
        if !shown[k] {
            continue;
        }
        // the switch comes in as one piece
        let dx = bring(ui, if k < 2 { 0.0 } else { nth });
        nth += 1.0;
        let r = Rect::from_min_size(Pos2::new(x, head.top() + 6.0), Vec2::new(*w, 28.0)).translate(dx);
        x += w + 6.0;
        match k {
            0 => {
                if crate::theme::pill(ui, r, label, label, st.motion.curves, true, "Edit one property as a curve") {
                    action = Some(0);
                }
            }
            1 => {
                if crate::theme::pill(ui, r, label, label, !st.motion.curves, true, "Every property's keyframes as bars on one time axis") {
                    action = Some(1);
                }
            }
            2 => {
                let sresp = crate::theme::menu_chip(ui, r, "snap", label, "Snap resolution for keys and the playhead (hold Alt while dragging to skip it)");
                egui::Popup::menu(&sresp).gap(4.0).show(|ui| {
                    ui.set_min_width(120.0);
                    for (v, name) in [(0.0, "Off"), (5.0, "5 ms"), (10.0, "10 ms"), (25.0, "25 ms"), (50.0, "50 ms"), (100.0, "100 ms")] {
                        let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width().max(110.0), 30.0), Sense::click());
                        if resp.hovered() {
                            ui.painter().rect_filled(r, CornerRadius::same(4), DARK3);
                        }
                        let on = (st.motion.snap_ms - v).abs() < 1e-3;
                        ui.painter().text(r.left_center() + Vec2::new(10.0, 0.0), Align2::LEFT_CENTER, name, font(14.5), if on { HIGHLIGHT1 } else { CONTENT1 });
                        if resp.clicked() {
                            st.motion.snap_ms = v;
                            ui.close();
                        }
                    }
                });
            }
            3 => {
                if crate::theme::pill(ui, r, label, label, false, true, "Add a key to the selected property at the playhead (K)") {
                    action = Some(3);
                }
            }
            4 => {
                if crate::theme::pill(ui, r, label, label, false, true, "Show the whole animation (F)") {
                    action = Some(4);
                }
            }
            5 => {
                if crate::theme::pill(ui, r, label, label, false, !st.motion.undo.is_empty(), "Undo (Ctrl+Z)") {
                    action = Some(5);
                }
            }
            _ => {
                if crate::theme::pill(ui, r, label, label, false, !st.motion.redo.is_empty(), "Redo (Ctrl+Y)") {
                    action = Some(6);
                }
            }
        }
    }
    if shown.iter().any(|s| !*s) {
        let dx = bring(ui, nth);
        let r = Rect::from_min_size(Pos2::new(x, head.top() + 6.0), Vec2::new(more_w, 28.0)).translate(dx);
        x += more_w + 6.0;
        let mresp = crate::theme::pill_resp(ui, r, "...", "...", false, true, "The rest of the buttons");
        let can_undo = !st.motion.undo.is_empty();
        let can_redo = !st.motion.redo.is_empty();
        egui::Popup::menu(&mresp).gap(4.0).show(|ui| {
            ui.set_min_width(150.0);
            for (k, (label, _, _)) in buttons.iter().enumerate() {
                if shown[k] {
                    continue;
                }
                let enabled = match k {
                    5 => can_undo,
                    6 => can_redo,
                    _ => true,
                };
                let name = if k == 2 { "Snap resolution..." } else { *label };
                let (r, mut resp) = ui.allocate_exact_size(Vec2::new(ui.available_width().max(140.0), 30.0), Sense::click());
                if enabled {
                    resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                }
                if resp.hovered() && enabled {
                    ui.painter().rect_filled(r, CornerRadius::same(4), DARK3);
                }
                ui.painter().text(r.left_center() + Vec2::new(10.0, 0.0), Align2::LEFT_CENTER, name, font(14.5), if enabled { CONTENT1 } else { LIGHT3 });
                if resp.clicked() && enabled {
                    if k == 2 {
                        // cycles through the resolutions (the menu of the button itself is not there)
                        let steps = [0.0, 5.0, 10.0, 25.0, 50.0, 100.0];
                        let i = steps.iter().position(|s| (st.motion.snap_ms - s).abs() < 1e-3).unwrap_or(0);
                        st.motion.snap_ms = steps[(i + 1) % steps.len()];
                    } else {
                        action = Some(k);
                    }
                    ui.close();
                }
            }
        });
    }
    match action {
        Some(0) => st.motion.curves = true,
        Some(1) => st.motion.curves = false,
        Some(3) => add_key_at_playhead(st, total),
        Some(4) => {
            st.motion.view = None;
            st.motion.vrange = None;
        }
        Some(5) => undo(st),
        Some(6) => redo(st),
        _ => {}
    }
    if st.motion.view.is_some() {
        bring(ui, 8.0);
        let p = ui.painter();
        let g = p.layout_no_wrap(format!("{:.0} - {:.0} ms", view.0, view.1), font(12.0), LIGHT3);
        if limit - g.size().x > x + 8.0 {
            p.galley(Pos2::new(limit - g.size().x, head.center().y - g.size().y * 0.5), g, LIGHT3);
        }
    }
    ui.set_opacity(base);
}

/// "Time [ 423 ] ms": the time of the playhead in the motion, which can be typed over to put the playhead exactly there.
fn time_field(ui: &mut Ui, st: &mut Studio, r: Rect, total: f32) {
    let p = ui.painter().clone();
    p.text(Pos2::new(r.left(), r.center().y), Align2::LEFT_CENTER, "Time", font(13.0), LIGHT3);
    let field = Rect::from_min_size(Pos2::new(r.left() + 38.0, r.top()), Vec2::new(66.0, r.height()));
    p.rect_filled(field, CornerRadius::same(6), CONTROL);
    let cur = nice(playhead(st).unwrap_or(st.motion.last_tau).round());
    let key = "motion-time".to_string();
    let buf = st.bufs.entry(key.clone()).or_insert_with(|| cur.clone());
    let id = ui.scope_id().with("motion-time-edit");
    let resp = crate::theme::put_free(ui, field.shrink2(Vec2::new(7.0, 3.0)), egui::TextEdit::singleline(buf).id(id).frame(egui::Frame::NONE).desired_width(52.0).font(font(14.5)).align(egui::Align2::LEFT_CENTER).text_color(CONTENT1).margin(egui::Margin::ZERO));
    let text = buf.clone();
    if resp.changed() {
        if let Ok(t) = text.trim().parse::<f32>() {
            let t = t.clamp(0.0, total);
            st.anim.playing = false;
            seek_tau(st, t);
            st.motion.pinned = Some((st.anim.pos, t));
        }
    } else if !resp.has_focus() && text != cur {
        // not being typed in: follow the playhead
        st.bufs.insert(key, cur);
    }
    p.text(Pos2::new(field.right() + 6.0, r.center().y), Align2::LEFT_CENTER, "ms", font(13.0), LIGHT3);
}

fn property_list(ui: &mut Ui, st: &mut Studio, list: Rect, tau: f32) {
    let row_h = ((list.height() - 8.0) / LANES.len() as f32).clamp(28.0, 40.0);
    for (i, (pid, label)) in LANES.iter().enumerate() {
        let r = Rect::from_min_size(list.min + Vec2::new(6.0, 6.0 + i as f32 * row_h), Vec2::new(list.width() - 12.0, row_h - 2.0));
        let resp = ui.interact(r, ui.scope_id().with(("mprop", i)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        let on = st.motion.prop == i;
        let hov = crate::theme::ease(ui, resp.id.with("h"), resp.hovered() && !on);
        if on {
            ui.painter().rect_filled(r, CornerRadius::same(6), Color32::from_rgba_unmultiplied(0x8c, 0x66, 0xff, 46));
            ui.painter().rect_filled(Rect::from_min_size(r.min, Vec2::new(3.0, r.height())), CornerRadius::same(2), PROP_COLORS[i]);
        } else if hov > 0.01 {
            ui.painter().rect_filled(r, CornerRadius::same(6), Color32::from_rgba_unmultiplied(DARK2.r(), DARK2.g(), DARK2.b(), (hov * 255.0) as u8));
        }
        ui.painter().circle_filled(Pos2::new(r.left() + 16.0, r.center().y), 4.5, PROP_COLORS[i]);
        ui.painter().text(Pos2::new(r.left() + 30.0, r.center().y), Align2::LEFT_CENTER, label, font(13.5), if on { CONTENT1 } else { CONTENT2 });
        if i == COLOR_LANE {
            let color_on = st.settings.color_on;
            if color_on {
                let parsed = &st.settings;
                let c = keys::eval_color(&parsed.color_keys, tau.clamp(0.0, parsed.design_length()), parsed.design_length());
                let sw = Rect::from_center_size(Pos2::new(r.right() - 20.0, r.center().y), Vec2::new(22.0, 14.0));
                ui.painter().rect_filled(sw, CornerRadius::same(3), Color32::from_rgb(c[0].round().clamp(0.0, 255.0) as u8, c[1].round().clamp(0.0, 255.0) as u8, c[2].round().clamp(0.0, 255.0) as u8));
                ui.painter().rect_stroke(sw, CornerRadius::same(3), Stroke::new(1.0, if on { LIGHT3 } else { DARK3 }), StrokeKind::Inside);
            } else {
                ui.painter().text(Pos2::new(r.right() - 8.0, r.center().y), Align2::RIGHT_CENTER, "off", font(12.5), LIGHT3);
            }
        } else {
            let v = val_at(st, pid, tau);
            ui.painter().text(Pos2::new(r.right() - 8.0, r.center().y), Align2::RIGHT_CENTER, nice(v), font(12.5), if on { LIGHT1 } else { LIGHT3 });
        }
        if resp.clicked() {
            select_prop(st, i);
        }
    }
}
