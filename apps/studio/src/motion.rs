//! The motion editor: a dock under the view with a curve editor and a keyframes view with every property of the animation.
//!
//! Everything is on the keyboard and the mouse at once:
//!   - click a key to select it, shift-click to add to the selection, drag on empty space to box-select;
//!   - drag a key to move it (every selected key moves with it); shift locks the drag to one axis, alt turns time snapping off,
//!     ctrl snaps values to the grid;
//!   - double-click empty space to add a key on the curve, click the pill in the middle of a segment to pick its easing;
//!   - click or drag the ruler to scrub the animation card; wheel zooms time, shift+wheel zooms values, middle-drag pans;
//!   - Delete, Ctrl+A, Ctrl+C / Ctrl+V, K (key at the playhead), arrows to nudge, Space to play, F to fit, Ctrl+Z / Ctrl+Y.
use egui::{Align2, Color32, CornerRadius, FontFamily, FontId, Key, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui, Vec2};
use engine::keys;
use engine::settings::Settings;

use crate::state::PROPS;
use crate::studio::Studio;
use crate::theme::pal::*;

mod editor;
mod edit;
mod input;
mod plot;

pub use editor::*;
pub use edit::*;
use input::*;
use plot::*;

#[cfg(test)]
mod tests;

/// The lanes of the editor: the properties of the animation, and the colour of its tint.
const LANES: [(&str, &str); 8] = [PROPS[0], PROPS[1], PROPS[2], PROPS[3], PROPS[4], PROPS[5], PROPS[6], ("color", "Color")];
const COLOR_LANE: usize = 7;

/// A colour as the number the editor keeps in a key's value (red, green and blue in one).
fn pack_rgb(c: [u8; 3]) -> f64 {
    ((c[0] as u32) << 16 | (c[1] as u32) << 8 | c[2] as u32) as f64
}

fn unpack_rgb(v: f64) -> [u8; 3] {
    let n = v.max(0.0) as u32;
    [(n >> 16) as u8, (n >> 8) as u8, n as u8]
}

fn hex_of(c: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

/// A key's value as it is shown and typed: a number, or a colour's hex code.
fn value_text(pid: &str, v: f64) -> String {
    if pid == "color" { hex_of(unpack_rgb(v)) } else { nice(v as f32) }
}

fn edit_lane_key(settings: &mut Settings, pid: &str, idx: usize, field: i32, text: &str) {
    if pid == "color" {
        crate::state::edit_color(settings, idx, field, text);
    } else {
        crate::state::edit_key(settings, pid, idx, field, text);
    }
}

const PROP_COLORS: [Color32; 8] = [
    Color32::from_rgb(0x8c, 0x66, 0xff),
    Color32::from_rgb(0xff, 0x66, 0xab),
    Color32::from_rgb(0x66, 0xcc, 0xff),
    Color32::from_rgb(0x66, 0xff, 0xd8),
    Color32::from_rgb(0xff, 0xc8, 0x66),
    Color32::from_rgb(0xb8, 0xff, 0x66),
    Color32::from_rgb(0xff, 0x8a, 0x66),
    Color32::from_rgb(0xff, 0xd0, 0xe8),
];

/// One keyframe as the editor handles it: a time in ms (`None` = the end of the animation), a value and the easing of the step to the next key.
#[derive(Clone, Debug, PartialEq)]
pub struct EKey {
    pub t: Option<f64>,
    pub v: f64,
    pub e: String,
}

impl EKey {
    fn of<V>(k: &keys::Key<V>, v: f64) -> EKey {
        EKey { t: match k.t { keys::KeyTime::Ms(t) => Some(t as f64), keys::KeyTime::End => None }, v, e: k.ease.clone() }
    }
    fn time(&self) -> keys::KeyTime {
        self.t.map_or(keys::KeyTime::End, |t| keys::KeyTime::Ms(t as f32))
    }
    fn at(&self, total: f32) -> f32 {
        self.t.map(|t| t as f32).unwrap_or(total)
    }
}

/// The keys of a lane; the colour lane's values are its colours (`pack_rgb`).
fn read(settings: &Settings, pid: &str) -> Vec<EKey> {
    if pid == "color" {
        return settings.color_keys.iter().map(|k| EKey::of(k, pack_rgb(k.v.map(|c| c.round().clamp(0.0, 255.0) as u8)))).collect();
    }
    settings.prop(pid).iter().map(|k| EKey::of(k, k.v as f64)).collect()
}

fn write(settings: &mut Settings, pid: &str, keys: &[EKey]) {
    if pid == "color" {
        settings.color_keys = keys.iter().map(|k| keys::Key { t: k.time(), v: unpack_rgb(k.v).map(|c| c as f32), ease: k.e.clone() }).collect();
        // a colour that is edited is meant to be seen
        settings.color_on = true;
        return;
    }
    let i = engine::settings::PROPS.iter().position(|p| *p == pid).expect("known property");
    settings.props[i] = keys.iter().map(|k| keys::Key { t: k.time(), v: ((k.v * 1000.0).round() / 1000.0) as f32, ease: k.e.clone() }).collect();
}

fn sort(keys: &mut [EKey]) {
    keys.sort_by(|a, b| a.t.unwrap_or(f64::MAX).partial_cmp(&b.t.unwrap_or(f64::MAX)).unwrap_or(std::cmp::Ordering::Equal));
}

struct Drag {
    /// The keys of every property that is being dragged, as they were when the drag began.
    orig: Vec<(usize, Vec<EKey>)>,
    start: Pos2,
    moved: bool,
    last_delta: (f32, f64),
}

/// What the dock remembers between frames.
pub struct MotionState {
    pub prop: usize,
    pub curves: bool,
    /// Whether the dock is open (it starts open) and how tall it is.
    pub open: bool,
    pub height: f32,
    /// Where a scrub put the playhead: (the card's position, the exact time asked for), so the tag shows 75 ms and not the 77 ms
    /// of the nearest frame, for as long as the card stays on that frame.
    pinned: Option<(f32, f32)>,
    /// Snap resolution in ms for keys and the playhead, 0 = off.
    pub snap_ms: f32,
    /// The last motion time the card showed (kept while it shows the blank part of its loop).
    last_tau: f32,
    /// Selected keys as (property, index).
    pub sel: Vec<(usize, usize)>,
    /// The visible stretch of time, `None` = all of it.
    view: Option<(f32, f32)>,
    /// A value range chosen by zooming, `None` = fitted to the curve.
    vrange: Option<(f32, f32)>,
    undo: Vec<Settings>,
    redo: Vec<Settings>,
    last_snap: Option<std::time::Instant>,
    clip: Vec<EKey>,
    drag: Option<Drag>,
    boxsel: Option<Pos2>,
    scrub_resume: Option<bool>,
}

impl Default for MotionState {
    fn default() -> Self {
        MotionState { prop: 0, curves: true, open: true, height: 360.0, pinned: None, snap_ms: 10.0, last_tau: 0.0, sel: vec![], view: None, vrange: None, undo: vec![], redo: vec![], last_snap: None, clip: vec![], drag: None, boxsel: None, scrub_resume: None }
    }
}

impl MotionState {
    pub fn from_config(c: &(bool, f32)) -> MotionState {
        MotionState { open: c.0, height: c.1, ..Default::default() }
    }

    pub fn is_dragging(&self) -> bool {
        self.drag.is_some()
    }

    pub(crate) fn clear_history(&mut self) {
        self.undo.clear();
        self.redo.clear();
        self.last_snap = None;
    }

    pub(crate) fn remember(&mut self, settings: &Settings) {
        self.last_snap = None;
        let snap = snapshot(settings);
        if self.undo.last() != Some(&snap) {
            self.undo.push(snap);
            if self.undo.len() > 120 {
                self.undo.remove(0);
            }
        }
        self.redo.clear();
    }

    /// Like `remember`, but coalesces rapid continuous edits (slider/colour drags) within 600 ms into one undo step.
    pub(crate) fn remember_coalesced(&mut self, settings: &Settings) {
        let now = std::time::Instant::now();
        let fresh = self.last_snap.is_none_or(|t| now.duration_since(t).as_millis() > 600);
        self.last_snap = Some(now);
        if fresh {
            let snap = snapshot(settings);
            if self.undo.last() != Some(&snap) {
                self.undo.push(snap);
                if self.undo.len() > 120 {
                    self.undo.remove(0);
                }
            }
        }
        self.redo.clear();
    }
    pub fn selected_in(&self, p: usize) -> Vec<usize> {
        let mut v: Vec<usize> = self.sel.iter().filter(|s| s.0 == p).map(|s| s.1).collect();
        v.sort();
        v
    }
}

fn nice(v: f32) -> String {
    let s = format!("{:.3}", v);
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// A round step at least `min` big: 1, 2, 2.5 or 5 times a power of ten.
fn nice_step(min: f32) -> f32 {
    let min = min.max(1e-6);
    let p = 10f32.powf(min.log10().floor());
    for m in [1.0, 2.0, 2.5, 5.0, 10.0] {
        if p * m >= min {
            return p * m;
        }
    }
    p * 10.0
}

fn font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

fn val_at(st: &Studio, pid: &str, tau: f32) -> f32 {
    if pid == "color" {
        return 0.0;
    }
    let parsed = &st.settings;
    keys::eval(parsed.prop(pid), tau, parsed.design_length())
}

/// The motion time the animation card is showing, `None` while it shows the blank part of its loop.
pub fn playhead(st: &Studio) -> Option<f32> {
    if let Some((pos, t)) = st.motion.pinned {
        if (st.anim.pos - pos).abs() < 1e-3 {
            return Some(t);
        }
    }
    let idx = (st.anim.pos * st.fps / 1000.0).max(0.0) as usize;
    engine::gen::frame_tau(&st.settings.clone(), idx)
}

/// Put the animation card on the frame that shows motion time `tau`.
fn seek_tau(st: &mut Studio, tau: f32) {
    let s = &st.settings;
    let count = if st.frames.is_empty() { ((s.lead + s.real_length() + s.tail) * s.fps / 1000.0) as usize + 2 } else { st.frames.len() };
    let mut best: Option<(usize, f32)> = None;
    for i in 0..count {
        if let Some(t) = engine::gen::frame_tau(s, i) {
            let d = (t - tau).abs();
            if best.is_none_or(|b| d < b.1) {
                best = Some((i, d));
            }
        }
    }
    if let Some((i, _)) = best {
        st.anim.pos = (i as f32 + 0.5) * 1000.0 / st.fps.max(1.0);
    }
}

fn snapped(st: &Studio, t: f32) -> f32 {
    let r = st.motion.snap_ms;
    if r > 0.0 { (t / r).round() * r } else { t }
}

/// The thumbnail of an easing: its curve in a small box.
pub fn ease_thumb(p: &egui::Painter, r: Rect, name: &str, col: Color32) {
    let pts: Vec<Pos2> = (0..=24).map(|i| {
        let u = i as f32 / 24.0;
        Pos2::new(r.left() + u * r.width(), r.bottom() - keys::ease(name, u).clamp(-0.4, 1.4) * r.height())
    }).collect();
    p.add(Shape::line(pts, Stroke::new(1.6, col)));
}

/// A grid of easings to choose from; returns the name that was clicked.
pub fn ease_picker(ui: &mut Ui, current: &str) -> Option<String> {
    let mut picked = None;
    let names = engine::presets::easings();
    let cols = 4;
    ui.set_min_width(4.0 * 74.0 + 10.0);
    egui::Grid::new("ease_grid").spacing(Vec2::new(6.0, 6.0)).show(ui, |ui| {
        for (i, name) in names.iter().enumerate() {
            let (r, resp) = ui.allocate_exact_size(Vec2::new(68.0, 64.0), Sense::click());
            let on = name == current;
            ui.painter().rect_filled(r, CornerRadius::same(6), if resp.hovered() { DARK3 } else { BACKGROUND5 });
            if on {
                ui.painter().rect_stroke(r, CornerRadius::same(6), Stroke::new(1.5, HIGHLIGHT1), StrokeKind::Inside);
            }
            let plot = Rect::from_min_max(r.min + Vec2::new(10.0, 10.0), Pos2::new(r.right() - 10.0, r.bottom() - 24.0));
            ui.painter().rect_stroke(plot, CornerRadius::ZERO, Stroke::new(1.0, Color32::from_white_alpha(12)), StrokeKind::Inside);
            ease_thumb(ui.painter(), plot, name, if on { HIGHLIGHT1 } else { CONTENT1 });
            ui.painter().text(Pos2::new(r.center().x, r.bottom() - 11.0), Align2::CENTER_CENTER, name, font(10.5), if on { HIGHLIGHT1 } else { LIGHT1 });
            if resp.clicked() {
                picked = Some(name.clone());
                ui.close();
            }
            if (i + 1) % cols == 0 {
                ui.end_row();
            }
        }
    });
    picked
}

struct Ctx<'a> {
    st: &'a mut Studio,
    plot: Rect,
    total: f32,
    t0: f32,
    t1: f32,
    snap_step: f32,
}

impl Ctx<'_> {
    fn to_x(&self, t: f32) -> f32 {
        self.plot.left() + (t - self.t0) / (self.t1 - self.t0) * self.plot.width()
    }
    fn from_x(&self, x: f32) -> f32 {
        self.t0 + (x - self.plot.left()) / self.plot.width() * (self.t1 - self.t0)
    }
}
