//! Where things live on each platform, and the saved choices.
use std::path::{Path, PathBuf};

fn env_path(name: &str) -> Option<PathBuf> {
    std::env::var_os(name).map(PathBuf::from)
}

fn home() -> Option<PathBuf> {
    env_path("HOME").or_else(|| env_path("USERPROFILE"))
}

/// Where osu!stable is installed, as osu!stable itself records it: the program its `.osz` files open with (it can be installed
/// anywhere, not only in the default folder).
#[cfg(windows)]
fn registry_stable_dir() -> Option<PathBuf> {
    use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_CLASSES_ROOT, RRF_RT_REG_SZ};
    for key in ["osustable.File.osz\\Shell\\Open\\Command", "osustable.File.osk\\Shell\\Open\\Command"] {
        let k: Vec<u16> = key.encode_utf16().chain(std::iter::once(0)).collect();
        let mut buf = vec![0u16; 2048];
        let mut len = (buf.len() * 2) as u32;
        // SAFETY: the key is NUL terminated and `len` is the size of `buf` in bytes
        let r = unsafe { RegGetValueW(HKEY_CLASSES_ROOT, k.as_ptr(), std::ptr::null(), RRF_RT_REG_SZ, std::ptr::null_mut(), buf.as_mut_ptr().cast(), &mut len) };
        if r != 0 {
            continue;
        }
        let cmd = String::from_utf16_lossy(&buf[..(len as usize / 2).saturating_sub(1)]);
        // "C:\\osu!\\osu!.exe" "%1"
        let exe = match cmd.strip_prefix('"') {
            Some(rest) => rest.split('"').next().unwrap_or(""),
            None => cmd.split_whitespace().next().unwrap_or(""),
        };
        if let Some(dir) = std::path::Path::new(exe).parent().filter(|d| d.is_dir()) {
            return Some(dir.to_path_buf());
        }
    }
    None
}

/// osu!stable's install folders that exist, most likely first: OSU_STABLE_DIR, the one osu!stable registered, the folder above the
/// chosen Songs folder, and the usual places (Windows, Wine).
pub fn stable_dirs(songs: &str) -> Vec<PathBuf> {
    let mut c: Vec<PathBuf> = Vec::new();
    if let Some(p) = env_path("OSU_STABLE_DIR") {
        c.push(p);
    }
    #[cfg(windows)]
    c.extend(registry_stable_dir());
    if !songs.is_empty() {
        c.extend(std::path::Path::new(songs).parent().map(|p| p.to_path_buf()));
    }
    if cfg!(windows) {
        if let Some(l) = env_path("LOCALAPPDATA") {
            c.push(l.join("osu!"));
        }
    }
    if let Some(h) = home() {
        for rel in [".local/share/osu-wine/osu!", ".local/share/osu-wine/OSU", "osu!", ".osu"] {
            c.push(h.join(rel));
        }
    }
    let mut out: Vec<PathBuf> = Vec::new();
    for d in c {
        let is_stable = d.join("osu!.exe").is_file() || d.join("Skins").is_dir() || d.join("Songs").is_dir();
        if is_stable && !out.iter().any(|o| o == &d) {
            out.push(d);
        }
    }
    out
}

/// The Songs folder of an osu!stable install: the `BeatmapDirectory` of its `osu!.<user>.cfg` when it was moved, else `Songs`.
pub fn stable_songs(dir: &std::path::Path) -> PathBuf {
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_lowercase();
            if !(name.starts_with("osu!.") && name.ends_with(".cfg")) {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(e.path()) else { continue };
            for line in text.lines() {
                if let Some((k, v)) = line.split_once('=') {
                    if k.trim().eq_ignore_ascii_case("BeatmapDirectory") && !v.trim().is_empty() {
                        let p = PathBuf::from(v.trim());
                        return if p.is_absolute() { p } else { dir.join(p) };
                    }
                }
            }
        }
    }
    dir.join("Songs")
}

/// osu!stable's Songs folder, if it can be found.
pub fn default_songs() -> Option<PathBuf> {
    let mut c: Vec<PathBuf> = Vec::new();
    if let Some(p) = env_path("OSU_SONGS") {
        c.push(p);
    }
    c.extend(stable_dirs("").iter().map(|d| stable_songs(d)));
    if let Some(h) = home() {
        c.push(h.join(".local/share/osu/Songs"));
    }
    c.into_iter().find(|p| p.is_dir())
}

/// The newest skin export (`.osk`) from lazer or folder in stable's Skins directory, used as a starting point for
/// the hit sounds.
pub fn detect_skin() -> Option<PathBuf> {
    let mut best: Option<(std::time::SystemTime, PathBuf)> = None;
    for d in skin_dirs("") {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            let ok = p.extension().is_some_and(|x| x.eq_ignore_ascii_case("osk")) || (p.is_dir() && p.join("skin.ini").exists());
            if !ok {
                continue;
            }
            let t = e.metadata().and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH);
            if best.as_ref().is_none_or(|(bt, _)| t > *bt) {
                best = Some((t, p));
            }
        }
    }
    best.map(|(_, p)| p)
}

pub fn config_dir() -> Option<PathBuf> {
    if cfg!(windows) {
        Some(env_path("APPDATA")?.join("skin-studio"))
    } else {
        Some(env_path("XDG_CONFIG_HOME").or_else(|| home().map(|h| h.join(".config")))?.join("skin-studio"))
    }
}

fn config_file() -> Option<PathBuf> {
    Some(config_dir()?.join("config.json"))
}

/// The skins of osu!lazer's own database, by the folder they are copied into when one is picked (it does not exist before).
static LAZER_SKINS: std::sync::Mutex<Vec<(PathBuf, PathBuf, game::realm::LazerSkin)>> = std::sync::Mutex::new(Vec::new());

fn lazer_skins() -> Vec<(String, PathBuf)> {
    use std::hash::{Hash, Hasher};
    let Some(dir) = game::realm::lazer_dir() else { return Vec::new() };
    let Ok(mut skins) = game::realm::read_skins(&dir) else { return Vec::new() };
    skins.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    let mut reg = LAZER_SKINS.lock().unwrap();
    reg.clear();
    let mut out = Vec::new();
    for s in skins {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        let mut files = s.files.clone();
        files.sort();
        files.hash(&mut h);
        let safe: String = s.name.chars().map(|c| if c.is_alphanumeric() || c == ' ' || c == '-' { c } else { '_' }).take(40).collect();
        let folder = std::env::temp_dir().join("skinstudio").join("lazer-skins").join(format!("{}-{:08x}", safe.trim(), h.finish() as u32));
        out.push((format!("{} (osu!lazer)", s.name), folder.clone()));
        reg.push((folder, dir.clone(), s));
    }
    out
}

/// Make sure the folder of a skin picked from osu!lazer's database exists (copying its files there the first time).
pub fn ensure_skin(path: &std::path::Path) -> Result<(), String> {
    let reg = LAZER_SKINS.lock().unwrap();
    match reg.iter().find(|(f, _, _)| f == path) {
        Some((f, dir, s)) => game::realm::materialize_skin(dir, s, f),
        None => Ok(()),
    }
}

/// A skin of osu!lazer's database that has not been copied out yet: what has to be copied (file in lazer's store, where it goes), so
/// it can be opened at once and copied in the background. `None` for any other skin, or one copied before.
pub fn skin_copy_plan(path: &std::path::Path) -> Option<Vec<(PathBuf, PathBuf)>> {
    let reg = LAZER_SKINS.lock().unwrap();
    let (f, dir, s) = reg.iter().find(|(f, _, _)| f == path)?;
    (!game::realm::skin_copied(f)).then(|| game::realm::skin_copy_jobs(dir, s, f))
}

/// The folders skins are kept in: lazer's exports and the Skins folder of every osu!stable install found.
fn skin_dirs(songs: &str) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(a) = env_path("APPDATA") {
        dirs.push(a.join("osu").join("exports"));
    }
    if let Some(h) = home() {
        dirs.push(h.join(".local/share/osu/exports"));
    }
    dirs.extend(stable_dirs(songs).into_iter().map(|d| d.join("Skins")));
    dirs
}

/// Where an .osk is usually saved, those of them that exist: osu!lazer's exports folder, the desktop, downloads.
pub fn osk_places() -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    for d in [env_path("APPDATA").map(|a| a.join("osu").join("exports")), home().map(|h| h.join(".local/share/osu/exports"))].into_iter().flatten() {
        out.push(("osu!lazer exports".to_string(), d));
    }
    if let Some(h) = home() {
        out.push(("Desktop".into(), h.join("Desktop")));
        out.push(("Downloads".into(), h.join("Downloads")));
    }
    out.retain(|(_, p)| p.is_dir());
    out
}

/// Where a skin of the list comes from, in a word, from where it is (no disk access): one of osu!lazer's own (copied out of its
/// database), an export of lazer's, one of an osu!stable Skins folder, or one opened from anywhere else.
pub fn skin_source(path: &str) -> &'static str {
    let p = std::path::Path::new(path);
    let name = |p: Option<&std::path::Path>| p.and_then(|p| p.file_name()).map(|n| n.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    let parent = p.parent();
    if name(parent) == "lazer-skins" && p.starts_with(std::env::temp_dir()) {
        "lazer"
    } else if name(parent) == "exports" && name(parent.and_then(|q| q.parent())) == "osu" {
        "lazer export"
    } else if name(parent) == "skins" {
        "stable"
    } else {
        "imported"
    }
}

/// Every skin we can find: lazer's own, then lazer exports and stable Skins folders, newest first. `songs` is the chosen Songs folder
/// (the osu!stable install above it is searched too).
pub fn detect_skins(songs: &str) -> Vec<(String, PathBuf)> {
    let mut found: Vec<(std::time::SystemTime, String, PathBuf)> = Vec::new();
    for d in skin_dirs(songs) {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            let is_osk = p.extension().is_some_and(|x| x.eq_ignore_ascii_case("osk"));
            let is_dir = p.is_dir() && p.join("skin.ini").exists();
            if !(is_osk || is_dir) {
                continue;
            }
            let label = if is_osk { p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default() } else { p.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default() };
            let t = e.metadata().and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH);
            found.push((t, label, p));
        }
    }
    found.sort_by(|a, b| b.0.cmp(&a.0));
    // the skins of the game itself first: they are the ones in use
    let mut all = lazer_skins();
    all.extend(found.into_iter().map(|(_, l, p)| (l, p)));
    all
}

/// The top of the star rating range a random map is picked from; a maximum this high means no upper limit.
pub const STARS_NO_MAX: f32 = 15.0;

/// The range of star ratings a random map may have, as the library pickers take it (`None`: any map).
pub fn star_range(min: f32, max: f32) -> Option<(f32, f32)> {
    let max = if max >= STARS_NO_MAX { f32::INFINITY } else { max };
    (min > 0.0 || max.is_finite()).then_some((min, max))
}

/// `random` / `random:SEED` picks a map from the library (with a star rating in `stars`, when given), anything else is a path to an
/// .osu file.
pub fn resolve_map(spec: &str, songs: Option<&str>, library: &str, stars: Option<(f32, f32)>) -> Result<PathBuf, String> {
    if let Some(rest) = spec.strip_prefix("random") {
        let seed = rest.trim_start_matches(':').parse().unwrap_or_else(|_| std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(1));
        // lazer's own library (read from its Realm database) unless stable was asked for
        if library != "stable" {
            if let Some(dir) = game::realm::lazer_dir() {
                match game::realm::random_map(&dir, seed, stars) {
                    Ok(p) => return Ok(p),
                    Err(e) if library == "lazer" => return Err(e),
                    Err(_) => {} // automatic: fall back to the stable Songs folder
                }
            }
            if library == "lazer" {
                return Err("osu!lazer's data folder was not found (set OSU_LAZER_DIR to it).".into());
            }
        }
        let songs: PathBuf = songs.map(PathBuf::from).or_else(default_songs).ok_or("No Songs folder found: choose it, or pick a .osu, .osz or .olz file in the Preview section.")?;
        match stars {
            None => game::library::random_map(&songs, seed, None).map(|(p, _)| p),
            Some(range) => {
                // the star ratings come from osu!stable's own list of its maps
                let db = stable_dirs(&songs.to_string_lossy()).into_iter().map(|d| d.join("osu!.db")).find(|p| p.is_file());
                let db = db.ok_or("Picking random maps by star rating needs osu!stable's osu!.db, which was not found.")?;
                game::library::random_map(&songs, seed, Some((range, &db))).map(|(p, _)| p)
            }
        }
    } else {
        let p = PathBuf::from(spec);
        let is_archive = p.extension().is_some_and(|e| e.eq_ignore_ascii_case("osz") || e.eq_ignore_ascii_case("olz"));
        if is_archive {
            game::library::open_archive(&p)
        } else {
            Ok(p)
        }
    }
}

/// The star rating of a map (no mods), as osu!lazer or osu!stable worked it out, when either library has it.
pub fn map_stars(osu: &Path, songs: &str) -> Option<f32> {
    if let Some(s) = game::realm::lazer_dir().and_then(|dir| game::realm::stars_of(&dir, osu)) {
        return Some(s);
    }
    let songs_dir = if songs.is_empty() { default_songs()? } else { PathBuf::from(songs) };
    let db = stable_dirs(&songs_dir.to_string_lossy()).into_iter().map(|d| d.join("osu!.db")).find(|p| p.is_file())?;
    game::library::stars_in_osu_db(&db, &songs_dir, osu)
}

#[derive(Clone, Debug)]
pub struct Config {
    pub settings: String,
    /// "argon", "argon-pro" or a skin path
    pub skin: String,
    pub sound_skin: String,
    /// "random" or an .osu path
    pub map: String,
    pub songs: String,
    pub volume: f32,
    /// Audio is off until the user turns it on.
    pub muted: bool,
    /// Music offset in ms (positive = the song comes later than the map).
    pub offset_ms: f32,
    pub cursor_scale: f32,
    pub hit_lighting: bool,
    /// The cursor (and its trail) of the gameplay preview is drawn.
    pub show_cursor: bool,
    /// The skin editor keeps the picture where it is on the screen when going between a picture's 1x and @2x (the zoom doubles or
    /// halves with it), so the two can be compared.
    pub pair_zoom: bool,
    /// Saving an @2x picture in the skin editor also writes its 1x (area-averaged to half the size), so the two never drift apart.
    pub save_1x: bool,
    pub snake_in: bool,
    pub snake_out: bool,
    pub speed: f32,
    /// Where random maps come from: "auto", "lazer" or "stable".
    pub library: String,
    /// The motion dock: open or folded, and how tall.
    pub dock_open: bool,
    pub dock_height: f32,
    /// How big the interface is, as a factor of the system's scaling (1 = 100%).
    pub ui_scale: f32,
    /// Optional CS/AR overrides and HR/HD mod previews for the live gameplay preview.
    pub cs_override_on: bool,
    pub cs_override: f32,
    pub ar_override_on: bool,
    pub ar_override: f32,
    pub mod_hr: bool,
    pub mod_hd: bool,
    /// The star ratings a random map (F2) is picked from: `stars_min` up (0 = any), up to `stars_max` (`STARS_NO_MAX` and up = no
    /// upper limit).
    pub stars_min: f32,
    pub stars_max: f32,
    /// Add the offset worked out from each map's music to the music offset (`preview_window::sync`; on by default).
    pub auto_offset: bool,
    /// The panel on the left (the settings of the Followpoints tab and the pages of the skin editor): shown or folded away.
    pub panel_open: bool,
    /// The welcome card has been read and closed (it shows on the first start).
    pub welcomed: bool,
    /// Of a map's beatmap skin, the preview uses its own colors (combo colors, slider border and slider body; on by default) and its
    /// own hitsounds (off by default).
    pub map_colors: bool,
    pub map_hitsounds: bool,
    /// How loud the music and the hit sounds are, each against the volume (0 to 1), and whether the map's own hit sound volumes
    /// count (off: every hit sound at full volume).
    pub music_volume: f32,
    pub hit_volume: f32,
    pub map_hit_volumes: bool,
    /// The size of the animation preview in the motion editor (screen pixels per pixel of the animation).
    pub anim_zoom: f32,
    /// How the map browser is sorted (the name of a `maps::Sort`).
    pub map_sort: String,
    /// The map browser's order turned round.
    pub map_sort_reverse: bool,
    /// The export window: the folders exported to last (newest first), and its options (remove the frames an earlier, longer
    /// animation left behind; write the frame rate into skin.ini; open the folder afterwards).
    pub export_recent: Vec<String>,
    pub export_clean: bool,
    pub export_set_fps: bool,
    pub export_open: bool,
    /// The same for packing a skin into an .osk: the folders packed into last, and whether the .osk is then opened in osu!.
    pub osk_recent: Vec<String>,
    pub osk_import: bool,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            settings: String::new(),
            skin: "argon".into(),
            sound_skin: detect_skin().map(|p| p.to_string_lossy().to_string()).unwrap_or_default(),
            map: "random".into(),
            songs: default_songs().map(|p| p.to_string_lossy().to_string()).unwrap_or_default(),
            volume: 0.10,
            muted: true,
            offset_ms: 0.0,
            cursor_scale: 1.0,
            hit_lighting: false,
            show_cursor: true,
            pair_zoom: true,
            save_1x: true,
            snake_in: true,
            snake_out: true,
            speed: 1.0,
            library: "auto".into(),
            // a first start shows the gameplay and the settings; the motion editor is one click away
            dock_open: false,
            dock_height: 360.0,
            ui_scale: 1.0,
            cs_override_on: false,
            cs_override: 4.0,
            ar_override_on: false,
            ar_override: 9.0,
            mod_hr: false,
            mod_hd: false,
            stars_min: 0.0,
            stars_max: STARS_NO_MAX,
            auto_offset: true,
            panel_open: true,
            welcomed: false,
            map_colors: true,
            map_hitsounds: false,
            music_volume: 1.0,
            hit_volume: 1.0,
            map_hit_volumes: true,
            anim_zoom: 1.0,
            map_sort: "title".into(),
            map_sort_reverse: false,
            export_recent: Vec::new(),
            export_clean: true,
            export_set_fps: false,
            export_open: false,
            osk_recent: Vec::new(),
            osk_import: false,
        }
    }
}

impl Config {
    pub fn load() -> Config {
        let mut c = Config::default();
        // tests start from the defaults, whatever the real configuration holds
        if cfg!(test) {
            return c;
        }
        let Some(text) = config_file().and_then(|f| std::fs::read_to_string(f).ok()) else { return c };
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else { return c };
        let s = |k: &str, d: &mut String| {
            if let Some(x) = v.get(k).and_then(|x| x.as_str()) {
                *d = x.to_string();
            }
        };
        s("settings", &mut c.settings);
        s("skin", &mut c.skin);
        s("sound_skin", &mut c.sound_skin);
        s("map", &mut c.map);
        s("songs", &mut c.songs);
        s("library", &mut c.library);
        if let Some(x) = v.get("volume").and_then(|x| x.as_f64()) {
            c.volume = (x as f32).clamp(0.0, 1.0);
        }
        if let Some(b) = v.get("muted").and_then(|x| x.as_bool()) {
            c.muted = b;
        }
        if let Some(x) = v.get("offset_ms").and_then(|x| x.as_f64()) {
            c.offset_ms = (x as f32).clamp(-1000.0, 1000.0);
        }
        if let Some(x) = v.get("cursor_scale").and_then(|x| x.as_f64()) {
            c.cursor_scale = (x as f32).clamp(0.3, 3.0);
        }
        for (k, d) in [("show_cursor", &mut c.show_cursor), ("pair_zoom", &mut c.pair_zoom), ("save_1x", &mut c.save_1x)] {
            if let Some(b) = v.get(k).and_then(|x| x.as_bool()) {
                *d = b;
            }
        }
        if let Some(b) = v.get("hit_lighting").and_then(|x| x.as_bool()) {
            c.hit_lighting = b;
        }
        if let Some(b) = v.get("snake_in").and_then(|x| x.as_bool()) {
            c.snake_in = b;
        }
        if let Some(b) = v.get("snake_out").and_then(|x| x.as_bool()) {
            c.snake_out = b;
        }
        if let Some(x) = v.get("speed").and_then(|x| x.as_f64()) {
            c.speed = (x as f32).clamp(0.1, 2.0);
        }
        if let Some(b) = v.get("dock_open").and_then(|x| x.as_bool()) {
            c.dock_open = b;
        }
        if let Some(b) = v.get("panel_open").and_then(|x| x.as_bool()) {
            c.panel_open = b;
        }
        // (the older "map_slider_body" switch was only the slider body; the new one starts on)
        if let Some(b) = v.get("map_colors").and_then(|x| x.as_bool()) {
            c.map_colors = b;
        }
        for (key, slot) in [("music_volume", &mut c.music_volume), ("hit_volume", &mut c.hit_volume)] {
            if let Some(x) = v.get(key).and_then(|x| x.as_f64()) {
                *slot = (x as f32).clamp(0.0, 1.0);
            }
        }
        if let Some(b) = v.get("map_hit_volumes").and_then(|x| x.as_bool()) {
            c.map_hit_volumes = b;
        }
        if let Some(b) = v.get("map_hitsounds").and_then(|x| x.as_bool()) {
            c.map_hitsounds = b;
        }
        if let Some(x) = v.get("map_sort").and_then(|x| x.as_str()) {
            c.map_sort = x.to_string();
        }
        if let Some(b) = v.get("map_sort_reverse").and_then(|x| x.as_bool()) {
            c.map_sort_reverse = b;
        }
        if let Some(x) = v.get("anim_zoom").and_then(|x| x.as_f64()) {
            c.anim_zoom = (x as f32).clamp(0.25, 16.0);
        }
        // a config from before the welcome card existed belongs to someone who already knows their way around
        c.welcomed = v.get("welcomed").and_then(|x| x.as_bool()).unwrap_or(true);
        if let Some(x) = v.get("dock_height").and_then(|x| x.as_f64()) {
            c.dock_height = (x as f32).clamp(300.0, 900.0);
        }
        if let Some(x) = v.get("ui_scale").and_then(|x| x.as_f64()) {
            // (below 0.5 is the automatic size of older versions)
            c.ui_scale = if x >= 0.5 { ((x as f32).clamp(0.5, 2.0) * 10.0).round() / 10.0 } else { 1.0 };
        }
        if let Some(b) = v.get("cs_override_on").and_then(|x| x.as_bool()) {
            c.cs_override_on = b;
        }
        if let Some(x) = v.get("cs_override").and_then(|x| x.as_f64()) {
            c.cs_override = (x as f32).clamp(0.0, 10.0);
        }
        if let Some(b) = v.get("ar_override_on").and_then(|x| x.as_bool()) {
            c.ar_override_on = b;
        }
        if let Some(x) = v.get("stars_min").and_then(|x| x.as_f64()) {
            c.stars_min = (x as f32).clamp(0.0, STARS_NO_MAX);
        }
        if let Some(x) = v.get("stars_max").and_then(|x| x.as_f64()) {
            c.stars_max = (x as f32).clamp(c.stars_min, STARS_NO_MAX);
        }
        if let Some(b) = v.get("auto_offset").and_then(|x| x.as_bool()) {
            c.auto_offset = b;
        }
        if let Some(x) = v.get("ar_override").and_then(|x| x.as_f64()) {
            c.ar_override = (x as f32).clamp(0.0, 11.0);
        }
        if let Some(b) = v.get("mod_hr").and_then(|x| x.as_bool()) {
            c.mod_hr = b;
        }
        if let Some(b) = v.get("mod_hd").and_then(|x| x.as_bool()) {
            c.mod_hd = b;
        }
        for (k, d) in [("export_recent", &mut c.export_recent), ("osk_recent", &mut c.osk_recent)] {
            if let Some(a) = v.get(k).and_then(|x| x.as_array()) {
                *d = a.iter().filter_map(|x| x.as_str().map(String::from)).collect();
            }
        }
        for (k, d) in [("export_clean", &mut c.export_clean), ("export_set_fps", &mut c.export_set_fps), ("export_open", &mut c.export_open), ("osk_import", &mut c.osk_import)] {
            if let Some(b) = v.get(k).and_then(|x| x.as_bool()) {
                *d = b;
            }
        }
        c
    }

    pub fn save(&self) {
        // tests must never touch the real configuration
        if cfg!(test) {
            return;
        }
        let Some(f) = config_file() else { return };
        if let Some(d) = f.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        let v = serde_json::json!({ "settings": self.settings, "skin": self.skin, "sound_skin": self.sound_skin, "map": self.map, "songs": self.songs, "volume": self.volume, "muted": self.muted, "music_volume": self.music_volume, "hit_volume": self.hit_volume, "map_hit_volumes": self.map_hit_volumes, "offset_ms": self.offset_ms, "auto_offset": self.auto_offset, "cursor_scale": self.cursor_scale, "show_cursor": self.show_cursor, "hit_lighting": self.hit_lighting, "snake_in": self.snake_in, "snake_out": self.snake_out, "speed": self.speed, "library": self.library, "dock_open": self.dock_open, "dock_height": self.dock_height, "ui_scale": self.ui_scale, "cs_override_on": self.cs_override_on, "cs_override": self.cs_override, "ar_override_on": self.ar_override_on, "ar_override": self.ar_override, "mod_hr": self.mod_hr, "mod_hd": self.mod_hd, "stars_min": self.stars_min, "stars_max": self.stars_max, "panel_open": self.panel_open, "welcomed": self.welcomed, "map_colors": self.map_colors, "map_hitsounds": self.map_hitsounds, "anim_zoom": self.anim_zoom, "map_sort": self.map_sort, "map_sort_reverse": self.map_sort_reverse, "export_recent": self.export_recent, "export_clean": self.export_clean, "export_set_fps": self.export_set_fps, "export_open": self.export_open, "osk_recent": self.osk_recent, "osk_import": self.osk_import, "pair_zoom": self.pair_zoom, "save_1x": self.save_1x });
        let _ = std::fs::write(f, serde_json::to_string_pretty(&v).unwrap_or_default());
    }
}

#[cfg(test)]
mod lazer_skin_tests {
    #[test]
    #[ignore]
    fn lists_and_copies_the_cerkie_skin() {
        let skins = super::detect_skins("");
        let (label, path) = skins.iter().find(|(l, _)| l.starts_with("Cerkie lazer (may 2026) (osu!lazer)")).expect("skin in the list").clone();
        println!("{label} -> {}", path.display());
        super::ensure_skin(&path).expect("copied");
        println!("copied: {} files, cursor1@2x: {}", std::fs::read_dir(&path).unwrap().count(), path.join("cursor1@2x.png").is_file());
    }
}
