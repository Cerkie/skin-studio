//! The tours: walks through the parts of the Followpoints half that are hard to work out alone, the Timing settings and the Motion
//! editor, one part at a time. They start from the guide and from the "?" by the Timing title and the Motion title. Each step lights
//! up one part of the window (the rest is dimmed, and stays usable: what is lit can be tried right away) and says what it does, in
//! a card next to it with Back / Next. The parts tell where they are with `anchor` as they are drawn; the tour uses where they were
//! in the frame before.
use egui::{Align2, Color32, CornerRadius, FontId, Id, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};

use crate::studio::{Studio, Tab};
use crate::theme::{self as th, pal::*, Kind};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Which {
    Timing,
    Motion,
}

struct Step {
    /// The part it is about (an `anchor` key).
    at: &'static str,
    title: &'static str,
    body: &'static str,
}

const TIMING: &[Step] = &[
    Step { at: "t-speed", title: "Speed and length", body: "Frame rate is how many pictures the animation has per second, it goes into skin.ini as AnimationFramerate.\nTotal duration stretches or squeezes the whole animation to that length.\nThe speed that comes to is shown next to it." },
    Step { at: "t-shift", title: "Time shift", body: "Moves the animation earlier or later without changing it.\nA positive number skips ahead into the animation.\nA negative number waits on the first frame for a bit.\n\"Make the time shift the base\" makes the change permanent and puts the shift back to 0." },
    Step { at: "t-fit", title: "Fit to the window", body: "Changes the speed so the animation fits exactly between Appear after and Disappear at." },
    Step { at: "t-window", title: "When it shows", body: "In game, the animation starts the moment the followpoint appears.\nAppear after is how long it stays invisible first.\nDisappear at is when it goes away (0 means it never does).\nFade in and Fade out make it show up and go away gently.\nBlank at the end adds empty time after the animation." },
    Step { at: "t-mode", title: "Shift or clamp", body: "This decides what happens to the animation during Appear after.\nShift: the animation waits, then plays from the beginning.\nClamp: the animation plays on its own schedule, and you only see the part between Appear after and Disappear at." },
    Step { at: "t-repeat", title: "Repeat", body: "Copies in a row shows several followpoints at once, each a little further along, so they follow each other in a line.\nPlay forward and back plays the animation, then plays it in reverse.\nPlay once stops it from looping while the followpoint is on screen." },
];

const MOTION: &[Step] = &[
    Step { at: "m-head", title: "The Motion editor", body: "This is where you decide how your followpoint moves, grows, fades and changes color.\nYou set how it looks at a few moments, called keyframes, and everything in between is filled in for you.\nCurves shows one setting at a time, Keyframes shows them all together.\n+ Key adds a keyframe at the current moment." },
    Step { at: "m-lanes", title: "What can change", body: "Everything about your followpoint that can change over time: where it is, its size, its angle, how see-through it is, its blur and its color.\nClick one to edit it.\nThe number next to it is its value at the current moment." },
    Step { at: "m-plot", title: "The graph", body: "Each dot is a keyframe.\nDrag a dot left or right to change when it happens, up or down to change its value.\nThe small pill between two dots sets how it gets from one to the next, steady or speeding up or slowing down. Click it to pick.\nScroll to zoom in and out." },
    Step { at: "m-strip", title: "The selected keyframe", body: "Type an exact time or value for the dot you picked, or delete it.\nTools has quick fixes for the whole line, like playing it backward, smoothing it or starting over." },
    Step { at: "m-card", title: "The animation", body: "Your followpoint at its real size, playing on its own.\nPause it, drag through it or slow it down to look closely." },
];

fn steps(w: Which) -> &'static [Step] {
    match w {
        Which::Timing => TIMING,
        Which::Motion => MOTION,
    }
}

fn key(name: &str) -> Id {
    Id::NULL.with(("tour-anchor", name))
}

/// Where a part of the window is this frame (in points), for the tours.
pub fn anchor(ctx: &egui::Context, name: &str, rect: Rect) {
    let frame = ctx.cumulative_frame_nr();
    ctx.data_mut(|d| d.insert_temp(key(name), (rect, frame)));
}

/// Where a part was drawn in the last frame or this one (a part that is not drawn any more, a folded editor say, is nowhere).
fn anchored(ctx: &egui::Context, name: &str) -> Option<Rect> {
    let now = ctx.cumulative_frame_nr();
    ctx.data(|d| d.get_temp::<(Rect, u64)>(key(name))).filter(|(_, f)| f + 1 >= now).map(|(r, _)| r)
}

fn scroll_key() -> Id {
    Id::NULL.with("tour-scroll-to")
}

/// The same for a part inside a scrolled page: when a step about it begins, the page scrolls it into view (once, so the page can
/// still be scrolled by hand).
pub fn anchor_scrolled(ui: &Ui, name: &str, rect: Rect) {
    anchor(ui.ctx(), name, rect);
    if ui.ctx().data(|d| d.get_temp::<String>(scroll_key())).as_deref() == Some(name) {
        ui.ctx().data_mut(|d| d.remove::<String>(scroll_key()));
        ui.scroll_to_rect(rect, Some(egui::Align::Center));
    }
}

/// A step begins: what it is about is scrolled into view.
fn begin(ctx: &egui::Context, w: Which, step: usize) {
    if let Some(s) = steps(w).get(step) {
        ctx.data_mut(|d| d.insert_temp(scroll_key(), s.at.to_string()));
    }
}

/// Starts a tour at its first step, opening what it is about (the Timing page, the Motion editor).
pub fn start(st: &mut Studio, w: Which) {
    st.tour = Some((w, 0));
    begin(&st.ctx, w, 0);
    match w {
        Which::Timing => {
            st.tab = Tab::Timing;
            st.search.clear();
            st.cfg.panel_open = true;
        }
        Which::Motion => {
            st.motion.open = true;
            st.cfg.dock_open = true;
            st.cfg.save();
        }
    }
}

/// Goes to a step of the tour being shown.
pub fn go(st: &mut Studio, step: usize) {
    if let Some((w, _)) = st.tour {
        st.tour = Some((w, step));
        begin(&st.ctx, w, step);
    }
}

/// A small round "?" that starts a tour.
pub fn help_button(ui: &mut Ui, r: Rect, st: &mut Studio, w: Which, tip: &str) {
    let resp = ui.interact(r, ui.scope_id().with(("tour-help", w as u8)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(tip);
    let h = th::ease(ui, resp.id.with("h"), resp.hovered());
    let col = th::lerp_c(LIGHT3, CONTENT1, h);
    ui.painter().circle_filled(r.center(), r.width() * 0.5, Color32::from_white_alpha((10.0 + h * 20.0) as u8));
    ui.painter().circle_stroke(r.center(), r.width() * 0.5 - 0.75, Stroke::new(1.5, col));
    ui.painter().text(r.center() + Vec2::new(0.0, 0.5), Align2::CENTER_CENTER, "?", FontId::new(r.height() * 0.62, th::semibold()), col);
    if resp.clicked() {
        start(st, w);
    }
}

/// The tour, over everything while it runs.
pub fn draw(root: &mut Ui, st: &mut Studio) {
    let Some((which, step)) = st.tour else { return };
    let list = steps(which);
    let Some(s) = list.get(step) else {
        st.tour = None;
        return;
    };
    let ctx = root.ctx().clone();
    let screen = ctx.content_rect();
    // (a little larger than the part, but inside the window, so its ring shows all the way around)
    let target = anchored(&ctx, s.at).filter(|r| r.width() > 1.0 && screen.intersects(*r)).map(|r| r.expand(4.0).intersect(screen.shrink(3.0)));
    // the window dimmed around the lit part (painted only: what is under it can still be used); the card is over it
    let dim = ctx.layer_painter(egui::LayerId::new(egui::Order::Middle, Id::NULL.with("tour-dim")));
    let shade = Color32::from_black_alpha(150);
    match target {
        Some(t) => {
            for r in [
                Rect::from_min_max(screen.min, Pos2::new(screen.right(), t.top())),
                Rect::from_min_max(Pos2::new(screen.left(), t.bottom()), screen.max),
                Rect::from_min_max(Pos2::new(screen.left(), t.top()), Pos2::new(t.left(), t.bottom())),
                Rect::from_min_max(Pos2::new(t.right(), t.top()), Pos2::new(screen.right(), t.bottom())),
            ] {
                if r.is_positive() {
                    dim.rect_filled(r, 0.0, shade);
                }
            }
            dim.rect_stroke(t, CornerRadius::same(8), Stroke::new(2.0, HIGHLIGHT1), StrokeKind::Outside);
        }
        None => {
            dim.rect_filled(screen, 0.0, shade);
        }
    }

    // the card: beside the lit part where there is room (a narrow part: right, under, over, left; a wide one: under, over, right,
    // left), else in the middle
    let cw = 340.0f32.min(screen.width() - 32.0);
    // (how tall the card was the frame before; a first guess before that)
    let card_key = Id::NULL.with("tour-card-h");
    let ch = ctx.data(|d| d.get_temp::<f32>(card_key)).unwrap_or(230.0);
    let gap = 14.0;
    let middle = Pos2::new(screen.center().x - cw * 0.5, screen.center().y - ch * 0.5);
    let place = |t: Rect| -> Pos2 {
        let x = (t.center().x - cw * 0.5).clamp(screen.left() + 16.0, screen.right() - 16.0 - cw);
        let y = (t.top()).clamp(screen.top() + 16.0, screen.bottom() - 16.0 - ch);
        let right = (t.right() + gap + cw < screen.right() - 8.0).then(|| Pos2::new(t.right() + gap, y));
        let under = (t.bottom() + gap + ch < screen.bottom() - 8.0).then(|| Pos2::new(x, t.bottom() + gap));
        let over = (t.top() - gap - ch > screen.top() + 8.0).then(|| Pos2::new(x, t.top() - gap - ch));
        let left = (t.left() - gap - cw > screen.left() + 8.0).then(|| Pos2::new(t.left() - gap - cw, y));
        let order = if t.width() < 520.0 { [right, under, over, left] } else { [under, over, right, left] };
        order.into_iter().flatten().next().unwrap_or(middle)
    };
    let pos = target.map(place).unwrap_or(middle);
    let (mut back, mut next, mut quit) = (false, false, false);
    let last = step + 1 == list.len();
    let card = egui::Area::new(Id::NULL.with("tour-card")).order(egui::Order::Foreground).fixed_pos(pos).show(&ctx, |ui| {
        egui::Frame::new().fill(BACKGROUND4).stroke(Stroke::new(1.0, Color32::from_white_alpha(30))).corner_radius(CornerRadius::same(12)).inner_margin(egui::Margin::same(18)).show(ui, |ui| {
            ui.set_width(cw - 36.0);
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let (head, _) = ui.allocate_exact_size(Vec2::new(cw - 36.0, 18.0), Sense::hover());
            let name = match which {
                Which::Timing => "Timing",
                Which::Motion => "Motion",
            };
            ui.painter().text(head.left_center(), Align2::LEFT_CENTER, format!("{name}  ·  {} of {}", step + 1, list.len()), FontId::new(12.5, th::semibold()), LIGHT3);
            // the steps as dots
            for k in 0..list.len() {
                let c = Pos2::new(head.right() - (list.len() - 1 - k) as f32 * 12.0 - 4.0, head.center().y);
                ui.painter().circle_filled(c, 3.0, if k == step { HIGHLIGHT1 } else { Color32::from_white_alpha(40) });
            }
            ui.add_space(6.0);
            ui.label(th::text(s.title, 18.0, CONTENT1).family(th::semibold()));
            ui.add_space(6.0);
            // one idea per line, with a little room between them so a wrapped line does not run into the next
            ui.scope(|ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                for line in s.body.lines() {
                    ui.add(egui::Label::new(th::text(line, 14.0, CONTENT2)).wrap());
                }
            });
            ui.add_space(14.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                back = step > 0 && th::button_fixed(ui, 80.0, "Back", Kind::Dark, true).clicked();
                next = th::button_fixed(ui, 92.0, if last { "Done" } else { "Next" }, Kind::Purple, true).clicked();
                if !last {
                    quit = th::button_fixed(ui, 92.0, "End tour", Kind::Ghost, true).clicked();
                }
            });
        });
    });
    ctx.data_mut(|d| d.insert_temp(card_key, card.response.rect.height()));
    // (Enter and Escape belong to a text box that is being typed in, or a list that is open)
    let typing = ctx.memory(|m| m.focused().is_some()) || egui::Popup::is_any_open(&ctx);
    let (enter, escape) = if typing { (false, false) } else { ctx.input_mut(|i| (i.consume_key(egui::Modifiers::NONE, egui::Key::Enter), i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))) };
    if quit || escape || ((next || enter) && last) {
        st.tour = None;
    } else if next || enter {
        st.tour = Some((which, step + 1));
        begin(&ctx, which, step + 1);
    } else if back {
        st.tour = Some((which, step - 1));
        begin(&ctx, which, step - 1);
    }
    if st.tour.is_some() {
        ctx.request_repaint();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every step is about a part the window really draws once its tour has opened what it is about (a renamed or lost `anchor`
    /// would leave a step with nothing lit).
    #[test]
    fn every_step_lights_a_part_of_the_window() {
        for w in [Which::Timing, Which::Motion] {
            let ctx = egui::Context::default();
            crate::theme::install(&ctx);
            let mut st = Studio::new(ctx.clone());
            st.cfg.welcomed = true;
            // (the animation preview in the editor needs frames, which a worker makes in the app)
            st.frames = engine::gen::build_frames(&engine::settings::Settings::from_json(&st.settings), 1, &Default::default());
            start(&mut st, w);
            let _ = crate::audit::frame(&ctx, &mut st, Vec2::new(1600.0, 940.0), &crate::audit::session());
            for s in steps(w) {
                let r = anchored(&ctx, s.at);
                assert!(r.is_some_and(|r| r.width() > 10.0 && r.height() > 10.0), "{w:?} {}: {r:?}", s.at);
            }
        }
    }
}
