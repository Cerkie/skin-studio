//! Editor state: edit operations on the settings, history on disk, and the models the UI shows.
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use engine::keys::{Key, KeyTime};
use engine::presets;
use engine::settings::Settings;

pub const PROPS: [(&str, &str); 7] = [
    ("x", "Position (0-1)"),
    ("y", "Y offset (px)"),
    ("sx", "Scale X (width)"),
    ("sy", "Scale Y (height)"),
    ("rot", "Rotation (deg)"),
    ("alpha", "Opacity"),
    ("blur", "Blur (px)"),
];

/// A number as a field shows it: whole numbers without a point, others with up to four decimals.
pub fn fmt_num(f: f64) -> String {
    if (f - f.round()).abs() < 1e-9 {
        format!("{}", f.round() as i64)
    } else {
        let s = format!("{:.4}", f);
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

/// A key's time as a field shows it.
pub fn fmt_time(t: KeyTime) -> String {
    match t {
        KeyTime::Ms(ms) => fmt_num(ms as f64),
        KeyTime::End => "end".into(),
    }
}

fn parse_time(t: &str) -> Option<KeyTime> {
    let t = t.trim();
    if t.eq_ignore_ascii_case("end") {
        return Some(KeyTime::End);
    }
    t.parse::<f32>().ok().map(KeyTime::Ms)
}

/// Changes one key of a motion property from what a field produced: its time (0), value (1) or easing (2).
pub fn edit_key(s: &mut Settings, id: &str, idx: usize, field: i32, text: &str) {
    let Some(p) = engine::settings::PROPS.iter().position(|p| *p == id) else { return };
    let Some(k) = s.props[p].get_mut(idx) else { return };
    match field {
        0 => {
            if let Some(t) = parse_time(text) {
                k.t = t;
            }
        }
        1 => {
            if let Ok(v) = text.trim().parse::<f32>() {
                k.v = v;
            }
        }
        _ => k.ease = text.to_string(),
    }
}

/// The same for a colour key; its value is a hex code.
pub fn edit_color(s: &mut Settings, idx: usize, field: i32, text: &str) {
    let Some(k) = s.color_keys.get_mut(idx) else { return };
    match field {
        0 => {
            if let Some(t) = parse_time(text) {
                k.t = t;
            }
        }
        1 => {
            if let Some(c) = hex_to_rgb(text) {
                k.v = c.map(|x| x as f32);
            }
        }
        _ => k.ease = text.to_string(),
    }
}

pub fn add_color(s: &mut Settings) {
    let last_t = s.color_keys.iter().filter_map(|k| if let KeyTime::Ms(t) = k.t { Some(t) } else { None }).fold(0.0, f32::max);
    let last_c = s.color_keys.last().map(|k| k.v).unwrap_or([255.0; 3]);
    s.color_keys.push(Key { t: KeyTime::Ms(last_t + 100.0), v: last_c, ease: "linear".into() });
    s.color_keys.sort_by(|a, b| a.t.at(f32::MAX).total_cmp(&b.t.at(f32::MAX)));
}

pub fn remove_color(s: &mut Settings, idx: usize) {
    if s.color_keys.len() > 1 && idx < s.color_keys.len() {
        s.color_keys.remove(idx);
    }
}

pub fn hex_to_rgb(h: &str) -> Option<[u8; 3]> {
    let h = h.trim().trim_start_matches('#');
    if h.len() != 6 {
        return None;
    }
    Some([u8::from_str_radix(&h[0..2], 16).ok()?, u8::from_str_radix(&h[2..4], 16).ok()?, u8::from_str_radix(&h[4..6], 16).ok()?])
}

/// Switching the source also switches to its natural canvas.
pub fn set_source(s: &mut Settings, name: &str) {
    s.preset = name.to_string();
    if name == engine::settings::SEAMLESS {
        (s.width, s.height) = (128, 32);
    } else if name != "Custom image..." {
        (s.width, s.height) = engine::sources::default_canvas(name);
    }
}

// ---------------------------------------------------------------------------------------------------- history
#[derive(Clone, Debug)]
pub struct HistoryEntry {
    pub id: String,
    pub name: String,
    pub when: String,
    pub settings: Settings,
}

pub fn history_dir(config_dir: &Path) -> PathBuf {
    config_dir.join("history")
}

pub fn history_list(config_dir: &Path) -> Vec<HistoryEntry> {
    let mut out = Vec::new();
    let Ok(rd) = std::fs::read_dir(history_dir(config_dir)) else { return out };
    for e in rd.flatten() {
        let p = e.path();
        if p.extension().is_none_or(|x| x != "json") {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&p) else { continue };
        let Ok(v) = serde_json::from_str::<Value>(&text) else { continue };
        let settings = Settings::from_json(&v["settings"]);
        out.push(HistoryEntry {
            id: p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default(),
            name: v["name"].as_str().unwrap_or("settings").to_string(),
            when: v["saved"].as_str().unwrap_or("").to_string(),
            settings,
        });
    }
    out.sort_by(|a, b| b.id.cmp(&a.id));
    out
}

pub fn history_add(config_dir: &Path, settings: &Settings, name: Option<String>) {
    let dir = history_dir(config_dir);
    let _ = std::fs::create_dir_all(&dir);
    let now = chrono::Local::now();
    let id = now.format("%Y%m%d-%H%M%S-%3f").to_string();
    let entry = json!({
        "name": name.unwrap_or_else(|| presets::summary(settings)),
        "saved": now.format("%Y-%m-%d %H:%M").to_string(),
        "settings": settings.to_json(),
    });
    let _ = std::fs::write(dir.join(format!("{id}.json")), serde_json::to_string_pretty(&entry).unwrap_or_default());
    // keep the newest 200
    let all = history_list(config_dir);
    for e in all.iter().skip(200) {
        let _ = std::fs::remove_file(dir.join(format!("{}.json", e.id)));
    }
}

pub fn history_delete(config_dir: &Path, id: &str) {
    let _ = std::fs::remove_file(history_dir(config_dir).join(format!("{id}.json")));
}
