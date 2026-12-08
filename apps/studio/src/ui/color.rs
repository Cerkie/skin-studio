//! The colour picker.
use super::*;

fn rgb_to_hsv(rgb: [u8; 3]) -> (f32, f32, f32) {
    let (r, g, b) = (rgb[0] as f32 / 255.0, rgb[1] as f32 / 255.0, rgb[2] as f32 / 255.0);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let d = max - min;
    let h = if d < 1e-6 {
        0.0
    } else if (max - r).abs() < 1e-6 {
        ((g - b) / d).rem_euclid(6.0) / 6.0
    } else if (max - g).abs() < 1e-6 {
        ((b - r) / d + 2.0) / 6.0
    } else {
        ((r - g) / d + 4.0) / 6.0
    };
    let s = if max < 1e-6 { 0.0 } else { d / max };
    (h, s, max)
}

fn hsv_to_rgb(h: f32, s: f32, v: f32) -> [u8; 3] {
    let h = h.rem_euclid(1.0) * 6.0;
    let i = h.floor() as i32;
    let f = h - i as f32;
    let p = v * (1.0 - s);
    let q = v * (1.0 - s * f);
    let t = v * (1.0 - s * (1.0 - f));
    let (r, g, b) = match i.rem_euclid(6) {
        0 => (v, t, p),
        1 => (q, v, p),
        2 => (p, v, t),
        3 => (p, q, v),
        4 => (t, p, v),
        _ => (v, p, q),
    };
    [(r * 255.0).round().clamp(0.0, 255.0) as u8, (g * 255.0).round().clamp(0.0, 255.0) as u8, (b * 255.0).round().clamp(0.0, 255.0) as u8]
}

/// Custom large osu!lazer-styled HSV color picker popup (296 px wide: big 2D SV field, thick rounded hue bar with pill marker,
/// live preview swatch, editable hex input, and RGB readout).
fn custom_color_picker(ui: &mut Ui, id: egui::Id, rgb: [u8; 3]) -> Option<[u8; 3]> {
    // Keep HSV in temp memory so dragging S=0 or V=0 never loses the current Hue.
    let hsv_id = id.with("hsv");
    let last_id = id.with("last_rgb");
    let last_rgb = ui.memory(|m| m.data.get_temp::<[u8; 3]>(last_id));
    let (mut h, mut s, mut v) = if last_rgb == Some(rgb) {
        ui.memory(|m| m.data.get_temp::<(f32, f32, f32)>(hsv_id)).unwrap_or_else(|| rgb_to_hsv(rgb))
    } else {
        rgb_to_hsv(rgb)
    };
    let mut changed = false;

    ui.set_width(304.0);
    ui.add_space(8.0);

    // 1. Large 2D Saturation × Value gradient field (284 x 210, 10 px side margin so 8.5 px ring never clips)
    let (sv_outer, _) = ui.allocate_exact_size(Vec2::new(304.0, 210.0), Sense::hover());
    let sv_rect = Rect::from_min_size(sv_outer.min + Vec2::new(10.0, 0.0), Vec2::new(284.0, 210.0));
    let sv_resp = ui.interact(sv_rect, id.with("sv"), Sense::click_and_drag()).on_hover_cursor(egui::CursorIcon::Crosshair);
    if sv_resp.dragged() || sv_resp.clicked() || sv_resp.is_pointer_button_down_on() {
        if let Some(p) = sv_resp.interact_pointer_pos() {
            s = ((p.x - sv_rect.left()) / sv_rect.width().max(1.0)).clamp(0.0, 1.0);
            v = (1.0 - (p.y - sv_rect.top()) / sv_rect.height().max(1.0)).clamp(0.0, 1.0);
            changed = true;
        }
    }
    // Paint smooth SV mesh (16x16 grid for crisp sRGB interpolation)
    {
        let mut mesh = egui::Mesh::default();
        let cols = 16usize;
        let rows = 16usize;
        for ry in 0..=rows {
            let vy = 1.0 - ry as f32 / rows as f32;
            let py = sv_rect.top() + sv_rect.height() * (ry as f32 / rows as f32);
            for rx in 0..=cols {
                let sx = rx as f32 / cols as f32;
                let px = sv_rect.left() + sv_rect.width() * sx;
                let c = hsv_to_rgb(h, sx, vy);
                mesh.colored_vertex(Pos2::new(px, py), Color32::from_rgb(c[0], c[1], c[2]));
            }
        }
        let stride = (cols + 1) as u32;
        for ry in 0..rows as u32 {
            for rx in 0..cols as u32 {
                let i = ry * stride + rx;
                mesh.add_triangle(i, i + 1, i + stride);
                mesh.add_triangle(i + 1, i + stride + 1, i + stride);
            }
        }
        ui.painter().add(egui::Shape::mesh(mesh));
        ui.painter().rect_stroke(sv_rect, CornerRadius::ZERO, Stroke::new(1.0, Color32::from_white_alpha(28)), egui::StrokeKind::Inside);
        let cx = sv_rect.left() + s * sv_rect.width();
        let cy = sv_rect.top() + (1.0 - v) * sv_rect.height();
        ui.painter().circle_stroke(Pos2::new(cx, cy), 8.5, Stroke::new(2.2, Color32::from_black_alpha(200)));
        ui.painter().circle_stroke(Pos2::new(cx, cy), 6.8, Stroke::new(2.0, Color32::WHITE));
    }

    ui.add_space(10.0);

    // 2. Thick Hue bar (284 x 24) with slim off-white vertical pill marker
    let (hue_outer, _) = ui.allocate_exact_size(Vec2::new(304.0, 24.0), Sense::hover());
    let hue_rect = Rect::from_min_size(hue_outer.min + Vec2::new(10.0, 0.0), Vec2::new(284.0, 24.0));
    let hue_resp = ui.interact(hue_rect, id.with("hue"), Sense::click_and_drag()).on_hover_cursor(egui::CursorIcon::PointingHand);
    let room = 14.0;
    if hue_resp.dragged() || hue_resp.clicked() || hue_resp.is_pointer_button_down_on() {
        if let Some(p) = hue_resp.interact_pointer_pos() {
            h = ((p.x - hue_rect.left() - room * 0.5) / (hue_rect.width() - room).max(1.0)).clamp(0.0, 1.0);
            changed = true;
        }
    }
    {
        let stops = 24usize;
        let mut mesh = egui::Mesh::default();
        for i in 0..=stops {
            let f = i as f32 / stops as f32;
            let px = hue_rect.left() + hue_rect.width() * f;
            let c = hsv_to_rgb(f, 1.0, 1.0);
            let col = Color32::from_rgb(c[0], c[1], c[2]);
            mesh.colored_vertex(Pos2::new(px, hue_rect.top()), col);
            mesh.colored_vertex(Pos2::new(px, hue_rect.bottom()), col);
        }
        for i in 0..stops as u32 {
            let k = i * 2;
            mesh.add_triangle(k, k + 2, k + 1);
            mesh.add_triangle(k + 2, k + 3, k + 1);
        }
        ui.painter().add(egui::Shape::mesh(mesh));
        ui.painter().rect_stroke(hue_rect, CornerRadius::ZERO, Stroke::new(1.0, Color32::from_white_alpha(28)), egui::StrokeKind::Inside);
        let hx = hue_rect.left() + room * 0.5 + (hue_rect.width() - room) * h;
        let marker = Rect::from_center_size(Pos2::new(hx, hue_rect.center().y), Vec2::new(8.0, 18.0));
        ui.painter().rect_filled(marker.expand(1.0), CornerRadius::same(4), Color32::from_black_alpha(150));
        ui.painter().rect_filled(marker, CornerRadius::same(3), Color32::WHITE);
    }

    ui.add_space(10.0);

    // 3. Bottom bar: large preview swatch + editable hex input + RGB readout
    let mut cur_rgb = if changed { hsv_to_rgb(h, s, v) } else { rgb };
    let (bot_outer, _) = ui.allocate_exact_size(Vec2::new(304.0, 34.0), Sense::hover());
    let bot = Rect::from_min_size(bot_outer.min + Vec2::new(10.0, 0.0), Vec2::new(284.0, 32.0));
    let preview_rect = Rect::from_min_size(bot.min, Vec2::new(48.0, 32.0));
    ui.painter().rect_filled(preview_rect, CornerRadius::same(5), Color32::from_rgb(cur_rgb[0], cur_rgb[1], cur_rgb[2]));
    ui.painter().rect_stroke(preview_rect, CornerRadius::same(5), Stroke::new(1.0, Color32::from_white_alpha(38)), egui::StrokeKind::Inside);

    let hex_rect = Rect::from_min_size(Pos2::new(preview_rect.right() + 10.0, bot.top()), Vec2::new(98.0, 32.0));
    ui.painter().rect_filled(hex_rect, CornerRadius::same(5), CONTROL);
    ui.painter().rect_stroke(hex_rect, CornerRadius::same(5), Stroke::new(1.0, DARK3), egui::StrokeKind::Inside);
    let hex_id = id.with("hexbuf");
    let canonical = format!("#{:02x}{:02x}{:02x}", cur_rgb[0], cur_rgb[1], cur_rgb[2]);
    let mut buf = ui.memory(|m| m.data.get_temp::<String>(hex_id)).unwrap_or_else(|| canonical.clone());
    if changed {
        buf = canonical.clone();
    }
    let hresp = th::put_free(
        ui,
        hex_rect.shrink2(Vec2::new(8.0, 6.0)),
        egui::TextEdit::singleline(&mut buf)
            .id(id.with("hexedit"))
            .frame(egui::Frame::NONE)
            .desired_width(hex_rect.width() - 16.0)
            .font(FontId::new(14.5, FontFamily::Proportional))
            .text_color(CONTENT1)
            .margin(egui::Margin::ZERO),
    );
    if hresp.changed() {
        if let Some(c) = state::hex_to_rgb(&buf) {
            cur_rgb = c;
            (h, s, v) = rgb_to_hsv(c);
            changed = true;
        }
    } else if !hresp.has_focus() {
        buf = canonical;
    }
    ui.memory_mut(|m| m.data.insert_temp(hex_id, buf));

    let rgb_text = format!("{}, {}, {}", cur_rgb[0], cur_rgb[1], cur_rgb[2]);
    ui.painter().text(Pos2::new(bot.right() - 2.0, bot.center().y), Align2::RIGHT_CENTER, rgb_text, FontId::new(13.0, th::light()), CONTENT2);
    ui.add_space(6.0);

    ui.memory_mut(|m| {
        m.data.insert_temp(hsv_id, (h, s, v));
        m.data.insert_temp(last_id, cur_rgb);
    });
    if changed { Some(cur_rgb) } else { None }
}

/// A color swatch that opens our custom large HSV color picker; returns the new color when it changes.
pub(crate) fn swatch_picker(ui: &mut Ui, id: &str, rect: Rect, rgb: [u8; 3]) -> Option<[u8; 3]> {
    let pid = ui.scope_id().with(("swatch", id));
    let resp = ui.interact(rect, pid, Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Pick a color");
    let h = th::ease(ui, resp.id.with("h"), resp.hovered());
    ui.painter().rect_filled(rect, CornerRadius::same(4), Color32::from_rgb(rgb[0], rgb[1], rgb[2]));
    ui.painter().rect_stroke(rect, CornerRadius::same(4), Stroke::new(1.0 + h, th::lerp_c(DARK3, LIGHT4, h)), egui::StrokeKind::Inside);
    let mut out = None;
    egui::Popup::menu(&resp).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).gap(6.0).show(|ui| {
        out = custom_color_picker(ui, pid, rgb);
    });
    out
}
