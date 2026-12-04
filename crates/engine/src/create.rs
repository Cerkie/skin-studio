//! Procedural SDF osu! skin element creator: resolution-independent 32-bit premultiplied float layer composer.
//! Renders crisp analytical shapes, text, pictures, gradients, strokes, inner/outer glows, and blend modes in parallel with rayon,
//! producing `@2x` assets and zero-ringing area-averaged `1x` pairs with zero banding by construction.
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};

use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::img::Img;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ElementKind {
    HitCircle,
    HitCircleOverlay,
    ApproachCircle,
    SliderStartCircle,
    SliderEndCircle,
    ReverseArrow,
    SliderTick,
    SliderBall,
    SliderFollowCircle,
    FollowPoint,
    Lighting,
    /// `default-0` to `default-9`.
    Number(u8),
    /// `hit0`, `hit50`, `hit100` and `hit300`.
    Judgement(u16),
    Cursor,
    CursorMiddle,
    CursorTrail,
    Star2,
    SpinnerCircle,
    SpinnerApproachCircle,
    SpinnerTop,
    SpinnerMiddle,
    SpinnerMiddle2,
    SpinnerBottom,
    SpinnerGlow,
    Custom,
}

impl ElementKind {
    /// The templates, in the order of the menu (`Number` stands for all ten: the digit is picked after).
    pub const ALL: [ElementKind; 28] = [
        ElementKind::HitCircle,
        ElementKind::HitCircleOverlay,
        ElementKind::ApproachCircle,
        ElementKind::SliderStartCircle,
        ElementKind::SliderEndCircle,
        ElementKind::ReverseArrow,
        ElementKind::SliderTick,
        ElementKind::SliderBall,
        ElementKind::SliderFollowCircle,
        ElementKind::FollowPoint,
        ElementKind::Lighting,
        ElementKind::Number(1),
        ElementKind::Judgement(300),
        ElementKind::Judgement(100),
        ElementKind::Judgement(50),
        ElementKind::Judgement(0),
        ElementKind::Cursor,
        ElementKind::CursorMiddle,
        ElementKind::CursorTrail,
        ElementKind::Star2,
        ElementKind::SpinnerTop,
        ElementKind::SpinnerMiddle,
        ElementKind::SpinnerMiddle2,
        ElementKind::SpinnerBottom,
        ElementKind::SpinnerGlow,
        ElementKind::SpinnerApproachCircle,
        ElementKind::SpinnerCircle,
        ElementKind::Custom,
    ];

    pub fn label(self) -> String {
        match self {
            ElementKind::HitCircle => "Hit circle".into(),
            ElementKind::HitCircleOverlay => "Hit circle overlay".into(),
            ElementKind::ApproachCircle => "Approach circle".into(),
            ElementKind::SliderStartCircle => "Slider start circle".into(),
            ElementKind::SliderEndCircle => "Slider end circle".into(),
            ElementKind::ReverseArrow => "Reverse arrow".into(),
            ElementKind::SliderTick => "Slider tick".into(),
            ElementKind::SliderBall => "Slider ball".into(),
            ElementKind::SliderFollowCircle => "Slider follow circle".into(),
            ElementKind::FollowPoint => "Follow point".into(),
            ElementKind::Lighting => "Hit lighting".into(),
            ElementKind::Number(_) => "Combo number".into(),
            ElementKind::Judgement(0) => "Judgement: miss".into(),
            ElementKind::Judgement(v) => format!("Judgement: {v}"),
            ElementKind::Cursor => "Cursor".into(),
            ElementKind::CursorMiddle => "Cursor middle".into(),
            ElementKind::CursorTrail => "Cursor trail".into(),
            ElementKind::Star2 => "Star (particles)".into(),
            ElementKind::SpinnerCircle => "Spinner circle (old style)".into(),
            ElementKind::SpinnerApproachCircle => "Spinner approach circle".into(),
            ElementKind::SpinnerTop => "Spinner top".into(),
            ElementKind::SpinnerMiddle => "Spinner middle".into(),
            ElementKind::SpinnerMiddle2 => "Spinner middle 2".into(),
            ElementKind::SpinnerBottom => "Spinner bottom".into(),
            ElementKind::SpinnerGlow => "Spinner glow".into(),
            ElementKind::Custom => "Custom element".into(),
        }
    }

    /// Default base filename (without `@2x.png` / `.png`).
    pub fn file_stem(self) -> String {
        match self {
            ElementKind::HitCircle => "hitcircle".into(),
            ElementKind::HitCircleOverlay => "hitcircleoverlay".into(),
            ElementKind::ApproachCircle => "approachcircle".into(),
            ElementKind::SliderStartCircle => "sliderstartcircle".into(),
            ElementKind::SliderEndCircle => "sliderendcircle".into(),
            ElementKind::ReverseArrow => "reversearrow".into(),
            ElementKind::SliderTick => "sliderscorepoint".into(),
            ElementKind::SliderBall => "sliderb0".into(),
            ElementKind::SliderFollowCircle => "sliderfollowcircle".into(),
            ElementKind::FollowPoint => "followpoint".into(),
            ElementKind::Lighting => "lighting".into(),
            ElementKind::Number(d) => format!("default-{}", d.min(9)),
            ElementKind::Judgement(v) => format!("hit{v}"),
            ElementKind::Cursor => "cursor".into(),
            ElementKind::CursorMiddle => "cursormiddle".into(),
            ElementKind::CursorTrail => "cursortrail".into(),
            ElementKind::Star2 => "star2".into(),
            ElementKind::SpinnerCircle => "spinner-circle".into(),
            ElementKind::SpinnerApproachCircle => "spinner-approachcircle".into(),
            ElementKind::SpinnerTop => "spinner-top".into(),
            ElementKind::SpinnerMiddle => "spinner-middle".into(),
            ElementKind::SpinnerMiddle2 => "spinner-middle2".into(),
            ElementKind::SpinnerBottom => "spinner-bottom".into(),
            ElementKind::SpinnerGlow => "spinner-glow".into(),
            ElementKind::Custom => "custom-element".into(),
        }
    }

    /// Canonical `@2x` canvas dimensions in pixels (2× the osu! wiki's suggested SD size).
    pub fn default_size_2x(self) -> (usize, usize) {
        match self {
            // 128x128 SD (118x118 circle inside) -> 256x256 @2x (236x236 circle inside)
            ElementKind::HitCircle | ElementKind::HitCircleOverlay | ElementKind::ReverseArrow | ElementKind::SliderStartCircle | ElementKind::SliderEndCircle => (256, 256),
            // 126x126 SD -> 252x252 @2x
            ElementKind::ApproachCircle => (252, 252),
            // 118x118 SD -> 236x236 @2x
            ElementKind::SliderBall => (236, 236),
            // 256x256 SD -> 512x512 @2x
            ElementKind::SliderFollowCircle => (512, 512),
            // 16x16 SD -> 32x32 @2x
            ElementKind::SliderTick => (32, 32),
            ElementKind::FollowPoint => (128, 128),
            ElementKind::Lighting => (256, 256),
            ElementKind::Number(_) => (96, 128),
            ElementKind::Judgement(_) => (256, 160),
            // Standard osu! cursor sizes @2x (64 / 16 / 32 SD)
            ElementKind::Cursor => (128, 128),
            ElementKind::CursorMiddle => (32, 32),
            ElementKind::CursorTrail => (64, 64),
            ElementKind::Star2 => (64, 64),
            ElementKind::SpinnerCircle | ElementKind::SpinnerApproachCircle | ElementKind::SpinnerTop | ElementKind::SpinnerMiddle | ElementKind::SpinnerMiddle2 | ElementKind::SpinnerBottom | ElementKind::SpinnerGlow => (1024, 1024),
            ElementKind::Custom => (256, 256),
        }
    }

    /// Whether osu! always multiplies this element by the combo color in game (the slider ball is too, when skin.ini allows it).
    pub fn is_combo_tinted(self) -> bool {
        matches!(self, ElementKind::HitCircle | ElementKind::ApproachCircle | ElementKind::SliderStartCircle | ElementKind::SliderEndCircle | ElementKind::Lighting)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BlendMode {
    Normal,
    Add,
    Screen,
    Multiply,
    /// Cuts this layer's shape out of the layers below.
    Erase,
    /// Keeps the layers below only inside this layer's shape.
    Intersect,
}

impl BlendMode {
    pub const ALL: [BlendMode; 6] = [BlendMode::Normal, BlendMode::Add, BlendMode::Screen, BlendMode::Multiply, BlendMode::Erase, BlendMode::Intersect];
    pub fn name(self) -> &'static str {
        match self {
            BlendMode::Normal => "Normal",
            BlendMode::Add => "Additive",
            BlendMode::Screen => "Screen",
            BlendMode::Multiply => "Multiply",
            BlendMode::Erase => "Cut out of the layers below",
            BlendMode::Intersect => "Keep the layers below only inside",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum StrokeAlign {
    Inside,
    Center,
    Outside,
}

impl StrokeAlign {
    pub const ALL: [StrokeAlign; 3] = [StrokeAlign::Inside, StrokeAlign::Center, StrokeAlign::Outside];
    pub fn name(self) -> &'static str {
        match self {
            StrokeAlign::Inside => "Inside",
            StrokeAlign::Center => "Center",
            StrokeAlign::Outside => "Outside",
        }
    }
}

/// The font of a text layer.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TextFont {
    /// Inter SemiBold (bundled).
    Inter,
    /// Rounded heavy digits (Baloo 2, bundled; digits only, the rest falls back to Inter).
    RoundDigits,
    /// A .ttf or .otf file.
    File(String),
}

impl TextFont {
    pub fn name(&self) -> &'static str {
        match self {
            TextFont::Inter => "Inter",
            TextFont::RoundDigits => "Rounded digits",
            TextFont::File(_) => "Font file",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Shape {
    Disc { radius: f32 },
    Ring { radius: f32, thickness: f32 },
    /// Part of a ring: from `start` degrees (0 = right, clockwise) over `sweep` degrees, with round ends.
    Arc { radius: f32, thickness: f32, start: f32, sweep: f32 },
    RoundedRect { width: f32, height: f32, corner: f32 },
    Polygon { sides: u8, radius: f32, corner: f32 },
    Star { points: u8, outer: f32, inner: f32 },
    Chevron { size: f32, thickness: f32, spread: f32 },
    Crosshair { length: f32, thickness: f32, gap: f32 },
    /// Text, centered, `size` pixels tall (the font's em).
    Text { text: String, size: f32, font: TextFont },
    /// A PNG, centered, scaled by `scale`; its own alpha is the shape (stroke and glow follow its outline).
    Image { path: String, scale: f32 },
}

impl Shape {
    pub fn kind_name(&self) -> &'static str {
        match self {
            Shape::Disc { .. } => "Disc",
            Shape::Ring { .. } => "Ring",
            Shape::Arc { .. } => "Arc",
            Shape::RoundedRect { .. } => "Rounded rect",
            Shape::Polygon { .. } => "Polygon",
            Shape::Star { .. } => "Star",
            Shape::Chevron { .. } => "Chevron",
            Shape::Crosshair { .. } => "Crosshair",
            Shape::Text { .. } => "Text",
            Shape::Image { .. } => "Picture",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum FillStyle {
    /// (Documents saved with a separate fill alpha load without it: the layer's opacity does that.)
    Solid { color: [f32; 3] },
    Radial { inner: [f32; 3], inner_a: f32, outer: [f32; 3], outer_a: f32, power: f32 },
    Linear { top: [f32; 3], top_a: f32, bottom: [f32; 3], bottom_a: f32, angle: f32 },
}

impl FillStyle {
    pub fn kind_index(self) -> usize {
        match self {
            FillStyle::Solid { .. } => 0,
            FillStyle::Radial { .. } => 1,
            FillStyle::Linear { .. } => 2,
        }
    }
    pub fn kind_name(self) -> &'static str {
        match self {
            FillStyle::Solid { .. } => "Solid",
            FillStyle::Radial { .. } => "Radial gradient",
            FillStyle::Linear { .. } => "Linear gradient",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct StrokeStyle {
    pub enabled: bool,
    pub width: f32,
    pub color: [f32; 3],
    pub opacity: f32,
    pub align: StrokeAlign,
}

impl Default for StrokeStyle {
    fn default() -> Self {
        StrokeStyle { enabled: false, width: 4.0, color: [1.0, 1.0, 1.0], opacity: 1.0, align: StrokeAlign::Inside }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct GlowStyle {
    pub enabled: bool,
    pub radius: f32,
    pub color: [f32; 3],
    pub intensity: f32,
    pub inner: bool,
}

impl Default for GlowStyle {
    fn default() -> Self {
        GlowStyle { enabled: false, radius: 18.0, color: [1.0, 1.0, 1.0], intensity: 0.6, inner: false }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Layer {
    pub name: String,
    pub visible: bool,
    pub opacity: f32,
    pub blend: BlendMode,
    pub offset: [f32; 2],
    pub rotation: f32,
    pub feather: f32,
    pub shape: Shape,
    pub fill: FillStyle,
    pub stroke: StrokeStyle,
    pub glow: GlowStyle,
}

impl Layer {
    pub fn new(name: &str, shape: Shape) -> Self {
        Layer {
            name: name.to_string(),
            visible: true,
            opacity: 1.0,
            blend: BlendMode::Normal,
            offset: [0.0, 0.0],
            rotation: 0.0,
            feather: 0.0,
            shape,
            fill: FillStyle::Solid { color: [1.0, 1.0, 1.0] },
            stroke: StrokeStyle::default(),
            glow: GlowStyle::default(),
        }
    }

    fn solid(name: &str, shape: Shape, color: [f32; 3]) -> Self {
        Layer { fill: FillStyle::Solid { color }, ..Layer::new(name, shape) }
    }

    fn glowing(self, radius: f32, intensity: f32) -> Self {
        Layer { glow: GlowStyle { enabled: true, radius, color: [1.0, 1.0, 1.0], intensity, inner: false }, ..self }
    }

    fn outlined(self, width: f32, color: [f32; 3]) -> Self {
        Layer { stroke: StrokeStyle { enabled: true, width, color, opacity: 1.0, align: StrokeAlign::Outside }, ..self }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ElementDoc {
    pub kind: ElementKind,
    pub name: String,
    pub width: usize,
    pub height: usize,
    pub layers: Vec<Layer>,
}

const WHITE: [f32; 3] = [1.0, 1.0, 1.0];
const INK: [f32; 3] = [0.10, 0.09, 0.14];

fn text(t: &str, size: f32, font: TextFont) -> Shape {
    Shape::Text { text: t.into(), size, font }
}

impl ElementDoc {
    /// Build a polished, osu!-ready starter template for `kind`.
    pub fn template(kind: ElementKind) -> Self {
        let (width, height) = kind.default_size_2x();
        let name = kind.file_stem();
        let circle = || {
            vec![
                Layer {
                    fill: FillStyle::Radial { inner: [0.92, 0.92, 0.92], inner_a: 0.94, outer: [0.58, 0.58, 0.58], outer_a: 0.88, power: 1.4 },
                    glow: GlowStyle { enabled: true, radius: 16.0, color: WHITE, intensity: 0.35, inner: true },
                    ..Layer::new("Body fill", Shape::Disc { radius: 118.0 })
                },
                Layer { opacity: 0.85, ..Layer::solid("Inner ring", Shape::Ring { radius: 113.0, thickness: 10.0 }, WHITE) },
            ]
        };
        let layers = match kind {
            // Official osu! hitcircle: 118 px circle inside 128 px SD canvas = 236 px diameter (118 px radius) inside 256 px @2x canvas.
            ElementKind::HitCircle | ElementKind::SliderStartCircle => circle(),
            ElementKind::SliderEndCircle => {
                let mut l = circle();
                l[0].opacity = 0.8;
                l
            }
            // Official osu! hitcircleoverlay: outer edge at 118 px radius (236 px diameter) inside 256 px @2x canvas.
            ElementKind::HitCircleOverlay => vec![
                Layer {
                    blend: BlendMode::Add,
                    opacity: 0.45,
                    ..Layer::solid("Outer glow", Shape::Ring { radius: 113.0, thickness: 6.0 }, WHITE).glowing(10.0, 1.0)
                },
                Layer {
                    fill: FillStyle::Linear { top: WHITE, top_a: 1.0, bottom: [0.82, 0.84, 0.92], bottom_a: 1.0, angle: 90.0 },
                    ..Layer::new("Border ring", Shape::Ring { radius: 113.0, thickness: 10.0 })
                },
            ],
            // Official osu! approachcircle: 252x252 @2x (126x126 SD); ring outer edge lands flush at 118 px radius on hit.
            ElementKind::ApproachCircle => vec![Layer::solid("Approach ring", Shape::Ring { radius: 115.0, thickness: 8.0 }, WHITE).glowing(8.0, 0.35)],
            ElementKind::Cursor => vec![
                Layer {
                    blend: BlendMode::Add,
                    fill: FillStyle::Radial { inner: [1.0, 0.52, 0.78], inner_a: 0.75, outer: [0.65, 0.35, 1.0], outer_a: 0.0, power: 1.2 },
                    glow: GlowStyle { enabled: true, radius: 20.0, color: [1.0, 0.48, 0.76], intensity: 0.75, inner: false },
                    ..Layer::new("Soft glow", Shape::Disc { radius: 24.0 })
                },
                Layer::solid("Core ring", Shape::Ring { radius: 22.0, thickness: 5.0 }, WHITE),
                Layer::solid("Center dot", Shape::Disc { radius: 5.0 }, WHITE),
            ],
            ElementKind::CursorMiddle => vec![Layer {
                stroke: StrokeStyle { enabled: true, width: 2.0, color: [0.15, 0.12, 0.22], opacity: 0.85, align: StrokeAlign::Outside },
                ..Layer::solid("Center dot", Shape::Disc { radius: 6.0 }, WHITE)
            }],
            ElementKind::CursorTrail => vec![Layer {
                fill: FillStyle::Radial { inner: [1.0, 0.56, 0.82], inner_a: 0.85, outer: [0.58, 0.38, 1.0], outer_a: 0.0, power: 1.6 },
                ..Layer::new("Trail glow", Shape::Disc { radius: 24.0 })
            }],
            // Official osu! sliderb: 236x236 @2x (118x118 SD), matching the 236 px hitcircle diameter.
            ElementKind::SliderBall => vec![
                Layer { opacity: 0.22, ..Layer::solid("Inner tint", Shape::Disc { radius: 112.0 }, WHITE) },
                Layer::solid("Ball ring", Shape::Ring { radius: 112.0, thickness: 10.0 }, WHITE).glowing(6.0, 0.35),
            ],
            // Official osu! sliderfollowcircle: 512x512 @2x (256x256 SD).
            ElementKind::SliderFollowCircle => vec![
                Layer { opacity: 0.10, ..Layer::solid("Follow tint", Shape::Disc { radius: 232.0 }, WHITE) },
                Layer { opacity: 0.92, ..Layer::solid("Follow ring", Shape::Ring { radius: 232.0, thickness: 8.0 }, WHITE).glowing(14.0, 0.35) },
            ],
            ElementKind::ReverseArrow => vec![Layer::solid("Chevron", Shape::Chevron { size: 52.0, thickness: 14.0, spread: 44.0 }, WHITE).glowing(14.0, 0.45)],
            // Official osu! sliderscorepoint: 32x32 @2x (16x16 SD).
            ElementKind::SliderTick => vec![Layer::solid("Tick dot", Shape::Disc { radius: 9.0 }, WHITE).glowing(5.0, 0.55)],
            ElementKind::FollowPoint => vec![Layer::solid("Arrow", Shape::Chevron { size: 40.0, thickness: 10.0, spread: 22.0 }, WHITE).glowing(8.0, 0.4)],
            ElementKind::Lighting => vec![Layer {
                blend: BlendMode::Add,
                fill: FillStyle::Radial { inner: WHITE, inner_a: 0.85, outer: WHITE, outer_a: 0.0, power: 0.8 },
                ..Layer::new("Light", Shape::Disc { radius: 124.0 })
            }],
            ElementKind::Number(d) => vec![Layer::solid("Digit", text(&d.min(9).to_string(), 116.0, TextFont::RoundDigits), WHITE).outlined(6.0, INK)],
            ElementKind::Judgement(0) => vec![Layer { rotation: 45.0, ..Layer::solid("Cross", Shape::Crosshair { length: 46.0, thickness: 16.0, gap: 0.0 }, [1.0, 0.25, 0.3]).outlined(4.0, INK) }],
            ElementKind::Judgement(v) => {
                let color = match v {
                    300 => [0.45, 0.75, 1.0],
                    100 => [0.45, 1.0, 0.5],
                    _ => [1.0, 0.78, 0.35],
                };
                vec![Layer::solid("Value", text(&v.to_string(), 104.0, TextFont::RoundDigits), color).outlined(6.0, INK).glowing(12.0, 0.35)]
            }
            ElementKind::Star2 => vec![Layer::solid("Star", Shape::Star { points: 5, outer: 28.0, inner: 12.0 }, WHITE).glowing(6.0, 0.5)],
            ElementKind::SpinnerCircle => vec![
                Layer { opacity: 0.85, ..Layer::solid("Ring", Shape::Ring { radius: 470.0, thickness: 20.0 }, WHITE) },
                Layer::solid("Marks", Shape::Arc { radius: 430.0, thickness: 28.0, start: -100.0, sweep: 20.0 }, WHITE),
                Layer { rotation: 180.0, ..Layer::solid("Marks", Shape::Arc { radius: 430.0, thickness: 28.0, start: -100.0, sweep: 20.0 }, WHITE) },
            ],
            ElementKind::SpinnerApproachCircle => vec![Layer::solid("Ring", Shape::Ring { radius: 500.0, thickness: 10.0 }, WHITE).glowing(10.0, 0.3)],
            ElementKind::SpinnerTop => vec![
                Layer::solid("Arc", Shape::Arc { radius: 440.0, thickness: 26.0, start: -60.0, sweep: 120.0 }, WHITE),
                Layer { rotation: 180.0, ..Layer::solid("Arc", Shape::Arc { radius: 440.0, thickness: 26.0, start: -60.0, sweep: 120.0 }, WHITE) },
            ],
            ElementKind::SpinnerMiddle => vec![Layer { opacity: 0.9, ..Layer::solid("Ring", Shape::Ring { radius: 150.0, thickness: 14.0 }, WHITE) }],
            ElementKind::SpinnerMiddle2 => vec![Layer::solid("Dot", Shape::Disc { radius: 26.0 }, WHITE)],
            ElementKind::SpinnerBottom => vec![Layer {
                fill: FillStyle::Radial { inner: [0.08, 0.07, 0.12], inner_a: 0.65, outer: [0.16, 0.14, 0.22], outer_a: 0.8, power: 1.0 },
                ..Layer::new("Disc", Shape::Disc { radius: 470.0 })
            }],
            ElementKind::SpinnerGlow => vec![Layer { blend: BlendMode::Add, opacity: 0.6, ..Layer::solid("Glow", Shape::Ring { radius: 470.0, thickness: 30.0 }, WHITE).glowing(36.0, 0.8) }],
            ElementKind::Custom => vec![Layer::new("Disc", Shape::Disc { radius: 118.0 })],
        };
        ElementDoc { kind, name, width, height, layers }
    }

    /// Render the full layer stack into a 32-bit premultiplied float `Img` in parallel.
    pub fn render(&self) -> Img {
        let w = self.width.clamp(2, 2048);
        let h = self.height.clamp(2, 2048);
        let cx = w as f32 * 0.5;
        let cy = h as f32 * 0.5;
        let active: Vec<(&Layer, Option<Arc<Field>>)> = self.layers.iter().filter(|l| l.visible && l.opacity > 1e-4).map(|l| (l, field_of(&l.shape))).collect();
        let mut px = vec![[0.0f32; 4]; w * h];
        px.par_chunks_mut(w).enumerate().for_each(|(y, row)| {
            let py0 = y as f32 + 0.5 - cy;
            for (x, out) in row.iter_mut().enumerate() {
                let px0 = x as f32 + 0.5 - cx;
                let mut acc = [0.0f32; 4];
                for (layer, field) in &active {
                    let s = eval_layer(layer, field.as_deref(), px0, py0);
                    if layer.blend == BlendMode::Intersect || s[3] > 1e-6 || s[0] > 1e-6 || s[1] > 1e-6 || s[2] > 1e-6 {
                        acc = blend(acc, s, layer.blend);
                    }
                }
                *out = acc;
            }
        });
        Img { w, h, px }
    }
}

// ------------------------------------------------------------------------------------------------ text and pictures
/// A shape that is not a formula: a signed distance (in pixels, < 0 inside) on a grid centered on the layer's origin, and for a picture
/// its colors too.
struct Field {
    w: usize,
    h: usize,
    dist: Vec<f32>,
    /// Straight color of a picture (premultiplied would darken its antialiased rim).
    color: Option<Vec<[f32; 3]>>,
}

impl Field {
    fn sample(&self, x: f32, y: f32) -> (f32, [f32; 3]) {
        let (fx, fy) = (x + self.w as f32 * 0.5 - 0.5, y + self.h as f32 * 0.5 - 0.5);
        // outside the grid: the distance at its nearest edge plus the way there (all of the grid's margin is outside the shape, so
        // this is the distance an outer glow needs, without a seam at the grid's edge)
        let (cx, cy) = (fx.clamp(0.0, (self.w - 1) as f32), fy.clamp(0.0, (self.h - 1) as f32));
        let beyond = ((fx - cx).powi(2) + (fy - cy).powi(2)).sqrt();
        let (fx, fy) = (cx, cy);
        let (x0, y0) = (fx.floor(), fy.floor());
        let (tx, ty) = (fx - x0, fy - y0);
        let at = |xi: f32, yi: f32| -> (f32, [f32; 3]) {
            let (xi, yi) = ((xi as usize).min(self.w - 1), (yi as usize).min(self.h - 1));
            let i = yi * self.w + xi;
            (self.dist[i], self.color.as_ref().map(|c| c[i]).unwrap_or(WHITE))
        };
        let (a, b, c, d) = (at(x0, y0), at(x0 + 1.0, y0), at(x0, y0 + 1.0), at(x0 + 1.0, y0 + 1.0));
        let mix = |p: f32, q: f32, r: f32, s: f32| (p * (1.0 - tx) + q * tx) * (1.0 - ty) + (r * (1.0 - tx) + s * tx) * ty;
        let col = [mix(a.1[0], b.1[0], c.1[0], d.1[0]), mix(a.1[1], b.1[1], c.1[1], d.1[1]), mix(a.1[2], b.1[2], c.1[2], d.1[2])];
        (mix(a.0, b.0, c.0, d.0) + beyond, col)
    }
}

/// A signed distance field from a coverage map (0 to 1): exact Euclidean distances to the edge on both sides (two passes of an
/// 8-neighbour sweep handing on the nearest edge point), corrected by the coverage of the edge pixels so the outline is sub-pixel.
fn coverage_to_field(cov: &[f32], w: usize, h: usize) -> Vec<f32> {
    let inside: Vec<bool> = cov.iter().map(|c| *c >= 0.5).collect();
    let dist_to = |want_inside: bool| -> Vec<f32> {
        // distance from every pixel that is not `want_inside` to the nearest one that is
        let n = w * h;
        let mut near: Vec<(f32, f32)> = vec![(f32::INFINITY, f32::INFINITY); n];
        for (i, slot) in near.iter_mut().enumerate() {
            if inside[i] == want_inside {
                *slot = ((i % w) as f32, (i / w) as f32);
            }
        }
        let d2 = |i: usize, p: (f32, f32)| {
            let (x, y) = ((i % w) as f32, (i / w) as f32);
            (x - p.0).powi(2) + (y - p.1).powi(2)
        };
        let (wi, hi) = (w as i64, h as i64);
        for pass in 0..4 {
            let fwd = pass % 2 == 0;
            for k in 0..n {
                let i = if fwd { k } else { n - 1 - k };
                let (x, y) = ((i % w) as i64, (i / w) as i64);
                let nb: [(i64, i64); 4] = if fwd { [(-1, 0), (-1, -1), (0, -1), (1, -1)] } else { [(1, 0), (1, 1), (0, 1), (-1, 1)] };
                for (dx, dy) in nb {
                    let (nx, ny) = (x + dx, y + dy);
                    if nx < 0 || ny < 0 || nx >= wi || ny >= hi {
                        continue;
                    }
                    let p = near[(ny * wi + nx) as usize];
                    if p.0.is_finite() && d2(i, p) < d2(i, near[i]) {
                        near[i] = p;
                    }
                }
            }
        }
        (0..n).map(|i| if near[i].0.is_finite() { d2(i, near[i]).sqrt() } else { (w + h) as f32 }).collect()
    };
    let (to_in, to_out) = rayon::join(|| dist_to(true), || dist_to(false));
    (0..w * h)
        .map(|i| {
            // a pixel on the outline: its coverage tells how far the outline is from its middle
            let c = cov[i].clamp(0.0, 1.0);
            if c > 0.0 && c < 1.0 {
                0.5 - c
            } else if inside[i] {
                -(to_out[i] - 0.5)
            } else {
                to_in[i] - 0.5
            }
        })
        .collect()
}

fn font_bytes(font: &TextFont) -> Option<Vec<u8>> {
    match font {
        TextFont::Inter => Some(include_bytes!("../../game/src/Inter-SemiBold.otf").to_vec()),
        TextFont::RoundDigits => Some(include_bytes!("../../game/src/Digits-Baloo2.ttf").to_vec()),
        TextFont::File(p) => std::fs::read(p).ok(),
    }
}

fn text_field(t: &str, size: f32, font: &TextFont) -> Option<Field> {
    let size = size.clamp(4.0, 1024.0);
    let main = fontdue::Font::from_bytes(font_bytes(font)?, fontdue::FontSettings::default()).ok()?;
    let fallback = fontdue::Font::from_bytes(font_bytes(&TextFont::Inter)?, fontdue::FontSettings::default()).ok()?;
    let glyph = |c: char| if main.lookup_glyph_index(c) != 0 || c == ' ' { &main } else { &fallback };
    let lm = main.horizontal_line_metrics(size);
    let ascent = lm.map(|l| l.ascent).unwrap_or(size * 0.8);
    let glyphs: Vec<(fontdue::Metrics, Vec<u8>)> = t.chars().map(|c| glyph(c).rasterize(c, size)).collect();
    if glyphs.is_empty() {
        return None;
    }
    // where every glyph goes on a line, then the box around the ink
    let mut pen = 0.0f32;
    let mut placed = Vec::new();
    let (mut x0, mut y0, mut x1, mut y1) = (f32::INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY);
    for (m, bmp) in &glyphs {
        let gx = pen + m.xmin as f32;
        let gy = ascent - (m.ymin as f32 + m.height as f32);
        if m.width > 0 && m.height > 0 {
            x0 = x0.min(gx);
            y0 = y0.min(gy);
            x1 = x1.max(gx + m.width as f32);
            y1 = y1.max(gy + m.height as f32);
        }
        placed.push((gx, gy, m, bmp));
        pen += m.advance_width;
    }
    if !x0.is_finite() {
        return None;
    }
    let pad = 12usize;
    let (w, h) = ((x1 - x0).ceil() as usize + 2 * pad, (y1 - y0).ceil() as usize + 2 * pad);
    let mut cov = vec![0.0f32; w * h];
    for (gx, gy, m, bmp) in placed {
        let (ox, oy) = ((gx - x0).round() as usize + pad, (gy - y0).round() as usize + pad);
        for yy in 0..m.height {
            for xx in 0..m.width {
                let (tx, ty) = (ox + xx, oy + yy);
                if tx < w && ty < h {
                    let c = &mut cov[ty * w + tx];
                    *c = (*c + bmp[yy * m.width + xx] as f32 / 255.0).min(1.0);
                }
            }
        }
    }
    Some(Field { w, h, dist: coverage_to_field(&cov, w, h), color: None })
}

fn image_field(path: &str, scale: f32) -> Option<Field> {
    let src = crate::sources::load_png(std::path::Path::new(path)).ok()?;
    let s = scale.clamp(0.05, 8.0);
    let (w, h) = (((src.w as f32 * s).round() as usize).max(1), ((src.h as f32 * s).round() as usize).max(1));
    let pre = Img { w: src.w, h: src.h, px: src.px.iter().map(|p| [p[0] * p[3], p[1] * p[3], p[2] * p[3], p[3]]).collect() };
    let im = if (w, h) == (src.w, src.h) { pre } else { crate::edit::resize(&pre, w, h, crate::edit::Resample::Smooth) };
    let pad = 12usize;
    let (fw, fh) = (w + 2 * pad, h + 2 * pad);
    let mut cov = vec![0.0f32; fw * fh];
    let mut color = vec![WHITE; fw * fh];
    for y in 0..h {
        for x in 0..w {
            let p = im.px[y * w + x];
            let i = (y + pad) * fw + x + pad;
            cov[i] = p[3];
            if p[3] > 1e-5 {
                color[i] = [p[0] / p[3], p[1] / p[3], p[2] / p[3]];
            }
        }
    }
    // the colors of the rim are spread outwards, so the antialiased edge and an outer glow do not pick up white
    let dist = coverage_to_field(&cov, fw, fh);
    for _ in 0..pad {
        let prev = color.clone();
        for y in 0..fh {
            for x in 0..fw {
                let i = y * fw + x;
                if cov[i] > 1e-5 {
                    continue;
                }
                for (dx, dy) in [(-1i64, 0i64), (1, 0), (0, -1), (0, 1)] {
                    let (nx, ny) = (x as i64 + dx, y as i64 + dy);
                    if nx >= 0 && ny >= 0 && (nx as usize) < fw && (ny as usize) < fh {
                        let j = ny as usize * fw + nx as usize;
                        if cov[j] > 1e-5 || prev[j] != WHITE {
                            color[i] = prev[j];
                            break;
                        }
                    }
                }
            }
        }
    }
    Some(Field { w: fw, h: fh, dist, color: Some(color) })
}

/// The field of a text or picture shape, made once and kept (it is the slow part, and a document is drawn on every change).
fn field_of(shape: &Shape) -> Option<Arc<Field>> {
    #[derive(PartialEq, Eq, Hash)]
    enum Key {
        Text(String, u32, TextFont),
        Image(String, u32, Option<std::time::SystemTime>),
    }
    let key = match shape {
        Shape::Text { text, size, font } => Key::Text(text.clone(), size.to_bits(), font.clone()),
        Shape::Image { path, scale } => Key::Image(path.clone(), scale.to_bits(), std::fs::metadata(path).and_then(|m| m.modified()).ok()),
        _ => return None,
    };
    static CACHE: LazyLock<Mutex<HashMap<Key, Option<Arc<Field>>>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
    let cache = &*CACHE;
    if let Some(f) = cache.lock().ok()?.get(&key) {
        return f.clone();
    }
    let made = match shape {
        Shape::Text { text, size, font } => text_field(text, *size, font),
        Shape::Image { path, scale } => image_field(path, *scale),
        _ => None,
    }
    .map(Arc::new);
    if let Ok(mut c) = cache.lock() {
        if c.len() > 64 {
            c.clear();
        }
        c.insert(key, made.clone());
    }
    made
}

// ------------------------------------------------------------------------------------------------ drawing a layer
fn eval_layer(l: &Layer, field: Option<&Field>, px: f32, py: f32) -> [f32; 4] {
    let tx = px - l.offset[0];
    let ty = py - l.offset[1];
    let rad = -l.rotation.to_radians();
    let (sn, cs) = rad.sin_cos();
    let x = tx * cs - ty * sn;
    let y = tx * sn + ty * cs;

    let (d, extent, picture) = match field {
        Some(f) => {
            let (d, c) = f.sample(x, y);
            (d, (f.w.max(f.h) as f32) * 0.5, f.color.as_ref().map(|_| c))
        }
        None => {
            let (d, e) = shape_sdf(&l.shape, x, y);
            (d, e, None)
        }
    };
    let aa = (0.75 + l.feather.max(0.0)).max(0.5);
    let fill_cov = smooth_cov(-d, aa);

    let mut cur = [0.0f32; 4];

    // 1. Outer glow (behind fill)
    if l.glow.enabled && !l.glow.inner && l.glow.radius > 0.1 && l.glow.intensity > 1e-4 {
        let dist = d.max(0.0);
        let r = l.glow.radius.max(0.5);
        // Dual-lobe smooth falloff (Gaussian core + soft exponential tail) for natural osu! glow with zero banding
        let t = dist / r;
        let g = (0.65 * (-2.8 * t * t).exp() + 0.35 * (-2.2 * t).exp()) * (1.0 - (t / 3.0).clamp(0.0, 1.0)).powi(2);
        let ga = (g * l.glow.intensity).clamp(0.0, 1.0);
        if ga > 1e-5 {
            cur = premult_over(cur, [l.glow.color[0] * ga, l.glow.color[1] * ga, l.glow.color[2] * ga, ga]);
        }
    }

    // 2. Shape fill (a picture brings its own colors, tinted by the fill)
    if fill_cov > 1e-5 {
        let (fc, fa) = eval_fill(l.fill, x, y, extent);
        let fc = match picture {
            Some(p) => [p[0] * fc[0], p[1] * fc[1], p[2] * fc[2]],
            None => fc,
        };
        let a = (fill_cov * fa).clamp(0.0, 1.0);
        cur = premult_over(cur, [fc[0] * a, fc[1] * a, fc[2] * a, a]);
    }

    // 3. Inner glow (clipped inside shape)
    if l.glow.enabled && l.glow.inner && fill_cov > 1e-5 && l.glow.radius > 0.1 && l.glow.intensity > 1e-4 {
        let inside_d = (-d).max(0.0);
        let t = inside_d / l.glow.radius.max(0.5);
        let g = (-2.6 * t * t).exp();
        let ga = (g * l.glow.intensity * fill_cov).clamp(0.0, 1.0);
        cur = premult_over(cur, [l.glow.color[0] * ga, l.glow.color[1] * ga, l.glow.color[2] * ga, ga]);
    }

    // 4. Stroke
    if l.stroke.enabled && l.stroke.width > 0.05 && l.stroke.opacity > 1e-4 {
        let w = l.stroke.width;
        let sd = match l.stroke.align {
            StrokeAlign::Inside => (d + w * 0.5).abs() - w * 0.5,
            StrokeAlign::Center => d.abs() - w * 0.5,
            StrokeAlign::Outside => (d - w * 0.5).abs() - w * 0.5,
        };
        let scov = smooth_cov(-sd, 0.75);
        if scov > 1e-5 {
            let sa = (scov * l.stroke.opacity).clamp(0.0, 1.0);
            let src = [l.stroke.color[0] * sa, l.stroke.color[1] * sa, l.stroke.color[2] * sa, sa];
            // an outside stroke goes behind the fill, so the fill's antialiased edge does not show a seam
            cur = if l.stroke.align == StrokeAlign::Outside { premult_over(src, cur) } else { premult_over(cur, src) };
        }
    }

    let op = l.opacity.clamp(0.0, 1.0);
    [cur[0] * op, cur[1] * op, cur[2] * op, cur[3] * op]
}

fn smooth_cov(signed_inside: f32, half_width: f32) -> f32 {
    let t = ((signed_inside + half_width) / (2.0 * half_width)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Returns `(signed_distance_px, characteristic_radius)` where `< 0` is inside the shape.
fn shape_sdf(shape: &Shape, x: f32, y: f32) -> (f32, f32) {
    match *shape {
        Shape::Disc { radius } => {
            let r = radius.max(0.5);
            ((x * x + y * y).sqrt() - r, r)
        }
        Shape::Ring { radius, thickness } => {
            let r = radius.max(0.5);
            let h = (thickness * 0.5).max(0.25);
            (((x * x + y * y).sqrt() - r).abs() - h, r + h)
        }
        Shape::Arc { radius, thickness, start, sweep } => {
            let r = radius.max(0.5);
            let h = (thickness * 0.5).max(0.25);
            let sweep = sweep.clamp(0.0, 360.0);
            if sweep >= 359.9 {
                return (((x * x + y * y).sqrt() - r).abs() - h, r + h);
            }
            // the angle of the point from the middle of the arc; inside the sweep it is the ring, outside the round ends
            let mid = (start + sweep * 0.5).to_radians();
            let half = (sweep * 0.5).to_radians();
            let (ms, mc) = mid.sin_cos();
            let (u, v) = (x * mc + y * ms, -x * ms + y * mc);
            let ang = v.atan2(u);
            let d = if ang.abs() <= half {
                ((u * u + v * v).sqrt() - r).abs() - h
            } else {
                let (es, ec) = half.copysign(ang).sin_cos();
                ((u - r * ec).powi(2) + (v - r * es).powi(2)).sqrt() - h
            };
            (d, r + h)
        }
        Shape::RoundedRect { width, height, corner } => {
            let hw = (width * 0.5).max(0.5);
            let hh = (height * 0.5).max(0.5);
            let cr = corner.clamp(0.0, hw.min(hh));
            let qx = x.abs() - (hw - cr);
            let qy = y.abs() - (hh - cr);
            let out = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
            let ins = qx.max(qy).min(0.0);
            (out + ins - cr, hw.max(hh))
        }
        Shape::Polygon { sides, radius, corner } => {
            let n = sides.clamp(3, 12) as f32;
            let r = radius.max(1.0);
            let cr = corner.clamp(0.0, r * 0.6);
            let an = std::f32::consts::PI / n;
            let he = (r - cr) * an.cos();
            let mut a = y.atan2(x) + std::f32::consts::FRAC_PI_2;
            let sector = 2.0 * an;
            a = (a.rem_euclid(sector)) - an;
            let len = (x * x + y * y).sqrt();
            let px = len * a.cos();
            let py = len * a.sin().abs();
            let edge_y = (r - cr) * an.sin();
            let dx = px - he;
            let dy = (py - edge_y).max(0.0);
            let d = if dx > 0.0 { (dx * dx + dy * dy).sqrt() } else { dx.max((py - edge_y).min(0.0)) };
            (d - cr, r)
        }
        Shape::Star { points, outer, inner } => {
            // the distance to the zig-zag outline of one point (mirrored into its half sector), signed by which side of it the point is
            let n = points.clamp(3, 16) as f32;
            let (ro, ri) = (outer.max(1.0), inner.clamp(0.5, outer.max(1.0)));
            let an = std::f32::consts::PI / n;
            // (0 is straight up; folded into one point's sector, with the tip in its middle)
            let a = (y.atan2(x) + std::f32::consts::FRAC_PI_2 + an).rem_euclid(2.0 * an) - an;
            let len = (x * x + y * y).sqrt();
            let (px, py) = (len * a.cos(), len * a.sin().abs());
            // the tip on the x axis, the inner corner at angle `an`
            let (ax, ay) = (ro, 0.0);
            let (bx, by) = (ri * an.cos(), ri * an.sin());
            let dseg = sd_segment(px, py, ax, ay, bx, by);
            let cross = (bx - ax) * (py - ay) - (by - ay) * (px - ax);
            (if cross > 0.0 { -dseg } else { dseg }, ro)
        }
        Shape::Chevron { size, thickness, spread } => {
            let sz = size.max(2.0);
            let th = (thickness * 0.5).max(0.5);
            let sp = spread.max(2.0);
            // Right-pointing chevron centered around origin: two capsules meeting at (+sz*0.4, 0)
            let tip = (sz * 0.4, 0.0);
            let arm_x = -sz * 0.4;
            let d1 = sd_segment(x, y, arm_x, -sp, tip.0, tip.1) - th;
            let d2 = sd_segment(x, y, arm_x, sp, tip.0, tip.1) - th;
            (d1.min(d2), sz.max(sp))
        }
        Shape::Crosshair { length, thickness, gap } => {
            let len = length.max(1.0);
            let th = (thickness * 0.5).max(0.5);
            let g = gap.max(0.0);
            let dh = sd_segment(x.abs(), y, g, 0.0, g + len, 0.0) - th;
            let dv = sd_segment(x, y.abs(), 0.0, g, 0.0, g + len) - th;
            (dh.min(dv), g + len)
        }
        // (drawn from their field; nothing when the font or the picture could not be read)
        Shape::Text { .. } | Shape::Image { .. } => (1e6, 1.0),
    }
}

fn sd_segment(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let pax = px - ax;
    let pay = py - ay;
    let bax = bx - ax;
    let bay = by - ay;
    let denom = (bax * bax + bay * bay).max(1e-6);
    let h = ((pax * bax + pay * bay) / denom).clamp(0.0, 1.0);
    ((pax - bax * h).powi(2) + (pay - bay * h).powi(2)).sqrt()
}

fn eval_fill(fill: FillStyle, x: f32, y: f32, extent: f32) -> ([f32; 3], f32) {
    match fill {
        FillStyle::Solid { color } => (color, 1.0),
        FillStyle::Radial { inner, inner_a, outer, outer_a, power } => {
            let t = ((x * x + y * y).sqrt() / extent.max(1.0)).clamp(0.0, 1.0).powf(power.clamp(0.15, 6.0));
            (
                [inner[0] + (outer[0] - inner[0]) * t, inner[1] + (outer[1] - inner[1]) * t, inner[2] + (outer[2] - inner[2]) * t],
                (inner_a + (outer_a - inner_a) * t).clamp(0.0, 1.0),
            )
        }
        FillStyle::Linear { top, top_a, bottom, bottom_a, angle } => {
            let rad = angle.to_radians();
            let proj = x * rad.cos() + y * rad.sin();
            let t = (proj / (2.0 * extent.max(1.0)) + 0.5).clamp(0.0, 1.0);
            (
                [top[0] + (bottom[0] - top[0]) * t, top[1] + (bottom[1] - top[1]) * t, top[2] + (bottom[2] - top[2]) * t],
                (top_a + (bottom_a - top_a) * t).clamp(0.0, 1.0),
            )
        }
    }
}

fn premult_over(dst: [f32; 4], src: [f32; 4]) -> [f32; 4] {
    let inv = 1.0 - src[3];
    [
        (src[0] + dst[0] * inv).clamp(0.0, 1.0),
        (src[1] + dst[1] * inv).clamp(0.0, 1.0),
        (src[2] + dst[2] * inv).clamp(0.0, 1.0),
        (src[3] + dst[3] * inv).clamp(0.0, 1.0),
    ]
}

fn blend(dst: [f32; 4], src: [f32; 4], mode: BlendMode) -> [f32; 4] {
    match mode {
        BlendMode::Normal => premult_over(dst, src),
        BlendMode::Add => {
            let a = (dst[3] + src[3]).clamp(0.0, 1.0);
            [(dst[0] + src[0]).min(a), (dst[1] + src[1]).min(a), (dst[2] + src[2]).min(a), a]
        }
        BlendMode::Screen => {
            let a = (dst[3] + src[3] - dst[3] * src[3]).clamp(0.0, 1.0);
            let ch = |d: f32, s: f32| (d + s - d * s).clamp(0.0, a);
            [ch(dst[0], src[0]), ch(dst[1], src[1]), ch(dst[2], src[2]), a]
        }
        BlendMode::Multiply => {
            let inv_s = 1.0 - src[3];
            let inv_d = 1.0 - dst[3];
            let a = (src[3] + dst[3] * inv_s).clamp(0.0, 1.0);
            let ch = |d: f32, s: f32| (d * s + d * inv_s + s * inv_d).clamp(0.0, a);
            [ch(dst[0], src[0]), ch(dst[1], src[1]), ch(dst[2], src[2]), a]
        }
        BlendMode::Erase => {
            let keep = (1.0 - src[3]).clamp(0.0, 1.0);
            [dst[0] * keep, dst[1] * keep, dst[2] * keep, dst[3] * keep]
        }
        BlendMode::Intersect => {
            let keep = src[3].clamp(0.0, 1.0);
            [dst[0] * keep, dst[1] * keep, dst[2] * keep, dst[3] * keep]
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_template_renders_valid_premultiplied_pixels() {
        let mut kinds = ElementKind::ALL.to_vec();
        kinds.extend((0..10).map(ElementKind::Number));
        for kind in kinds {
            let doc = ElementDoc::template(kind);
            let img = doc.render();
            assert_eq!((img.w, img.h), (doc.width, doc.height));
            let mut has_visible = false;
            for p in &img.px {
                assert!(p[3] >= 0.0 && p[3] <= 1.0);
                for k in 0..3 {
                    assert!(p[k] >= 0.0 && p[k] <= p[3] + 1e-4, "{kind:?}: rgb {} > a {}", p[k], p[3]);
                }
                if p[3] > 0.2 {
                    has_visible = true;
                }
            }
            assert!(has_visible, "{kind:?} template was completely blank");
        }
    }

    #[test]
    fn ring_has_hollow_center_and_erase_punches_hole() {
        let doc = ElementDoc {
            kind: ElementKind::Custom,
            name: "test".into(),
            width: 64,
            height: 64,
            layers: vec![
                Layer::new("Disc", Shape::Disc { radius: 24.0 }),
                Layer { blend: BlendMode::Erase, ..Layer::new("Hole", Shape::Disc { radius: 10.0 }) },
            ],
        };
        let img = doc.render();
        let center = img.px[32 * 64 + 32];
        let rim = img.px[32 * 64 + 48];
        assert!(center[3] < 0.01, "erased center should be transparent: {center:?}");
        assert!(rim[3] > 0.95, "outer rim should stay solid: {rim:?}");
        // Round-trip serde JSON
        let json = serde_json::to_string(&doc).unwrap();
        let back: ElementDoc = serde_json::from_str(&json).unwrap();
        assert_eq!(doc, back);
    }

    #[test]
    fn intersect_keeps_only_the_overlap_and_arcs_and_stars_have_their_shape() {
        let doc = |layers| ElementDoc { kind: ElementKind::Custom, name: "t".into(), width: 64, height: 64, layers };
        let img = doc(vec![
            Layer::new("Big", Shape::Disc { radius: 30.0 }),
            Layer { blend: BlendMode::Intersect, ..Layer::new("Clip", Shape::RoundedRect { width: 20.0, height: 64.0, corner: 0.0 }) },
        ])
        .render();
        assert!(img.px[32 * 64 + 32][3] > 0.95 && img.px[32 * 64 + 52][3] < 0.01, "only the strip of the disc stays");
        // a quarter arc from 0 degrees (right) clockwise to 90 (down): there below the middle, not above
        let arc = doc(vec![Layer::new("Arc", Shape::Arc { radius: 20.0, thickness: 6.0, start: 0.0, sweep: 90.0 })]).render();
        let at = |im: &Img, x: f32, y: f32| im.px[((32.0 + y) as usize) * 64 + (32.0 + x) as usize][3];
        assert!(at(&arc, 14.0, 14.0) > 0.9 && at(&arc, 14.0, -14.0) < 0.05, "{} {}", at(&arc, 14.0, 14.0), at(&arc, 14.0, -14.0));
        // a five-pointed star: its tip straight up is filled, the gap between two tips at the same distance is not
        let star = doc(vec![Layer::new("Star", Shape::Star { points: 5, outer: 28.0, inner: 11.0 })]).render();
        assert!(at(&star, 0.0, -24.0) > 0.9 && at(&star, 0.0, 24.0) < 0.05 && at(&star, 0.0, 0.0) > 0.95);
    }

    #[test]
    fn text_is_drawn_with_its_outline_and_a_saved_fill_alpha_loads() {
        let doc = ElementDoc { kind: ElementKind::Number(8), name: "default-8".into(), width: 96, height: 128, layers: vec![Layer::solid("8", text("8", 116.0, TextFont::RoundDigits), WHITE).outlined(6.0, INK)] };
        let img = doc.render();
        let lit = img.px.iter().filter(|p| p[3] > 0.5).count();
        assert!(lit > 96 * 128 / 10, "the digit covers part of the canvas: {lit}");
        // the outline is dark and outside: the far left of the ink is dark, the inside of the stroke of the 8 is white
        let dark = img.px.iter().filter(|p| p[3] > 0.9 && p[0] < 0.2).count();
        let white = img.px.iter().filter(|p| p[3] > 0.9 && p[0] > 0.9).count();
        assert!(dark > 50 && white > 50, "dark {dark} white {white}");
        // a document saved with the removed fill alpha still loads
        let old = r#"{"Solid":{"color":[1.0,0.5,0.0],"alpha":0.5}}"#;
        assert_eq!(serde_json::from_str::<FillStyle>(old).unwrap(), FillStyle::Solid { color: [1.0, 0.5, 0.0] });
    }
}
