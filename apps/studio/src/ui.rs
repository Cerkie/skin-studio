//! The interface: a big live gameplay view with lazer-style settings overlaid on the left. Every control edits the
//! settings (or the playback options) and the view updates at once.
use egui::{Align2, Color32, CornerRadius, FontFamily, FontId, Pos2, Rect, Sense, Stroke, Ui, Vec2};
use engine::presets;

use crate::state;
use crate::studio::{How, Mode, PickKind, Reload, Studio, Tab, TABS};
use crate::theme::{self as th, pal::*, Kind};

mod toolbar;
mod transport;
mod anim_card;
mod settings;
mod color;

use toolbar::*;
use transport::*;
pub(crate) use anim_card::*;
pub(crate) use settings::*;
pub(crate) use color::*;

#[cfg(test)]
mod logo_tests;
#[cfg(test)]
mod zoom_tests;

pub const PANEL_W: f32 = 470.0;

/// A rectangle nothing else draws: where it is in the frame's shapes, the window over everything starts, and app.rs blurs what is
/// drawn before it. The red of its (transparent) colour is how far the blur has faded in, 0 to 255.
pub const BLUR_MARK: Rect = Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(0.5, 0.25));

/// Blurs (and so quiets) the whole application behind a window that is over everything this frame: the mark sits on top of the
/// panels (in the middle layers, which nothing else uses) and under the window (in the foreground). The blur fades in as the window
/// does (egui fades a new area in over `animation_time`, quadratic out).
pub fn blur_behind(ctx: &egui::Context) {
    let key = egui::Id::NULL.with("blur-behind-since");
    let (frame, now) = (ctx.cumulative_frame_nr(), ctx.input(|i| i.time));
    // (since when it has been asked for in every frame; it starts again after a frame without)
    let since = ctx.data_mut(|d| {
        let (last, since) = d.get_temp::<(u64, f64)>(key).unwrap_or((u64::MAX, now));
        let since = if last == frame || last.wrapping_add(1) == frame { since } else { now };
        d.insert_temp(key, (frame, since));
        since
    });
    let age = (now - since) as f32 + ctx.input(|i| i.predicted_dt) * 0.5;
    let t = egui::emath::easing::quadratic_out((age / ctx.global_style().animation_time.max(1e-3)).clamp(0.0, 1.0));
    let amount = Color32::from_rgba_premultiplied((t * 255.0).round() as u8, 0, 0, 0);
    ctx.layer_painter(egui::LayerId::new(egui::Order::Middle, egui::Id::NULL.with("blur-behind"))).rect_filled(BLUR_MARK, 0.0, amount);
}
const SIDEBAR_W: f32 = 152.0;

/// What the session looks like right now.
#[derive(Default, Clone)]
pub struct SessionView {
    pub loaded: bool,
    pub clock: f32,
    pub start: f32,
    pub end: f32,
    pub playing: bool,
    pub info: String,
    /// What the automatic offset found (`None` when it is off).
    pub auto_offset: Option<String>,
    /// The map's page on osu.ppy.sh, when it was uploaded.
    pub link: Option<String>,
    /// What osu!lazer's offsets for the map add (minus its online offset, plus your own of it in lazer), in ms.
    pub map_offset: Option<f32>,
}

/// What the interface asks the app to do to the session.
#[derive(Default)]
pub struct UiOut {
    /// Where the gameplay view goes, in points.
    pub viewport: Option<Rect>,
    pub toggle_play: bool,
    pub seek: Option<f32>,
    pub seek_by: Option<f32>,
    pub volume: Option<f32>,
    pub mix: Option<preview_window::session::Mix>,
    pub offset: Option<f32>,
    pub cursor: Option<f32>,
    pub cursor_visible: Option<bool>,
    pub hit_lighting: Option<bool>,
    pub snaking: Option<(bool, bool)>,
    pub hidden: Option<bool>,
    pub difficulty: Option<(Option<f32>, Option<f32>, bool)>,
    pub speed: Option<f32>,
}

/// A rounded bubble with a value, above `anchor` (bottom centre). Painted in the Tooltip layer so it never clips to a panel.
fn bubble(ui: &Ui, anchor: Pos2, text: &str) {
    let p = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, ui.scope_id().with("bubble")));
    let galley = p.layout_no_wrap(text.to_string(), FontId::new(14.0, FontFamily::Proportional), CONTENT1);
    let size = galley.size() + Vec2::new(16.0, 8.0);
    let screen = ui.ctx().content_rect();
    let x = (anchor.x - size.x * 0.5).clamp(screen.left() + 6.0, (screen.right() - size.x - 6.0).max(screen.left() + 6.0));
    let y = (anchor.y - size.y).max(screen.top() + 6.0);
    let rect = Rect::from_min_size(Pos2::new(x, y), size);
    p.rect_filled(rect.translate(Vec2::new(0.0, 2.0)).expand(1.0), CornerRadius::same(6), Color32::from_black_alpha(90));
    p.rect_filled(rect, CornerRadius::same(6), BACKGROUND6);
    p.rect_stroke(rect, CornerRadius::same(6), Stroke::new(1.0, LIGHT4), egui::StrokeKind::Inside);
    p.galley(rect.min + Vec2::new(8.0, 4.0), galley, CONTENT1);
}

fn fmt_speed(v: f32) -> String {
    let s = format!("{:.2}", v);
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// Where the pointer is on a bar it holds, from the moment it is pressed (egui's `dragged` only starts after the pointer has moved
/// a few points, which made the bars feel sticky and jump once they let go of the spot); only on the press and when it moves, so a
/// held still bar does not keep seeking.
fn held_x(ui: &Ui, resp: &egui::Response) -> Option<f32> {
    if !resp.is_pointer_button_down_on() {
        return None;
    }
    let fresh = ui.input(|i| i.pointer.any_pressed() || i.pointer.delta() != Vec2::ZERO);
    fresh.then(|| resp.interact_pointer_pos().map(|p| p.x)).flatten()
}

/// The fraction of a bar (inset by the knob's radius at each end, as `mini_track` draws it) at `x`.
fn bar_frac(bar: Rect, x: f32) -> f32 {
    ((x - bar.left() - th::KNOB_R) / (bar.width() - 2.0 * th::KNOB_R).max(1.0)).clamp(0.0, 1.0)
}

/// A compact slider with a value bubble while it is held. Returns true when `f` (0..1) changed.
fn mini_slider(ui: &mut Ui, id: &str, area: Rect, f: &mut f32, tip: impl Fn(f32) -> String) -> bool {
    let resp = ui.interact(area, ui.scope_id().with(id), Sense::click_and_drag()).on_hover_cursor(egui::CursorIcon::PointingHand);
    let mut changed = false;
    if let Some(x) = held_x(ui, &resp) {
        *f = bar_frac(area, x);
        changed = true;
    }
    let held = resp.is_pointer_button_down_on();
    let x = th::mini_track(ui, id, area, *f, resp.hovered() || held);
    if held {
        bubble(ui, Pos2::new(x, area.top() - 2.0), &tip(*f));
    }
    th::control(ui, &resp, area, 7, egui::WidgetInfo { current_text_value: Some(tip(*f)), ..egui::WidgetInfo::slider(true, *f as f64, "Playback speed") });
    changed
}

/// Messages from the app (export done, errors) in a card over the view: wrapped, never cut short, gone after a few seconds; an error
/// stays until it is clicked away. Returns `true` if the user clicked the toast to dismiss it.
fn toast(ui: &mut Ui, st: &mut Studio, view: Rect) -> bool {
    if st.status != st.toast.shown {
        st.toast.shown = st.status.clone();
        st.toast.at = std::time::Instant::now();
    }
    let is_err = st.status.starts_with("Could not") || st.status.starts_with("Failed") || st.status.starts_with("Error");
    let dur = if is_err { f32::MAX } else { (4.5 + st.status.len() as f32 * 0.045).clamp(5.0, 10.0) };
    let age = st.toast.at.elapsed().as_secs_f32();
    if st.status.is_empty() || age > dur {
        return false;
    }
    let a = ((age * 6.0).min(1.0) * ((dur - age) * 2.0).min(1.0)).clamp(0.0, 1.0);
    let accent = if is_err { PINK3 } else { COLOR3 };
    let w = (view.width() - 48.0).clamp(220.0, 620.0);
    let galley = ui.painter().layout(st.status.clone(), FontId::new(14.0, FontFamily::Proportional), CONTENT1.gamma_multiply(a), w - 38.0);
    let size = galley.size() + Vec2::new(38.0, 24.0);
    let rect = Rect::from_min_size(Pos2::new(view.center().x - size.x * 0.5, view.bottom() - 20.0 - size.y), size);
    th::shadow(ui.painter(), rect, 10, (110.0 * a) as u8);
    ui.painter().rect_filled(rect, CornerRadius::same(10), Color32::from_rgba_unmultiplied(0x1c, 0x1a, 0x22, (240.0 * a) as u8));
    let bar = Rect::from_min_size(rect.min + Vec2::new(6.0, 7.0), Vec2::new(3.0, (rect.height() - 14.0).max(8.0)));
    ui.painter().rect_filled(bar, CornerRadius::same(2), accent.gamma_multiply(a));
    ui.painter().rect_stroke(rect, CornerRadius::same(10), Stroke::new(1.0, Color32::from_white_alpha((30.0 * a) as u8)), egui::StrokeKind::Inside);
    ui.painter().galley(rect.min + Vec2::new(18.0, 12.0), galley, CONTENT1);
    let resp = ui.interact(rect, ui.scope_id().with("toast"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    th::control(ui, &resp, rect, 10, th::named(egui::Role::Button, true, format!("Dismiss: {}", st.status)));
    if resp.clicked() {
        st.status.clear();
        return true;
    }
    false
}

/// While the preview plays an element from the creator (`Studio::element_preview`): a card at the top of the view saying so, with the
/// way back to the editor and the way out of it. `true` when it was clicked.
fn element_preview_banner(ui: &mut Ui, st: &mut Studio, view: Rect) -> bool {
    let Some((_, name)) = st.element_preview.clone() else { return false };
    let text = format!("Playing with {name} from the element creator");
    let f = FontId::new(14.0, th::semibold());
    let tw = ui.painter().layout_no_wrap(text.clone(), f.clone(), CONTENT1).size().x;
    let w = (tw + 32.0 + 2.0 * 128.0 + 8.0).min(view.width() - 24.0);
    let rect = Rect::from_center_size(Pos2::new(view.center().x, view.top() + 44.0), Vec2::new(w, 44.0));
    th::shadow(ui.painter(), rect, 10, 110);
    ui.painter().rect_filled(rect, CornerRadius::same(10), Color32::from_rgba_unmultiplied(0x1c, 0x1a, 0x22, 240));
    let shown = th::fit_text(ui.painter(), &text, &f, (w - 2.0 * 128.0 - 40.0).max(40.0));
    let cut = shown != text;
    let tr = ui.painter().text(Pos2::new(rect.left() + 16.0, rect.center().y), Align2::LEFT_CENTER, shown, f, CONTENT1);
    th::cut_tip(ui, "el-prev", tr, cut, &text);
    let back_r = Rect::from_min_size(Pos2::new(rect.right() - 2.0 * 126.0 - 8.0, rect.top() + 7.0), Vec2::new(122.0, 30.0));
    let stop_r = Rect::from_min_size(Pos2::new(rect.right() - 126.0 - 4.0, rect.top() + 7.0), Vec2::new(122.0, 30.0));
    let mut hit = ui.interact(rect, ui.scope_id().with("el-prev"), Sense::CLICK).clicked();
    if th::pill(ui, back_r, "el-prev-back", "Back to editor", false, true, "Back to the element creator (the preview keeps the element)") {
        st.mode = crate::studio::Mode::Skin;
        hit = true;
    }
    if th::pill(ui, stop_r, "el-prev-stop", "Stop", true, true, "Play the skin as it is again") {
        st.element_preview = None;
        st.request_reload(Reload::SameMap);
        hit = true;
    }
    hit
}

fn fmt_time(ms: f32) -> String {
    let s = (ms.max(0.0) / 1000.0) as u32;
    format!("{}:{:02}", s / 60, s % 60)
}

pub fn draw(root: &mut Ui, st: &mut Studio, sv: &SessionView, out: &mut UiOut) {
    st.warm_logo_sound();
    // Capture before popups close on an outside click this frame so clicking the viewport to dismiss a popup doesn't also toggle play.
    let popup_was_open = egui::Popup::is_any_open(root.ctx());
    // ---- toolbar
    egui::Panel::top("toolbar").exact_size(56.0).frame(egui::Frame::new().fill(BACKGROUND6).inner_margin(egui::Margin::ZERO)).show(root, |ui| {
        let bar = ui.max_rect();
        ui.painter().line_segment([bar.left_bottom(), bar.right_bottom()], Stroke::new(1.0, Color32::from_white_alpha(10)));
        ui.horizontal_centered(|ui| {
            logo(ui, st);
            ui.add_space(14.0);
            panel_toggle(ui, st);
            ui.add_space(10.0);
            mode_switch(ui, st);
            ui.add_space(14.0);
            if st.mode == Mode::Skin {
                st.with_editor(|ed, h| crate::skin_editor::toolbar(ui, ed, h));
            } else {
                file_menu(ui, st);
                ui.add_space(10.0);
                export_buttons(ui, st);
                // left out when the window is too narrow for it (the first start shows the card anyway)
                let guide_w = ui.painter().layout_no_wrap("Guide".to_string(), FontId::new(15.0, th::semibold()), CONTENT1).size().x + 28.0 + 6.0;
                if bar.right() - 16.0 - ui.cursor().left() >= guide_w {
                    ui.add_space(6.0);
                    if th::button(ui, "Guide", Kind::Ghost, true).on_hover_text("What is what, and where to start").clicked() {
                        st.show_guide = !st.show_guide;
                    }
                }
            }
            ui.add_space(6.0);
            settings_menu(ui, st);
            // the path (or what is being edited) in what is left of the bar, cut at its start so that its end is the part that shows, and
            // left out when there is no room for it
            let msg = if st.mode == Mode::Skin {
                crate::skin_editor::title(&st.skin_ed)
            } else if let Some(p) = &st.path {
                p.to_string_lossy().to_string()
            } else {
                String::new()
            };
            let left = ui.cursor().left() + 16.0;
            let room = bar.right() - 16.0 - left;
            if room > 80.0 && !msg.is_empty() {
                let font = FontId::new(13.0, th::light());
                let shown = th::fit_text_start(ui.painter(), &msg, &font, room);
                let cut = shown != msg;
                let tr = ui.painter().text(Pos2::new(bar.right() - 16.0, bar.center().y), Align2::RIGHT_CENTER, shown, font, LIGHT3);
                th::cut_tip(ui, "path", tr, cut, &msg);
            }
        });
    });

    // the skin editor has the rest of the window to itself: no gameplay, no motion editor
    if st.mode == Mode::Skin {
        // (the tour is about the Followpoints half; going to the skin editor ends it)
        st.tour = None;
        st.with_editor(|ed, h| crate::skin_editor::draw(root, ed, h));
        crate::export::window(root, st);
        let mut r = root.max_rect();
        r.max.y = (r.max.y - 30.0).max(r.min.y);
        toast(root, st, r);
        return;
    }

    // ---- settings overlay (folded away with the button next to the name in the toolbar)
    // it slides in and out with the button next to the name in the toolbar
    let mut panel_open = st.cfg.panel_open;
    let restore = th::slide_time(root.ctx(), 0.22);
    egui::Panel::left("settings").exact_size(PANEL_W).resizable(false).frame(egui::Frame::new().fill(BACKGROUND4).inner_margin(egui::Margin::ZERO)).show_collapsible(root, &mut panel_open, |ui| {
        restore();
        let full = ui.max_rect();
        let side = Rect::from_min_max(full.min, Pos2::new(full.left() + SIDEBAR_W, full.bottom()));
        let body = Rect::from_min_max(Pos2::new(full.left() + SIDEBAR_W, full.top()), full.max);
        th::vgradient(ui.painter(), body, BACKGROUND4, th::darken(BACKGROUND4, 0.08));
        th::vgradient(ui.painter(), side, th::lighten(BACKGROUND5, 0.03), th::darken(BACKGROUND5, 0.12));
        // the panel casts a soft shadow onto the view
        for i in 0..14 {
            let x = full.right() + i as f32 * 1.6;
            ui.painter().rect_filled(Rect::from_min_max(Pos2::new(x, full.top()), Pos2::new(x + 1.7, full.bottom())), 0.0, Color32::from_black_alpha((70.0 * (1.0 - i as f32 / 14.0).powi(2)) as u8));
        }
        // Ctrl 1 to 4 open the pages, Ctrl F the search
        let (page_key, find_key) = ui.input_mut(|i| {
            let m = egui::Modifiers::COMMAND;
            let page = [egui::Key::Num1, egui::Key::Num2, egui::Key::Num3, egui::Key::Num4].iter().position(|k| i.consume_key(m, *k));
            (page, i.consume_key(m, egui::Key::F))
        });
        if let Some(n) = page_key {
            st.tab = TABS[n].0;
            st.search.text.clear();
        }
        if find_key {
            st.search.open = true;
            st.search.focus = true;
        }
        st.cfg.page = TABS.iter().position(|(t, _)| *t == st.tab).unwrap_or(0);
        let searching_now = !st.search.text.trim().is_empty();
        ui.scope_builder(egui::UiBuilder::new().max_rect(side), |ui| {
            ui.add_space(10.0);
            for (n, (tab, name)) in TABS.into_iter().enumerate() {
                let icon = match tab { Tab::Animation => 0, Tab::Timing => 2, Tab::Look => 4, Tab::Gameplay => 6 };
                let selected = st.tab == tab && !searching_now;
                if th::sidebar_item(ui, name, icon, selected).on_hover_text(format!("Ctrl+{}", n + 1)).clicked() {
                    st.tab = tab;
                    st.search.text.clear();
                }
            }
            // the settings search sits with the tabs; its box opens over the settings while it is used (and closes once it is
            // empty and left)
            ui.add_space(8.0);
            if th::sidebar_item(ui, "Search", 10, searching_now).on_hover_text("Ctrl+F").clicked() {
                st.search.open = true;
                st.search.focus = true;
            }
        });
        let searching = st.search.open || !st.search.text.trim().is_empty();
        // the box slides down from the top of the settings (and back up), pushing them down as it comes
        let shown = th::ease(ui, ui.scope_id().with("search-shown"), searching);
        let body = if shown > 0.001 {
            let h = 56.0 * shown;
            let search_rect = Rect::from_min_size(Pos2::new(body.left(), body.top() - 56.0 + h), Vec2::new(body.width(), 56.0));
            let clip = Rect::from_min_max(body.min, Pos2::new(body.right(), body.top() + h));
            ui.scope_builder(egui::UiBuilder::new().max_rect(search_rect), |ui| {
                ui.set_clip_rect(clip.intersect(ui.clip_rect()));
                ui.multiply_opacity(shown);
                let resp = th::search_box(ui, search_rect, &mut st.search.text);
                if !searching {
                    resp.surrender_focus();
                } else if st.search.focus {
                    resp.request_focus();
                    st.search.focus = false;
                } else if !resp.has_focus() && st.search.text.trim().is_empty() {
                    st.search.open = false;
                }
            });
            Rect::from_min_max(Pos2::new(body.left(), body.top() + h), body.max)
        } else {
            body
        };
        ui.scope_builder(egui::UiBuilder::new().max_rect(body), |ui| {
            egui::ScrollArea::vertical().id_salt(("fp-tab", st.tab as u8, !st.search.text.trim().is_empty())).auto_shrink([false, false]).show(ui, |ui| {
                ui.set_width(body.width());
                ui.spacing_mut().item_spacing = Vec2::new(0.0, 0.0);
                if !st.search.text.trim().is_empty() {
                    search_results(ui, st);
                    return;
                }
                let title = TABS.iter().find(|(t, _)| *t == st.tab).map(|(_, n)| *n).unwrap_or("");
                let top = ui.cursor().min.y;
                th::section_header(ui, title);
                if st.tab == Tab::Timing {
                    // a "?" after the title starts the Timing tour (the title is 30 points, light, 14 in, under 8 points of space)
                    let tw = ui.painter().layout_no_wrap(title.to_string(), FontId::new(30.0, th::light()), CONTENT1).size().x;
                    let c = Pos2::new(ui.max_rect().left() + 14.0 + tw + 20.0, top + 8.0 + 19.0);
                    crate::tour::help_button(ui, Rect::from_center_size(c, Vec2::splat(22.0)), st, crate::tour::Which::Timing, "What each Timing setting does (a short tour)");
                }
                match st.tab {
                    Tab::Animation => tab_animation(ui, st),
                    Tab::Timing => tab_timing(ui, st),
                    Tab::Look => tab_look(ui, st),
                    Tab::Gameplay => tab_gameplay(ui, st, sv, out),
                }
                ui.add_space(40.0);
            });
        });
    });
    crate::maps::window(root, st);
    crate::export::window(root, st);
    restore();

    // the transport lives in a bar under the view
    egui::Panel::bottom("transport_bar").exact_size(66.0).frame(egui::Frame::new().fill(BACKGROUND6).inner_margin(egui::Margin::ZERO)).show(root, |ui| {
        let bar = ui.max_rect();
        ui.painter().line_segment([bar.left_top(), bar.right_top()], Stroke::new(1.0, Color32::from_white_alpha(10)));
        let tr = Rect::from_min_size(Pos2::new(bar.left() + 16.0, bar.top() + 6.0), Vec2::new(bar.width() - 32.0, 54.0));
        transport(ui, tr, st, sv, out);
    });

    // the motion editor, with the animation preview, is docked above the transport bar (it can be folded away)
    crate::motion::dock(root, st);

    // ---- the gameplay view fills the rest
    egui::CentralPanel::default().frame(egui::Frame::new().fill(Color32::TRANSPARENT)).show(root, |ui| {
        let rect = ui.max_rect();
        out.viewport = Some(rect);
        let clicked = ui.interact(rect, ui.scope_id().with("view"), Sense::CLICK).clicked();
        let (mods_clicked, mods_w) = gameplay_mods_chip(ui, rect, st, out);
        let guiding = !st.cfg.welcomed || st.show_guide;
        if guiding {
            guide(ui, st);
        }
        let toast_clicked = toast(ui, st, rect);
        let banner_clicked = element_preview_banner(ui, st, rect);
        let link_clicked = sv.loaded && map_info(ui, rect, sv, mods_w);
        if clicked && !guiding && !mods_clicked && !toast_clicked && !banner_clicked && !link_clicked && sv.loaded && !popup_was_open && !egui::Popup::is_any_open(ui.ctx()) {
            out.toggle_play = true;
        }
        if st.load.loading {
            ui.painter().text(rect.center(), Align2::CENTER_CENTER, "Loading the map…", FontId::new(22.0, th::light()), CONTENT2);
        } else if !st.load.error.is_empty() {
            ui.painter().text(rect.center(), Align2::CENTER_CENTER, &st.load.error, FontId::new(18.0, th::light()), CONTENT2);
        }
    });
    crate::tour::draw(root, st);
}

/// The map's title and details at the top left of the view, with a button after the title that opens its page on osu.ppy.sh.
/// True when the button was used.
fn map_info(ui: &mut Ui, rect: Rect, sv: &SessionView, mods_w: f32) -> bool {
    if sv.info.is_empty() {
        return false;
    }
    let link_w = if sv.link.is_some() { 26.0 } else { 0.0 };
    let max_w = (rect.width() - mods_w - 44.0 - link_w).max(80.0);
    let mut lines = sv.info.lines();
    let mut used = false;
    if let Some(title) = lines.next() {
        let tf = FontId::new(13.5, th::semibold());
        let shown = th::fit_text(ui.painter(), title, &tf, max_w);
        let cut = shown != title;
        let tr = ui.painter().text(Pos2::new(rect.left() + 16.0, rect.top() + 11.0), Align2::LEFT_TOP, shown, tf, Color32::from_white_alpha(190));
        th::cut_tip(ui, "map-title", tr, cut, title);
        if let Some(url) = &sv.link {
            let b = Rect::from_center_size(Pos2::new(tr.right() + 14.0, tr.center().y), Vec2::new(22.0, 20.0));
            let resp = ui.interact(b, ui.scope_id().with("map-link"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Open the map's page on osu.ppy.sh");
            let hov = th::ease(ui, resp.id.with("h"), resp.hovered());
            if hov > 0.0 {
                ui.painter().rect_filled(b, CornerRadius::same(4), Color32::from_white_alpha((24.0 * hov) as u8));
            }
            // an "open outside" mark: a box with an arrow leaving it at the top right
            let col = th::lerp_c(Color32::from_white_alpha(130), Color32::from_white_alpha(230), hov);
            let s = Stroke::new(1.4, col);
            let c = b.center();
            let p = |x: f32, y: f32| c + Vec2::new(x, y);
            ui.painter().add(egui::Shape::line(vec![p(0.5, -4.5), p(-4.5, -4.5), p(-4.5, 4.5), p(4.5, 4.5), p(4.5, -0.5)], s));
            ui.painter().line_segment([p(-0.5, 0.5), p(5.0, -5.0)], s);
            ui.painter().add(egui::Shape::line(vec![p(1.5, -5.0), p(5.0, -5.0), p(5.0, -1.5)], s));
            th::control(ui, &resp, b, 4, th::named(egui::Role::Link, true, "Open the map's page on osu.ppy.sh"));
            if resp.clicked() {
                crate::export::open_path(url);
                used = true;
            }
        }
    }
    if let Some(meta) = lines.next() {
        let mf = FontId::new(12.0, th::light());
        let shown = th::fit_text(ui.painter(), meta, &mf, max_w + link_w);
        let cut = shown != meta;
        let mr = ui.painter().text(Pos2::new(rect.left() + 16.0, rect.top() + 29.0), Align2::LEFT_TOP, shown, mf, Color32::from_white_alpha(130));
        th::cut_tip(ui, "map-meta", mr, cut, meta);
    }
    used
}

/// "Map" at the top right of the gameplay preview: what plays (a random map or a chosen one, from which library), the HR/HD mods and
/// custom CS/AR. Returns `(interacted, chip_width)`.
fn gameplay_mods_chip(ui: &mut Ui, view: Rect, st: &mut Studio, out: &mut UiOut) -> (bool, f32) {
    if view.width() < 220.0 || view.height() < 60.0 {
        return (false, 0.0);
    }
    let mut parts: Vec<String> = Vec::new();
    if st.cfg.mod_hr { parts.push("HR".into()); }
    if st.cfg.mod_hd { parts.push("HD".into()); }
    if st.cfg.cs_override_on { parts.push(format!("CS {:.1}", st.cfg.cs_override)); }
    if st.cfg.ar_override_on { parts.push(format!("AR {:.1}", st.cfg.ar_override)); }
    let active = !parts.is_empty();
    let label = if active { format!("Map Â· {}", parts.join(" Â· ")) } else { "Map".to_string() };
    let font = FontId::new(13.0, th::semibold());
    let tw = ui.painter().layout_no_wrap(label.clone(), font.clone(), CONTENT1).size().x;
    let w = (tw + 32.0).clamp(72.0, (view.width() - 32.0).max(72.0));
    let chip = Rect::from_min_size(Pos2::new(view.right() - 14.0 - w, view.top() + 10.0), Vec2::new(w, 28.0));
    let resp = ui.interact(chip, ui.scope_id().with("gp-mods"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("The map that plays: another map, the mods (HR / HD) and custom CS / AR");
    let hov = th::ease(ui, resp.id.with("h"), resp.hovered());
    let bg = if active {
        th::lerp_c(COLOR3, th::lighten(COLOR3, 0.16), hov)
    } else {
        th::lerp_c(Color32::from_rgba_unmultiplied(0x1c, 0x1a, 0x24, 210), DARK3, hov)
    };
    ui.painter().rect_filled(chip, CornerRadius::same(6), bg);
    ui.painter().rect_stroke(chip, CornerRadius::same(6), Stroke::new(1.0, Color32::from_white_alpha(if active { 45 } else { 24 })), egui::StrokeKind::Inside);
    let shown = th::fit_text(ui.painter(), &label, &font, (w - 24.0).max(20.0));
    ui.painter().text(Pos2::new(chip.left() + 10.0, chip.center().y), Align2::LEFT_CENTER, shown, font, CONTENT1);
    let c = Pos2::new(chip.right() - 12.0, chip.center().y + 0.5);
    ui.painter().add(egui::Shape::line(vec![c + Vec2::new(-3.5, -2.0), c + Vec2::new(0.0, 2.0), c + Vec2::new(3.5, -2.0)], Stroke::new(1.6, CONTENT1)));
    th::control(ui, &resp, chip, 6, th::named(egui::Role::Button, true, format!("Map: {label}")));
    egui::Popup::menu(&resp).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).gap(6.0).show(|ui| {
        ui.set_width(300.0);
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        th::subsection_header(ui, "Map");
        if th::button_wide(ui, "Play a random map (F2)", Kind::Purple, true).on_hover_text(if st.cfg.library == "stable" { "From your osu!stable Songs folder" } else { "From osu!lazer (or the Songs folder when lazer is not found)" }).clicked() {
            st.new_map();
            ui.close();
        }
        if th::button_wide(ui, "Browse maps…", Kind::Dark, true).on_hover_text("Search the maps of osu!lazer or osu!stable and pick one").clicked() {
            st.maps.show();
            ui.close();
        }
        let (cr, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 26.0), Sense::hover());
        ui.painter().text(Pos2::new(cr.left() + 14.0, cr.center().y), Align2::LEFT_CENTER, "Random maps come from", FontId::new(13.5, th::light()), CONTENT2);
        let (row, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 30.0), Sense::hover());
        let gap = 6.0;
        let pw = (row.width() - 24.0 - gap * 2.0) / 3.0;
        for (k, (key, label, tip)) in [("auto", "Automatic", "osu!lazer when it is installed, the osu!stable Songs folder otherwise"), ("lazer", "osu!lazer", "osu!lazer's library"), ("stable", "osu!stable", "The osu!stable Songs folder")].into_iter().enumerate() {
            let r = Rect::from_min_size(Pos2::new(row.left() + 12.0 + k as f32 * (pw + gap), row.top()), Vec2::new(pw, 28.0));
            if th::pill(ui, r, &format!("lib-{k}"), label, st.cfg.library == key, true, tip) && st.cfg.library != key {
                st.cfg.library = key.to_string();
                st.new_map();
            }
        }
        ui.add_space(6.0);
        // the star ratings a random map is picked from (saved once the slider is let go)
        let stars_dirty = ui.scope_id().with("stars-cfg-dirty");
        let top = crate::paths::STARS_NO_MAX;
        let mut lo = st.cfg.stars_min;
        let lo_txt = if lo <= 0.0 { "Any".to_string() } else { format!("{lo:.1}★") };
        if th::value_slider_def(ui, "stars_min", "Random maps from (stars)", &lo_txt, &mut lo, (0.0, top), (0.0, top), 0.1, 1.0, Some(0.0)) {
            st.cfg.stars_min = (lo * 10.0).round() / 10.0;
            st.cfg.stars_max = st.cfg.stars_max.max(st.cfg.stars_min);
            ui.memory_mut(|m| m.data.insert_temp(stars_dirty, true));
        }
        let mut hi = st.cfg.stars_max;
        let hi_txt = if hi >= top { "No limit".to_string() } else { format!("{hi:.1}★") };
        if th::value_slider_def(ui, "stars_max", "Random maps up to (stars)", &hi_txt, &mut hi, (0.0, top), (0.0, top), 0.1, 1.0, Some(top)) {
            st.cfg.stars_max = (hi * 10.0).round() / 10.0;
            st.cfg.stars_min = st.cfg.stars_min.min(st.cfg.stars_max);
            ui.memory_mut(|m| m.data.insert_temp(stars_dirty, true));
        }
        if !ui.input(|i| i.pointer.any_down()) && ui.memory(|m| m.data.get_temp::<bool>(stars_dirty)).unwrap_or(false) {
            ui.memory_mut(|m| m.data.remove::<bool>(stars_dirty));
        }
        if th::button_wide(ui, "Choose the Songs folder…", Kind::Dark, true).on_hover_text(if st.cfg.songs.is_empty() { "No Songs folder found yet".to_string() } else { st.cfg.songs.clone() }).clicked() {
            st.pick(PickKind::Songs, How::Folder);
            ui.close();
        }
        // a map's own skin pictures are never drawn; its colors (combo colors, slider border and body) and its hitsounds are a choice
        let (mut colors, mut sounds) = (st.cfg.map_colors, st.cfg.map_hitsounds);
        let c1 = th::tipped(ui, "The map's combo colors, slider border and slider body. Off: the skin's own.", |ui| th::switch_row(ui, "map_colors", "Map colors", &mut colors));
        let c2 = th::tipped(ui, "The hitsound files in the map's folder. Off: the skin's.", |ui| th::switch_row(ui, "map_hitsounds", "Map hitsound samples", &mut sounds));
        if c1 || c2 {
            st.cfg.map_colors = colors;
            st.cfg.map_hitsounds = sounds;
            st.request_reload(Reload::SameMap);
        }
        let mut vols = st.cfg.map_hit_volumes;
        if th::tipped(ui, "The volumes the map sets for its hitsounds, part by part. Off: every hitsound at full volume.", |ui| th::switch_row(ui, "map_hit_volumes", "Map volumes", &mut vols)) {
            st.cfg.map_hit_volumes = vols;
            out.mix = Some(st.mix());
        }
        let mut cursor = st.cfg.show_cursor;
        if th::switch_row(ui, "show_cursor", "Show the cursor", &mut cursor) {
            st.cfg.show_cursor = cursor;
            out.cursor_visible = Some(cursor);
        }
        th::subsection_header(ui, "Mods");
        let (row, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 30.0), Sense::hover());
        let gap = 6.0;
        let pw = (row.width() - 24.0 - gap * 2.0) / 3.0;
        let r_hr = Rect::from_min_size(Pos2::new(row.left() + 12.0, row.top()), Vec2::new(pw, 28.0));
        let r_hd = Rect::from_min_size(Pos2::new(r_hr.right() + gap, row.top()), Vec2::new(pw, 28.0));
        let r_rs = Rect::from_min_size(Pos2::new(r_hd.right() + gap, row.top()), Vec2::new(pw, 28.0));
        let mut diff_changed = false;
        if th::pill(ui, r_hr, "mod-hr", "HR", st.cfg.mod_hr, true, "Hard Rock: 1.3x CS, 1.4x AR (max 10), vertical flip") {
            st.cfg.mod_hr = !st.cfg.mod_hr;
            diff_changed = true;
        }
        if th::pill(ui, r_hd, "mod-hd", "HD", st.cfg.mod_hd, true, "Hidden: hides approach circles and fades hit circles out early") {
            st.cfg.mod_hd = !st.cfg.mod_hd;
            out.hidden = Some(st.cfg.mod_hd);
        }
        if th::pill(ui, r_rs, "mod-reset", "Reset", false, active, "Clear HR/HD and custom CS/AR overrides") {
            let need_diff = st.cfg.mod_hr || st.cfg.cs_override_on || st.cfg.ar_override_on;
            st.cfg.mod_hr = false;
            st.cfg.mod_hd = false;
            st.cfg.cs_override_on = false;
            st.cfg.ar_override_on = false;
            out.hidden = Some(false);
            if need_diff {
                diff_changed = true;
            }
        }
        ui.add_space(4.0);
        th::subsection_header(ui, "Difficulty");
        let mut cs_on = st.cfg.cs_override_on;
        if th::switch_row(ui, "cs_ov_on", "Custom circle size (CS)", &mut cs_on) {
            st.cfg.cs_override_on = cs_on;
            diff_changed = true;
        }
        let diff_dirty_id = ui.scope_id().with("diff-cfg-dirty");
        if st.cfg.cs_override_on {
            let mut v = st.cfg.cs_override;
            let txt = format!("CS {v:.1}");
            if th::value_slider_def(ui, "cs_ov", "Circle size", &txt, &mut v, (0.0, 10.0), (0.0, 10.0), 0.1, 1.0, Some(4.0)) {
                st.cfg.cs_override = (v * 10.0).round() / 10.0;
                ui.memory_mut(|m| m.data.insert_temp(diff_dirty_id, true));
                diff_changed = true;
            }
        }
        let mut ar_on = st.cfg.ar_override_on;
        if th::switch_row(ui, "ar_ov_on", "Custom approach rate (AR)", &mut ar_on) {
            st.cfg.ar_override_on = ar_on;
            diff_changed = true;
        }
        if st.cfg.ar_override_on {
            let mut v = st.cfg.ar_override;
            let txt = format!("AR {v:.1}");
            if th::value_slider_def(ui, "ar_ov", "Approach rate", &txt, &mut v, (0.0, 11.0), (0.0, 11.0), 0.1, 1.0, Some(9.0)) {
                st.cfg.ar_override = (v * 10.0).round() / 10.0;
                ui.memory_mut(|m| m.data.insert_temp(diff_dirty_id, true));
                diff_changed = true;
            }
        }
        if !ui.input(|i| i.pointer.any_down()) && ui.memory(|m| m.data.get_temp::<bool>(diff_dirty_id)).unwrap_or(false) {
            ui.memory_mut(|m| m.data.remove::<bool>(diff_dirty_id));
        }
        if diff_changed {
            out.difficulty = Some((st.cfg.cs_override_on.then_some(st.cfg.cs_override), st.cfg.ar_override_on.then_some(st.cfg.ar_override), st.cfg.mod_hr));
        }
        ui.add_space(4.0);
    });
    (resp.clicked() || resp.hovered(), w)
}
