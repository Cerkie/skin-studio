//! Animation settings, read from the JSON the Python tool writes (`get_settings()` / "Save settings").
use serde_json::{json, Map, Value};

use crate::keys::{self, ColKeys, NumKeys};

pub const PROPS: [&str; 7] = ["x", "y", "sx", "sy", "rot", "alpha", "blur"];

/// The settings of an animation. A settings file is read with `from_json` and written with `to_json`, in the shape the Python tool
/// uses; keys of the file that are not settings of this program are kept as they are (`extra`).
#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub preset: String,
    pub image: String,
    pub fps: f32,
    pub speed: f32,
    pub duration: f32,
    pub lead: f32,
    /// Moves the keyframe timeline: positive starts the animation that far in, negative holds its first pose first.
    pub shift: f32,
    pub tail: f32,
    pub disappear: f32,
    pub fade_in: f32,
    pub fade_out: f32,
    pub width: usize,
    pub height: usize,
    pub copies: usize,
    pub pingpong: bool,
    pub color_on: bool,
    pub color_keys: ColKeys,
    pub color_strength: f32,
    pub no_loop: bool,
    pub clamp_mode: bool,
    pub sl_cs: f32,
    pub sl_ar: f32,
    pub sl_soft: f32,
    pub sl_tight: f32,
    pub sl_thick: f32,
    pub sl_alpha: f32,
    pub sl_overlap: f32,
    pub outline_on: bool,
    pub outline_w: f32,
    pub outline_color: [f32; 3],
    pub outline_opacity: f32,
    pub shadow_on: bool,
    pub shadow_dx: f32,
    pub shadow_dy: f32,
    pub shadow_blur: f32,
    pub shadow_color: [f32; 3],
    pub shadow_opacity: f32,
    /// Rebuild the 8-bit gradients of a custom source image before it is drawn into frames.
    pub deband_on: bool,
    /// Export the frames at twice the canvas size.
    pub hires: bool,
    /// Which sizes are exported: "1x", "2x" or "both".
    pub export: String,
    /// Properties in the order of `PROPS`.
    pub props: Vec<NumKeys>,
    pub extra: Map<String, Value>,
}

/// The keys of a settings file that are read into fields of `Settings`.
const KNOWN: [&str; 41] = [
    "preset", "image", "fps", "speed", "duration", "lead", "shift", "tail", "disappear", "fade_in", "fade_out", "width", "height", "copies", "pingpong",
    "color_on", "color_keys", "color_strength", "no_loop", "window_mode", "sl_cs", "sl_ar", "sl_soft", "sl_tight", "sl_thick", "sl_alpha", "sl_overlap",
    "outline_on", "outline_w", "outline_color", "outline_opacity", "shadow_on", "shadow_dx", "shadow_dy", "shadow_blur", "shadow_color", "shadow_opacity",
    "deband_on", "hires", "export", "props",
];

/// No animation needs more than the 1000 fps the preview targets; higher values only cost memory.
pub const MAX_FPS: f32 = 1000.0;

pub const SEAMLESS: &str = "Seamless line";
/// A source as it is called now: older settings files (and older versions of the Python tool) name sources that no longer exist.
fn current_source(name: String) -> String {
    match name.as_str() {
        "Thin line" | "Thick line" | "Soft glow line" | "Dashed line" | "Dotted line" | "Double line" | "Tapered line" | "Fade-edge line" | "Comet" | "Seamless line (CS-matched)" => SEAMLESS.to_string(),
        "Arrow chain" => "Chevron (bold)".to_string(),
        "Dot chain" => "Dot".to_string(),
        _ => name,
    }
}

/// A number as a settings file has it: the shortest decimal that reads back as `x`.
fn num(x: f32) -> Value {
    x.to_string().parse::<f64>().map_or(Value::Null, Value::from)
}

fn hex(c: [f32; 3]) -> String {
    let b = |v: f32| v.round().clamp(0.0, 255.0) as u8;
    format!("#{:02x}{:02x}{:02x}", b(c[0]), b(c[1]), b(c[2]))
}

fn time(t: keys::KeyTime) -> Value {
    match t {
        keys::KeyTime::Ms(ms) => num(ms),
        keys::KeyTime::End => json!("end"),
    }
}

fn f(v: &Value, k: &str, d: f32) -> f32 {
    v.get(k).and_then(|x| x.as_f64()).map(|x| x as f32).unwrap_or(d)
}
fn b(v: &Value, k: &str, d: bool) -> bool {
    v.get(k).and_then(|x| x.as_bool()).unwrap_or(d)
}
fn s(v: &Value, k: &str, d: &str) -> String {
    v.get(k).and_then(|x| x.as_str()).unwrap_or(d).to_string()
}

impl Settings {
    pub fn from_json_str(text: &str) -> Result<Settings, String> {
        let v: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
        Ok(Settings::from_json(&v))
    }

    pub fn from_json(v: &Value) -> Settings {
        let props_v = v.get("props").cloned().unwrap_or(Value::Null);
        let default_prop = |name: &str| -> f32 {
            match name {
                "x" => 0.5,
                "sx" | "sy" | "alpha" => 1.0,
                _ => 0.0,
            }
        };
        let props = PROPS
            .iter()
            .map(|n| match props_v.get(*n) {
                Some(p) => keys::parse_num_keys(p),
                None => {
                    let d = default_prop(n);
                    vec![
                        keys::Key { t: keys::KeyTime::Ms(0.0), v: d, ease: "linear".into() },
                        keys::Key { t: keys::KeyTime::End, v: d, ease: "linear".into() },
                    ]
                }
            })
            .collect();
        let mut color_keys = v.get("color_keys").map(keys::parse_col_keys).unwrap_or_default();
        if color_keys.is_empty() {
            let c0 = keys::hex_rgb(&s(v, "color_start", "#00ff26"));
            let c1 = keys::hex_rgb(&s(v, "color_end", "#ffffff"));
            color_keys = vec![
                keys::Key { t: keys::KeyTime::Ms(0.0), v: c0, ease: s(v, "color_ease", "linear") },
                keys::Key { t: keys::KeyTime::End, v: c1, ease: "linear".into() },
            ];
        }
        let mut out = Settings {
            preset: current_source(s(v, "preset", "Chevron (bold)")),
            image: s(v, "image", ""),
            fps: f(v, "fps", 60.0),
            speed: f(v, "speed", 1.0),
            duration: f(v, "duration", 500.0),
            lead: f(v, "lead", 0.0),
            shift: f(v, "shift", 0.0),
            tail: f(v, "tail", 0.0),
            disappear: f(v, "disappear", 0.0),
            fade_in: f(v, "fade_in", 0.0),
            fade_out: f(v, "fade_out", 0.0),
            width: f(v, "width", 100.0) as usize,
            height: f(v, "height", 50.0) as usize,
            copies: f(v, "copies", 1.0) as usize,
            pingpong: b(v, "pingpong", false),
            color_on: b(v, "color_on", false),
            color_keys,
            color_strength: f(v, "color_strength", 1.0),
            no_loop: b(v, "no_loop", true),
            clamp_mode: s(v, "window_mode", "shift") == "clamp",
            sl_cs: f(v, "sl_cs", 4.0),
            sl_ar: f(v, "sl_ar", 9.0),
            sl_soft: f(v, "sl_soft", 160.0),
            sl_tight: f(v, "sl_tight", 0.0),
            sl_thick: f(v, "sl_thick", 2.0),
            sl_alpha: f(v, "sl_alpha", 0.9),
            sl_overlap: f(v, "sl_overlap", 1.0),
            outline_on: b(v, "outline_on", false),
            outline_w: f(v, "outline_w", 2.0),
            outline_color: keys::hex_rgb(&s(v, "outline_color", "#000000")),
            outline_opacity: f(v, "outline_opacity", 1.0),
            shadow_on: b(v, "shadow_on", false),
            shadow_dx: f(v, "shadow_dx", 2.0),
            shadow_dy: f(v, "shadow_dy", 2.0),
            shadow_blur: f(v, "shadow_blur", 3.0),
            shadow_color: keys::hex_rgb(&s(v, "shadow_color", "#000000")),
            shadow_opacity: f(v, "shadow_opacity", 0.6),
            deband_on: b(v, "deband_on", false),
            hires: b(v, "hires", false),
            export: s(v, "export", "1x"),
            props,
            extra: v.as_object().map(|o| o.iter().filter(|(k, _)| !KNOWN.contains(&k.as_str())).map(|(k, x)| (k.clone(), x.clone())).collect()).unwrap_or_default(),
        };
        out.sanitize();
        out
    }

    /// The settings as a settings file has them (`from_json` reads them back the same).
    pub fn to_json(&self) -> Value {
        let mut o = self.extra.clone();
        let mut put = |k: &str, v: Value| {
            o.insert(k.to_string(), v);
        };
        put("preset", json!(self.preset));
        put("image", json!(self.image));
        for (k, v) in [
            ("fps", self.fps), ("speed", self.speed), ("duration", self.duration), ("lead", self.lead), ("shift", self.shift), ("tail", self.tail),
            ("disappear", self.disappear), ("fade_in", self.fade_in), ("fade_out", self.fade_out), ("color_strength", self.color_strength),
            ("sl_cs", self.sl_cs), ("sl_ar", self.sl_ar), ("sl_soft", self.sl_soft), ("sl_tight", self.sl_tight), ("sl_thick", self.sl_thick),
            ("sl_alpha", self.sl_alpha), ("sl_overlap", self.sl_overlap), ("outline_w", self.outline_w), ("outline_opacity", self.outline_opacity),
            ("shadow_dx", self.shadow_dx), ("shadow_dy", self.shadow_dy), ("shadow_blur", self.shadow_blur), ("shadow_opacity", self.shadow_opacity),
        ] {
            put(k, num(v));
        }
        for (k, v) in [("width", self.width), ("height", self.height), ("copies", self.copies)] {
            put(k, json!(v));
        }
        for (k, v) in [
            ("pingpong", self.pingpong), ("color_on", self.color_on), ("no_loop", self.no_loop), ("outline_on", self.outline_on), ("shadow_on", self.shadow_on),
            ("deband_on", self.deband_on), ("hires", self.hires),
        ] {
            put(k, json!(v));
        }
        put("window_mode", json!(if self.clamp_mode { "clamp" } else { "shift" }));
        put("outline_color", json!(hex(self.outline_color)));
        put("shadow_color", json!(hex(self.shadow_color)));
        put("export", json!(self.export));
        put("color_keys", Value::Array(self.color_keys.iter().map(|k| json!([time(k.t), hex(k.v), k.ease])).collect()));
        let props = PROPS.iter().zip(&self.props).map(|(n, keys)| (n.to_string(), Value::Array(keys.iter().map(|k| json!([time(k.t), num(k.v), k.ease])).collect())));
        put("props", Value::Object(props.collect()));
        Value::Object(o)
    }

    /// Keeps the settings in the ranges they can be made in.
    pub fn sanitize(&mut self) {
        self.fps = self.fps.clamp(1.0, MAX_FPS);
        self.width = self.width.clamp(1, 2048);
        self.height = self.height.clamp(1, 2048);
        self.copies = self.copies.max(1);
    }

    pub fn prop(&self, name: &str) -> &NumKeys {
        &self.props[PROPS.iter().position(|p| *p == name).expect("known property")]
    }

    pub fn is_seamless(&self) -> bool {
        self.preset == SEAMLESS
    }

    /// Length of the animation as designed, in ms: the last keyframe time, at least 500 ms.
    pub fn design_length(&self) -> f32 {
        let m = self.props.iter().map(|p| keys::max_time(p)).fold(keys::max_time(&self.color_keys), f32::max);
        m.max(500.0)
    }

    /// How long the animation really runs: design length divided by speed.
    pub fn real_length(&self) -> f32 {
        self.design_length() / self.speed.max(0.05)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every preset, and every effect applied to the startup settings, reads back the same from what it writes.
    #[test]
    fn settings_read_back_what_they_write() {
        let mut all = vec![crate::presets::default_settings(), crate::presets::base_settings()];
        for name in crate::presets::effect_names() {
            let mut v = crate::presets::default_settings();
            crate::presets::apply_effect(&mut v, &name);
            all.push(v);
        }
        for v in all {
            let s = Settings::from_json(&v);
            assert_eq!(Settings::from_json(&s.to_json()), s, "{}", s.preset);
        }
    }

    /// A file of the Python tool keeps what this program does not know, and older forms are read as what they mean.
    #[test]
    fn python_files_keep_their_keys_and_old_forms() {
        let v = json!({
            "preset": "Seamless line (CS-matched)",
            "some_python_key": [1, 2, 3],
            "color_start": "#102030",
            "color_end": "#ffffff",
            "fps": 5000,
            "width": 0,
            "window_mode": "clamp",
            "props": { "x": [0.25, 0.75, "ease-in"] }
        });
        let s = Settings::from_json(&v);
        assert_eq!(s.preset, SEAMLESS);
        assert_eq!((s.fps, s.width), (MAX_FPS, 1));
        assert!(s.clamp_mode);
        assert_eq!(s.color_keys[0].v, [16.0, 32.0, 48.0]);
        assert_eq!(s.prop("x").len(), 2);
        assert_eq!(s.prop("x")[0].ease, "ease-in");
        let out = s.to_json();
        assert_eq!(out["some_python_key"], json!([1, 2, 3]));
        assert_eq!(out["color_start"], json!("#102030"));
        assert_eq!(out["window_mode"], json!("clamp"));
        assert_eq!(out["props"]["x"], json!([[0.0, 0.25, "ease-in"], ["end", 0.75, "linear"]]));
        assert_eq!(out["color_keys"][0], json!([0.0, "#102030", "linear"]));
        assert_eq!(out["width"], json!(1));
        assert_eq!(out["sl_alpha"], json!(0.9));
    }
}
