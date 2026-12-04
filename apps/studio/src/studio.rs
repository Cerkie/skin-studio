//! Editor state and everything that happens to it that is not drawing: settings edits, background jobs (frame
//! generation, loading maps, rasterizing skins, import, export) and their results.
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::Instant;

use engine::atlas::Atlas;
use engine::gen::Frame;
use engine::presets;
use engine::settings::{Settings, SEAMLESS};
use preview_window::session::{self, Session, SessionConfig};
use serde_json::{json, Value};

use crate::paths::{self, Config};
use crate::state::{self, HistoryEntry};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    Animation,
    Timing,
    Look,
    Preview,
}

pub const TABS: [(Tab, &str); 4] = [
    (Tab::Animation, "Animation"),
    (Tab::Timing, "Timing"),
    (Tab::Look, "Look"),
    (Tab::Preview, "Preview"),
];

#[derive(Clone, Copy, Debug)]
pub enum PickKind {
    SkinEditSkin,
    SkinEditSkinFolder,
    SkinEditPicture,
    SkinEditSaveAs,
    OpenSettings,
    SaveSettings,
    CustomImage,
    Skin,
    SkinFolder,
    SoundSkin,
    SoundSkinFolder,
    Map,
    Songs,
    ExportDir,
    ImportDir,
    /// The picture of layer `n` of the element creator, and the font file of a text layer.
    CreatorImage(usize),
    CreatorFont(usize),
}

pub enum Msg {
    SkinResult(u64, Arc<engine::img::Img>, Vec<(usize, usize)>, Arc<crate::skin_editor::Display>),
    /// A thumbnail of a picture of the skin: the list it belongs to, the file, the picture's size, the thumbnail's size and premultiplied RGBA.
    SkinThumb(u64, PathBuf, (u32, u32), [usize; 2], Vec<u8>),
    SkinScanDone(engine::scan::ScanReport),
    SkinReloadFiles { msg: String, modified: Vec<PathBuf>, resolved_downscale: Option<PathBuf> },
    /// The hit sound of the picked skin, found and decoded in the background: (the skin and the sound skin it is for, where it is, the sound).
    LogoSound((String, String), Option<PathBuf>, Option<preview_window::sfx::Clip>),
    Frames { frames: Vec<Frame>, atlas: Arc<Atlas>, fps: f32 },
    /// A map session, built (GPU parts and all) on a worker: the frame only has to show it.
    Loaded(Result<Box<Session>, String>),
    Picked(PickKind, PathBuf),
    /// The list of maps of a library, read in the background for the map browser.
    MapIndex(crate::maps::Lib, Result<Arc<crate::maps::Index>, String>),
    /// A map's background made into a thumbnail for the map browser (size and RGBA), or nothing when it has none that can be read.
    MapThumb(String, Option<([usize; 2], Vec<u8>)>),
    Status(String),
    ImportDone(Result<engine::analyze::Analysis, String>),
    HistoryChanged,
}

#[derive(Default)]
pub struct ImportState {
    pub folder: String,
    pub fps: String,
    pub result: Option<Value>,
    pub report: String,
    pub running: bool,
}

/// The two halves of the application: making followpoint animations (with the gameplay preview) and editing the pictures of a skin.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Followpoints,
    Skin,
}

pub struct Studio {
    pub mode: Mode,
    pub skin_ed: crate::skin_editor::SkinEditor,
    pub cfg: Config,
    pub settings: Value,
    pub path: Option<PathBuf>,
    pub dirty: bool,
    /// The text in the settings search box.
    pub search: String,
    /// The search box of the panel is shown (it is a button until it is wanted), and wants the keyboard.
    pub search_open: bool,
    pub search_focus: bool,
    pub frames: Vec<Frame>,
    pub fps: f32,
    pub atlas: Option<Arc<Atlas>>,
    /// Bumped whenever `atlas` changes, so the running session can pick it up.
    pub atlas_gen: u64,
    pub skins: Vec<(String, String)>,
    pub tab: Tab,
    /// Text being edited, by field id; refreshed from the settings whenever a box is not focused.
    pub bufs: HashMap<String, String>,
    pub status: String,
    /// The status text the toast last showed, and when it appeared.
    pub status_shown: String,
    pub status_at: std::time::Instant,
    pub regen_pending: bool,
    regen_busy: bool,
    last_regen: Instant,
    pub map_cs_ar: Option<(f32, f32)>,
    pub history: Vec<HistoryEntry>,
    pub hist_confirm: Option<(String, Instant)>,
    pub import: ImportState,
    /// Where the animation card is in its loop (ms), how fast it plays, and the last time it moved.
    pub anim_pos: f32,
    /// The logo in the toolbar: its picture, when it was last pressed (it bounces), the sound player, and the hit sound of the picked skin
    /// (found once per skin and kept).
    pub logo_tex: Option<egui::TextureHandle>,
    /// The size in pixels the logo texture was made for.
    pub logo_px: usize,
    pub logo_pressed: Option<Instant>,
    pub sfx: preview_window::sfx::Sfx,
    logo_sound: Option<((String, String), Option<PathBuf>)>,
    /// The skins whose hit sound is being found in the background.
    logo_warm: Option<(String, String)>,
    skin_folder: std::cell::RefCell<Option<(String, Option<PathBuf>)>>,
    /// The motion editor's selection, zoom and undo history.
    pub motion: crate::motion::MotionState,
    pub anim_speed: f32,
    /// The animation preview: how many screen pixels each pixel of the animation gets (1 = real size). It is kept to what fits.
    pub anim_zoom: f32,
    /// The interface size in use now (a factor of the system's scaling), and the size a slider is being
    /// dragged to (only applied when it is let go: the slider itself grows and shrinks with the interface).
    pub ui_now: f32,
    pub ui_pending: Option<f32>,
    /// The most room the dock leaves the preview (width, height in points); the dock sets it every frame.
    pub anim_limit: (f32, f32),
    pub anim_last: Instant,
    pub anim_scrub: bool,
    pub anim_playing: bool,
    pub anim_tex: Option<egui::TextureHandle>,
    pub anim_idx: usize,
    pub anim_gen: u64,
    pub load_session: bool,
    /// Map time and play state to carry on from when the next session loads (set by the app).
    pub resume: Option<(f32, bool)>,
    /// Pick a new map when the session loads; a skin change keeps the one being played.
    pub reroll_map: bool,
    /// The .osu file the current session is playing.
    pub resolved_map: Option<PathBuf>,
    pub loading: bool,
    pub session_error: String,
    /// The welcome card, opened again from the Guide button.
    pub show_guide: bool,
    /// The tour being shown and its step (`tour.rs`).
    pub tour: Option<(crate::tour::Which, usize)>,
    /// The gameplay preview plays a copy of the skin with an element of the creator in it (`skin_editor::preview_element`): the
    /// copy, and the element's name.
    pub element_preview: Option<(PathBuf, String)>,
    /// The map browser.
    pub maps: crate::maps::Picker,
    /// The export window.
    pub export: crate::export::ExportWin,
    pub tx: Sender<Msg>,
    pub rx: Receiver<Msg>,
    pub ctx: egui::Context,
}

impl Studio {
    pub fn new(ctx: egui::Context) -> Studio {
        let (tx, rx) = channel();
        let cfg = Config::load();
        let skins = paths::detect_skins(&cfg.songs).into_iter().map(|(l, p)| (l, p.to_string_lossy().to_string())).collect();
        let _ = paths::ensure_skin(std::path::Path::new(&cfg.skin)); // a skin of osu!lazer's database, copied out the first time
        let cfg_dock = (cfg.dock_open, cfg.dock_height);
        let cfg_zoom = cfg.anim_zoom;
        let mut s = Studio {
            mode: if std::env::var("SKIN_STUDIO_TAB").is_ok_and(|v| v == "skin") { Mode::Skin } else { Mode::Followpoints },
            skin_ed: Default::default(),
            cfg,
            settings: presets::default_settings(),
            path: None,
            dirty: false,
            search: String::new(),
            search_open: false,
            search_focus: false,
            frames: vec![],
            fps: 60.0,
            atlas: None,
            atlas_gen: 0,
            skins,
            // SKIN_STUDIO_TAB opens a page directly (for checking the UI without clicking through it)
            tab: match std::env::var("SKIN_STUDIO_TAB").unwrap_or_default().as_str() {
                "timing" => Tab::Timing,
                "look" => Tab::Look,
                "preview" => Tab::Preview,
                _ => Tab::Animation,
            },
            bufs: HashMap::new(),
            status: String::new(),
            status_shown: String::new(),
            status_at: std::time::Instant::now(),
            regen_pending: true,
            regen_busy: false,
            last_regen: Instant::now() - std::time::Duration::from_secs(1),
            map_cs_ar: None,
            history: vec![],
            hist_confirm: None,
            import: ImportState::default(),
            anim_pos: 0.0,
            logo_tex: None,
            logo_px: 0,
            logo_pressed: None,
            sfx: preview_window::sfx::Sfx::new(),
            logo_sound: None,
            logo_warm: None,
            skin_folder: Default::default(),
            motion: crate::motion::MotionState::from_config(&cfg_dock),
            anim_speed: 1.0,
            anim_zoom: cfg_zoom,
            ui_now: 1.0,
            ui_pending: None,
            anim_limit: (900.0, 900.0),
            anim_last: Instant::now(),
            anim_scrub: false,
            anim_playing: true,
            anim_tex: None,
            anim_idx: usize::MAX,
            anim_gen: 0,
            load_session: true,
            resume: None,
            reroll_map: true,
            resolved_map: None,
            loading: false,
            session_error: String::new(),
            show_guide: false,
            tour: None,
            element_preview: None,
            maps: Default::default(),
            export: Default::default(),
            tx,
            rx,
            ctx,
        };
        s.skin_ed.pair_zoom = s.cfg.pair_zoom;
        // a settings file on the command line, or the last one used, opens right away
        let first = std::env::args().nth(1).filter(|a| !a.starts_with("--")).or_else(|| {
            let c = s.cfg.settings.clone();
            (!c.is_empty() && Path::new(&c).is_file()).then_some(c)
        });
        if let Some(p) = first {
            match load_settings_file(Path::new(&p)) {
                Ok(v) => {
                    s.settings = v;
                    s.path = Some(PathBuf::from(&p));
                }
                Err(e) => s.status = e,
            }
        }
        s.reload_history();
        if let Ok(m) = std::env::var("STUDIO_MAP") {
            s.cfg.map = m;
        }
        if let Some(i) = std::env::var("STUDIO_TAB").ok().and_then(|v| v.parse::<usize>().ok()) {
            s.tab = TABS[i.min(TABS.len() - 1)].0;
        }
        // for looking at the skin editor without clicking through it: SKIN_STUDIO_EDIT is a skin folder, SKIN_STUDIO_EDIT_PIC part of a name
        if let Ok(dir) = std::env::var("SKIN_STUDIO_EDIT") {
            if s.skin_ed.open_skin(std::path::Path::new(&dir)).is_ok() {
                let (tx0, c0) = (s.tx.clone(), s.ctx.clone());
                s.skin_ed.load_thumbs(&tx0, &c0);
                let pic = std::env::var("SKIN_STUDIO_EDIT_PIC").unwrap_or_default().to_lowercase();
                if let Some(f) = s.skin_ed.files.iter().find(|f| !pic.is_empty() && f.name.to_lowercase().contains(&pic)).map(|f| f.path.clone()) {
                    let (tx, c) = (s.tx.clone(), s.ctx.clone());
                    let _ = s.skin_ed.open_picture(&f, Some((&tx, &c)));
                    if let Ok(v) = std::env::var("SKIN_STUDIO_EDIT_DEBAND") {
                        // "strength,grain"
                        let mut it = v.split(',').map(|x| x.trim().parse::<f32>().unwrap_or(0.0));
                        s.skin_ed.ops = vec![engine::edit::Op::deband(it.next().unwrap_or(0.8), it.next().unwrap_or(0.0))];
                        s.skin_ed.recompute(&tx, &c);
                    }
                    if std::env::var("SKIN_STUDIO_EDIT_OPS").is_ok() {
                        use engine::edit::{Op, Resample};
                        s.skin_ed.ops = vec![Op::Resize { w: 256, h: 256, mode: Resample::Crisp }, Op::Adjust { brightness: 0.0, contrast: 0.1, saturation: 0.2, hue: 20.0 }, Op::deband(0.6, 0.0)];
                        s.skin_ed.recompute(&tx, &c);
                    }
                }
                // SKIN_STUDIO_EDIT_PAGE=pictures|edits|scan|ini|output|create opens that page, SKIN_STUDIO_SCAN=1 scans the skin first, and
                // SKIN_STUDIO_CREATE=n starts the creator on template n of `ElementKind::ALL`
                if std::env::var("SKIN_STUDIO_SCAN").is_ok() {
                    s.skin_ed.scan_report = Some(engine::scan::scan_skin(std::path::Path::new(&dir)));
                    s.skin_ed.folded.insert("missing-open:Hit circles".into());
                }
                if let Some(k) = std::env::var("SKIN_STUDIO_CREATE").ok().and_then(|v| v.parse::<usize>().ok()) {
                    s.skin_ed.creator.select_kind(engine::create::ElementKind::ALL[k.min(engine::create::ElementKind::ALL.len() - 1)], Some(std::path::Path::new(&dir)));
                }
                use crate::skin_editor::SkinPage as P;
                match std::env::var("SKIN_STUDIO_EDIT_PAGE").unwrap_or_default().as_str() {
                    "pictures" => s.skin_ed.page = P::Pictures,
                    "edits" => s.skin_ed.page = P::Edits,
                    "scan" => s.skin_ed.page = P::Scan,
                    "ini" => s.skin_ed.page = P::Ini,
                    "output" => s.skin_ed.page = P::Output,
                    "create" => s.skin_ed.page = P::Create,
                    _ => {}
                }
            }
        }
        // SKIN_STUDIO_LANE=lane,key picks a lane of the motion editor and one of its keys (for checking it without clicking)
        if let Ok(v) = std::env::var("SKIN_STUDIO_LANE") {
            let mut it = v.split(',').map(|x| x.trim().parse::<usize>().unwrap_or(0));
            let (lane, key) = (it.next().unwrap_or(0), it.next());
            s.motion.prop = lane;
            s.motion.curves = std::env::var("SKIN_STUDIO_KEYFRAMES").is_err();
            if let Some(k) = key {
                s.motion.sel = vec![(lane, k)];
            }
        }
        // SKIN_STUDIO_OPEN=guide|maps|export|osk|tour:<timing|motion>[:step] opens that window (for checking it without clicking; osk
        // with SKIN_STUDIO_EDIT)
        let open = std::env::var("SKIN_STUDIO_OPEN").unwrap_or_default();
        match open.as_str() {
            "guide" => s.show_guide = true,
            "maps" => s.maps.open = true,
            "export" => s.export(),
            "osk" => s.export_skin(),
            // tour:timing[:step] or tour:motion[:step]
            t if t.starts_with("tour") => {
                let mut it = t.split(':').skip(1);
                let w = if it.next() == Some("motion") { crate::tour::Which::Motion } else { crate::tour::Which::Timing };
                crate::tour::start(&mut s, w);
                crate::tour::go(&mut s, it.next().and_then(|n| n.parse().ok()).unwrap_or(0));
            }
            _ => {}
        }
        s.warm_logo_sound();
        s
    }

    pub fn reload_history(&mut self) {
        self.history = paths::config_dir().map(|d| state::history_list(&d)).unwrap_or_default();
    }

    pub fn skin_label(&self) -> String {
        if self.cfg.skin == "argon" || self.cfg.skin.is_empty() {
            "Argon Pro".to_string()
        } else {
            self.skins.iter().find(|(_, p)| *p == self.cfg.skin).map(|(l, _)| l.clone()).unwrap_or_else(|| label(&self.cfg.skin))
        }
    }

    /// The hit sound of the skin that is picked: the skin's own `normal-hitnormal` when it has one, else the one of the skin the hit
    /// sounds fall back to (the same order the preview uses). `None` when neither has it.
    pub fn skin_hitsound(&mut self) -> Option<PathBuf> {
        let key = (self.cfg.skin.clone(), self.cfg.sound_skin.clone());
        if let Some((k, found)) = &self.logo_sound {
            if *k == key {
                return found.clone();
            }
        }
        let found = find_hitsound(&key.0, &key.1);
        self.logo_sound = Some((key, found.clone()));
        found
    }

    /// Finds and decodes the hit sound of the picked skin in the background, and opens the audio device, so that the first click on the logo
    /// does not have to (it is cheap to call every frame).
    pub fn warm_logo_sound(&mut self) {
        let same = |k: &(String, String)| k.0 == self.cfg.skin && k.1 == self.cfg.sound_skin;
        if self.logo_sound.as_ref().is_some_and(|(k, _)| same(k)) || self.logo_warm.as_ref().is_some_and(same) {
            return;
        }
        let key = (self.cfg.skin.clone(), self.cfg.sound_skin.clone());
        self.logo_warm = Some(key.clone());
        self.sfx.warm();
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let found = find_hitsound(&key.0, &key.1);
            let clip = found.as_deref().and_then(preview_window::sfx::decode_file);
            let _ = tx.send(Msg::LogoSound(key, found, clip));
            ctx.request_repaint();
        });
    }

    /// The folder of the skin picked for the followpoint preview, if it is one (not Argon).
    pub fn current_skin_folder(&self) -> Option<PathBuf> {
        if self.cfg.skin.is_empty() || self.cfg.skin == "argon" {
            return None;
        }
        // worked out once per picked skin: copying a skin out of lazer's database takes tens of milliseconds, and this is asked every frame
        if let Some((k, v)) = &*self.skin_folder.borrow() {
            if *k == self.cfg.skin {
                return v.clone();
            }
        }
        let p = PathBuf::from(&self.cfg.skin);
        let _ = paths::ensure_skin(&p); // a skin of osu!lazer's database is copied out first
        let found = p.is_dir().then_some(p);
        *self.skin_folder.borrow_mut() = Some((self.cfg.skin.clone(), found.clone()));
        found
    }

    /// The volume the session should have: nothing while muted.
    pub fn effective_volume(&self) -> f32 {
        if self.cfg.muted { 0.0 } else { self.cfg.volume }
    }

    /// How loud the music and the hit sounds are against the volume, as the session takes it.
    pub fn mix(&self) -> preview_window::session::Mix {
        preview_window::session::Mix { music: self.cfg.music_volume, hits: self.cfg.hit_volume, map_volumes: self.cfg.map_hit_volumes }
    }

    fn session_config(&self, map: PathBuf) -> SessionConfig {
        SessionConfig {
            map,
            skin: match &self.element_preview {
                Some((dir, _)) => dir.clone(),
                None => PathBuf::from(if self.cfg.skin.is_empty() { "argon" } else { &self.cfg.skin }),
            },
            sound_skin: (!self.cfg.sound_skin.is_empty()).then(|| PathBuf::from(&self.cfg.sound_skin)),
            follow: self.atlas.clone(),
            audio: true,
            volume: self.effective_volume(),
            offset_ms: self.cfg.offset_ms,
            cursor_scale: self.cfg.cursor_scale,
            show_cursor: self.cfg.show_cursor,
            hit_lighting: self.cfg.hit_lighting,
            snake_in: self.cfg.snake_in,
            snake_out: self.cfg.snake_out,
            speed: self.cfg.speed,
            override_cs: self.cfg.cs_override_on.then_some(self.cfg.cs_override),
            override_ar: self.cfg.ar_override_on.then_some(self.cfg.ar_override),
            hard_rock: self.cfg.mod_hr,
            hidden: self.cfg.mod_hd,
            resume: None,
            map_colors: self.cfg.map_colors,
            map_hitsounds: self.cfg.map_hitsounds,
            auto_offset: self.cfg.auto_offset,
            mix: self.mix(),
            // (looked up on the worker once the map is known)
            stars: None,
        }
    }

    /// Start loading the map and skin on a worker thread; `ss` is the pixels per view unit it should be rasterized for, `gpu` where
    /// it is drawn (device, queue, surface format and size). True when another map is coming (not the same one with a new skin).
    pub fn start_session_load(&mut self, ss: f32, gpu: (wgpu::Device, wgpu::Queue, wgpu::TextureFormat, (u32, u32))) -> bool {
        self.load_session = false;
        self.session_error.clear();
        self.loading = true;
        // a skin change keeps the map that is playing; only a request for another map picks one
        let keep = (!self.reroll_map).then(|| self.resolved_map.clone()).flatten();
        let keep_same = keep.is_some();
        self.reroll_map = false;
        let spec = keep.map(|p| p.to_string_lossy().to_string()).unwrap_or_else(|| self.cfg.map.clone());
        let songs = self.cfg.songs.clone();
        let library = self.cfg.library.clone();
        let stars = paths::star_range(self.cfg.stars_min, self.cfg.stars_max);
        let mut template = self.session_config(PathBuf::new());
        // only when the same map is kept; a new map starts from its beginning
        template.resume = if keep_same { self.resume } else { None };
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let r = paths::ensure_skin(&template.skin)
                .and_then(|_| paths::resolve_map(&spec, if songs.is_empty() { None } else { Some(&songs) }, &library, stars))
                .and_then(|map| {
                    let mut cfg = template;
                    cfg.stars = paths::map_stars(&map, &songs);
                    cfg.map = map;
                    session::prepare(cfg, ss)
                })
                .map(|p| Box::new(Session::finish(p, gpu.0, gpu.1, gpu.2, gpu.3)));
            let _ = tx.send(Msg::Loaded(r));
            ctx.request_repaint();
        });
        !keep_same
    }

    /// Settings changed: regenerate soon. Generation runs on a worker so typing never stalls.
    pub fn edited(&mut self) {
        self.dirty = true;
        self.regen_pending = true;
    }

    pub fn pump_regen(&mut self) {
        if !self.regen_pending || self.regen_busy {
            return;
        }
        // Throttle full 240 fps frame regeneration during an active motion-key drag so rayon doesn't starve the UI thread.
        if self.motion.is_dragging() && self.last_regen.elapsed() < std::time::Duration::from_millis(65) {
            return;
        }
        self.regen_pending = false;
        self.regen_busy = true;
        self.last_regen = Instant::now();
        let settings = self.settings.clone();
        let cs_ar = self.map_cs_ar;
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let parsed = Settings::from_json(&settings);
            let frames = engine::gen::build_frames(&parsed, 1, &Default::default());
            // the live views show the line as it would look on the map being played: CS and AR decide the spacing
            let atlas = match (parsed.is_seamless(), cs_ar) {
                (true, Some((cs, ar))) => {
                    let mut matched = settings.clone();
                    matched["sl_cs"] = json!(cs);
                    matched["sl_ar"] = json!(ar);
                    let f = engine::gen::build_frames(&Settings::from_json(&matched), 1, &Default::default());
                    Atlas::from_frames(&f, parsed.fps)
                }
                _ => Atlas::from_frames(&frames, parsed.fps),
            };
            let _ = tx.send(Msg::Frames { frames, atlas: Arc::new(atlas), fps: parsed.fps });
            ctx.request_repaint();
        });
    }

    /// Handle every message that arrived from workers and dialogs. Returns a prepared session when one is ready.
    pub fn drain(&mut self) -> Option<Box<Session>> {
        let mut loaded = None;
        while let Ok(m) = self.rx.try_recv() {
            match m {
                Msg::Frames { frames, atlas, fps } => {
                    self.regen_busy = false;
                    self.frames = frames;
                    self.fps = fps;
                    self.atlas = Some(atlas);
                    self.atlas_gen += 1;
                }
                Msg::Loaded(Ok(s)) => {
                    self.resolved_map = Some(s.map_path.clone());
                    loaded = Some(s);
                }
                Msg::Loaded(Err(e)) => {
                    self.loading = false;
                    self.session_error = e;
                }
                Msg::Status(s) => {
                    self.maps.fetching = false;
                    self.status = s;
                }
                Msg::MapIndex(lib, r) => self.maps.built(lib, r),
                Msg::MapThumb(key, img) => self.maps.got_thumb(&self.ctx, key, img),
                Msg::SkinResult(gen, img, dims, display) => self.skin_ed.got_result(gen, img, dims, Some(display)),
                Msg::LogoSound(key, path, clip) => {
                    if let Some(p) = &path {
                        self.sfx.insert(p, clip);
                    }
                    self.logo_sound = Some((key, path));
                    self.logo_warm = None;
                }
                Msg::SkinThumb(gen, path, dims, size, rgba) => self.skin_ed.got_thumb(&self.ctx, gen, path, dims, size, rgba),
                Msg::SkinScanDone(report) => {
                    let msg = format!("Scanned {} files · {} flagged", report.total_files, report.flagged.len());
                    self.skin_ed.scan_running = false;
                    self.skin_ed.scan_report = Some(report);
                    self.status = msg;
                }
                Msg::SkinReloadFiles { msg, modified, resolved_downscale } => {
                    self.skin_ed.after_disk_mutation(&modified, resolved_downscale.as_deref(), &self.tx, &self.ctx);
                    if self.skin_ed.dir.is_some() && self.skin_ed.dir == self.current_skin_folder() {
                        self.load_session = true;
                        self.reroll_map = false;
                    }
                    self.status = msg;
                }
                Msg::HistoryChanged => self.reload_history(),
                Msg::ImportDone(r) => {
                    self.import.running = false;
                    match r {
                        Ok(a) => {
                            let mut report = a.notes.join("\n");
                            if let Some(m) = a.matched {
                                report.push_str(&format!("\n\nMatch: {:.0}%", m * 100.0));
                            }
                            self.import.report = report;
                            self.import.result = Some(a.settings);
                        }
                        Err(e) => {
                            self.import.report = e;
                            self.import.result = None;
                        }
                    }
                }
                Msg::Picked(kind, p) => self.picked(kind, p),
            }
        }
        loaded
    }

    fn picked(&mut self, kind: PickKind, p: PathBuf) {
        let ps = p.to_string_lossy().to_string();
        match kind {
            PickKind::SkinEditSkinFolder if !crate::skin_editor::skins_inside(&p).is_empty() => {
                // a folder of skins (osu!stable's Skins folder): offer them in the Skin list rather than opening thousands of pictures as one skin
                let inside = crate::skin_editor::skins_inside(&p);
                let n = inside.len();
                for q in inside.into_iter().rev() {
                    let qs = q.to_string_lossy().to_string();
                    if !self.skins.iter().any(|(_, s)| *s == qs) {
                        let name = q.file_name().map(|x| x.to_string_lossy().to_string()).unwrap_or_default();
                        self.skins.insert(0, (name, qs));
                    }
                }
                self.skin_ed.page = crate::skin_editor::SkinPage::Pictures;
                self.status = format!("That folder holds {n} skins: choose one from the Skin list");
            }
            PickKind::SkinEditSkin | PickKind::SkinEditSkinFolder => match self.skin_ed.open_skin(&p) {
                Ok(()) => {
                    let (tx, c) = (self.tx.clone(), self.ctx.clone());
                    self.skin_ed.load_thumbs(&tx, &c);
                    self.status = format!("{} pictures", self.skin_ed.files.len());
                }
                Err(e) => self.status = e,
            },
            PickKind::SkinEditPicture => {
                let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
                if let Err(e) = self.skin_ed.open_picture(&p, Some((&tx, &ctx))) {
                    self.status = e;
                }
            }
            PickKind::SkinEditSaveAs => match self.skin_ed.save_as(&p) {
                Ok(()) => self.status = format!("Saved {}", p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()),
                Err(e) => self.status = format!("Could not save: {e}"),
            },
            PickKind::OpenSettings => match load_settings_file(&p) {
                Ok(v) => {
                    // Switching documents: clear undo/redo so Ctrl+Z cannot restore a previous file's JSON under the new path.
                    self.motion.clear_history();
                    self.settings = v;
                    self.path = Some(p.clone());
                    self.cfg.settings = ps;
                    self.cfg.save();
                    self.bufs.clear();
                    self.regen_pending = true;
                    self.dirty = false;
                }
                Err(e) => self.status = e,
            },
            PickKind::SaveSettings => self.save_to(p),
            PickKind::CustomImage => {
                self.motion.remember(&self.settings);
                self.settings["image"] = json!(ps);
                // the canvas follows the picture: room to slide across and for blur or outline around it
                if let Ok(sp) = engine::sources::load_png(&p) {
                    self.settings["width"] = json!((sp.w * 3).max(100) as i64);
                    self.settings["height"] = json!((sp.h * 2).max(50) as i64);
                }
                self.bufs.clear();
                self.edited();
            }
            PickKind::Skin | PickKind::SkinFolder => {
                if !self.skins.iter().any(|(_, q)| *q == ps) {
                    self.skins.insert(0, (label(&ps), ps.clone()));
                }
                self.cfg.skin = ps;
                self.cfg.save();
                self.load_session = true;
            }
            PickKind::SoundSkin | PickKind::SoundSkinFolder => {
                self.cfg.sound_skin = ps;
                self.cfg.save();
                self.load_session = true;
            }
            PickKind::Map => {
                self.maps.fetching = false;
                self.maps.open = false;
                self.cfg.map = ps;
                self.cfg.save();
                self.reroll_map = true;
                self.load_session = true;
            }
            PickKind::Songs => {
                self.cfg.songs = ps;
                self.cfg.save();
                self.maps.forget_stable();
                // the osu!stable install above it may have skins of its own
                self.skins = paths::detect_skins(&self.cfg.songs).into_iter().map(|(l, p)| (l, p.to_string_lossy().to_string())).collect();
                self.reroll_map = true;
                self.load_session = true;
            }
            PickKind::ImportDir => self.import.folder = ps,
            PickKind::CreatorImage(i) | PickKind::CreatorFont(i) => {
                let cr = &mut self.skin_ed.creator;
                let before = cr.doc.clone();
                if let Some(l) = cr.doc.layers.get_mut(i) {
                    match &mut l.shape {
                        engine::create::Shape::Image { path, .. } if matches!(kind, PickKind::CreatorImage(_)) => *path = ps,
                        engine::create::Shape::Text { font, .. } if matches!(kind, PickKind::CreatorFont(_)) => *font = engine::create::TextFont::File(ps),
                        _ => {}
                    }
                }
                if cr.doc != before {
                    cr.push_undo(before, false);
                    cr.dirty = true;
                    cr.invalidate();
                }
            }
            PickKind::ExportDir => self.export.picked(p),
        }
    }

    pub fn pick(&self, kind: PickKind) {
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        let songs = (!self.cfg.songs.is_empty()).then(|| PathBuf::from(&self.cfg.songs));
        std::thread::spawn(move || {
            let r = match kind {
                PickKind::SkinEditSkin => rfd::FileDialog::new().set_title("Open a skin (.osk or .zip)").add_filter("skin", &["osk", "zip"]).pick_file(),
                PickKind::SkinEditSkinFolder => rfd::FileDialog::new().set_title("Open a skin folder").pick_folder(),
                PickKind::SkinEditPicture => rfd::FileDialog::new().set_title("Open a picture").add_filter("PNG image", &["png"]).pick_file(),
                PickKind::SkinEditSaveAs => rfd::FileDialog::new().set_title("Save the picture as").add_filter("PNG image", &["png"]).save_file(),
                PickKind::OpenSettings => rfd::FileDialog::new().set_title("Open settings").add_filter("settings", &["json"]).pick_file(),
                PickKind::SaveSettings => rfd::FileDialog::new().set_title("Save settings").set_file_name("followpoint-settings.json").add_filter("settings", &["json"]).save_file(),
                PickKind::CustomImage => rfd::FileDialog::new().set_title("Choose the image").add_filter("PNG image", &["png"]).pick_file(),
                PickKind::Skin => rfd::FileDialog::new().set_title("Choose a skin (.osk or .zip)").add_filter("skin", &["osk", "zip"]).pick_file(),
                PickKind::SkinFolder => rfd::FileDialog::new().set_title("Choose a skin folder").pick_folder(),
                PickKind::SoundSkin => rfd::FileDialog::new().set_title("Skin to take hit sounds from").add_filter("skin", &["osk", "zip"]).pick_file(),
                PickKind::SoundSkinFolder => rfd::FileDialog::new().set_title("Skin folder to take hit sounds from").pick_folder(),
                PickKind::Map => {
                    let mut d = rfd::FileDialog::new().set_title("Choose a beatmap").add_filter("osu! beatmap or archive", &["osu", "osz", "olz"]);
                    if let Some(p) = songs {
                        d = d.set_directory(p);
                    }
                    d.pick_file()
                }
                PickKind::Songs => rfd::FileDialog::new().set_title("Choose your osu! Songs folder").pick_folder(),
                PickKind::ExportDir => rfd::FileDialog::new().set_title("Export followpoint images to").pick_folder(),
                PickKind::ImportDir => rfd::FileDialog::new().set_title("Folder with followpoint-N.png files").pick_folder(),
                PickKind::CreatorImage(_) => rfd::FileDialog::new().set_title("Choose a picture for the layer").add_filter("PNG image", &["png"]).pick_file(),
                PickKind::CreatorFont(_) => rfd::FileDialog::new().set_title("Choose a font").add_filter("font", &["ttf", "otf"]).pick_file(),
            };
            if let Some(p) = r {
                let _ = tx.send(Msg::Picked(kind, p));
                ctx.request_repaint();
            }
        });
    }

    pub fn save(&mut self) {
        match self.path.clone() {
            Some(p) => self.save_to(p),
            None => self.pick(PickKind::SaveSettings),
        }
    }

    fn save_to(&mut self, p: PathBuf) {
        match save_settings_file(&p, &self.settings) {
            Ok(()) => {
                self.path = Some(p.clone());
                self.dirty = false;
                self.cfg.settings = p.to_string_lossy().to_string();
                self.cfg.save();
                if let Some(d) = paths::config_dir() {
                    state::history_add(&d, &self.settings, None);
                }
                self.reload_history();
                self.status = format!("Saved {}", p.display());
            }
            Err(e) => self.status = e,
        }
    }

    /// Play a different, random map.
    pub fn new_map(&mut self) {
        self.cfg.map = "random".into();
        self.cfg.save();
        self.reroll_map = true;
        self.load_session = true;
    }

    pub fn new_settings(&mut self) {
        self.motion.remember(&self.settings);
        self.settings = presets::default_settings();
        self.path = None;
        self.bufs.clear();
        self.edited();
        self.status = "Reset to new settings (Ctrl+Z to undo)".into();
    }

    /// Opens the export window.
    pub fn export(&mut self) {
        self.export.show(&self.cfg.export_recent, &self.skins);
    }

    /// Exports the frames into `dir` with the options of the export window, on a worker; the window closes.
    pub fn export_to(&mut self, dir: PathBuf) {
        let s = dir.to_string_lossy().to_string();
        self.cfg.export_recent.retain(|r| r != &s);
        self.cfg.export_recent.insert(0, s);
        self.cfg.export_recent.truncate(4);
        self.cfg.save();
        self.export.open = false;
        let (clean, open) = (self.cfg.export_clean, self.cfg.export_open);
        let set_fps = self.cfg.export_set_fps && dir.join("skin.ini").is_file();
        let settings = self.settings.clone();
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let fps = state::fmt_num(&settings["fps"]);
            let msg = match export(&settings, &dir, clean) {
                Ok((n, removed)) => {
                    if let Some(d) = paths::config_dir() {
                        state::history_add(&d, &settings, None);
                    }
                    let _ = tx.send(Msg::HistoryChanged);
                    let mut msg = format!("Exported {n} images to {}.", dir.display());
                    if removed > 0 {
                        msg += &format!(" Removed {removed} old frames.");
                    }
                    if set_fps {
                        match crate::export::set_ini_framerate(&dir, &fps) {
                            Ok(()) => msg += &format!(" skin.ini now has AnimationFramerate: {fps}."),
                            Err(e) => msg += &format!(" {e}"),
                        }
                    } else {
                        msg += &format!(" Set AnimationFramerate: {fps} in skin.ini.");
                    }
                    if open {
                        crate::export::open_path(&dir);
                    }
                    msg
                }
                Err(e) => e,
            };
            let _ = tx.send(Msg::Status(msg));
            ctx.request_repaint();
        });
    }

    /// Opens the export window for the skin open in the skin editor.
    pub fn export_skin(&mut self) {
        let Some(dir) = self.skin_ed.dir.clone() else { return };
        let name = Some(self.skin_ed.ini.name.trim().to_string()).filter(|n| !n.is_empty()).or_else(|| self.skin_ed.packed_from.as_deref().or(Some(dir.as_path())).and_then(|p| p.file_stem()).map(|n| n.to_string_lossy().to_string())).unwrap_or_default();
        let ed = &self.skin_ed;
        let unsaved = ed.dirty || ed.ini.dirty || ed.creator.dirty || ed.has_stash();
        self.export.show_skin(&self.cfg.osk_recent, name, ed.pack_size(), unsaved);
    }

    /// Packs the skin open in the skin editor into an .osk in `dir` with the options of the export window, on a worker.
    pub fn export_skin_to(&mut self, dir: PathBuf) {
        let Some(skin) = self.skin_ed.dir.clone() else { return };
        let s = dir.to_string_lossy().to_string();
        self.cfg.osk_recent.retain(|r| r != &s);
        self.cfg.osk_recent.insert(0, s);
        self.cfg.osk_recent.truncate(4);
        self.cfg.save();
        self.export.open = false;
        let dest = dir.join(self.export.osk_name());
        let (open, import) = (self.cfg.export_open, self.cfg.osk_import);
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        self.status = format!("Packing {}...", dest.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default());
        let filling = self.skin_ed.filling();
        std::thread::spawn(move || {
            // (a skin still being filled is finished first)
            let finished = filling.map(|f| f.finish()).unwrap_or(Ok(()));
            let msg = match finished.and_then(|_| crate::skin_editor::SkinEditor::pack_osk(&skin, &dest)) {
                Ok(n) => {
                    if open {
                        crate::export::open_path(&dir);
                    }
                    if import {
                        crate::export::open_path(&dest);
                    }
                    format!("Packed {n} files into {}.", dest.display())
                }
                Err(e) => format!("Could not pack the skin: {e}"),
            };
            let _ = tx.send(Msg::Status(msg));
            ctx.request_repaint();
        });
    }

    pub fn apply_effect(&mut self, name: &str) {
        self.motion.remember(&self.settings);
        presets::apply_effect(&mut self.settings, name);
        self.bufs.clear();
        self.edited();
    }

    pub fn set_source(&mut self, name: &str) {
        self.motion.remember(&self.settings);
        state::set_source(&mut self.settings, name);
        self.bufs.clear();
        self.edited();
    }

    pub fn is_seamless(&self) -> bool {
        self.settings["preset"].as_str() == Some(SEAMLESS)
    }

    pub fn run_import(&mut self) {
        let folder = self.import.folder.clone();
        let fps = self.import.fps.trim().parse::<f32>().ok();
        self.import.running = true;
        self.import.report = "Analyzing...".into();
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let sprite = paths::config_dir().unwrap_or_else(std::env::temp_dir).join("imported-sprite.png");
            if let Some(d) = sprite.parent() {
                let _ = std::fs::create_dir_all(d);
            }
            let r = engine::analyze::analyze(Path::new(&folder), fps, &sprite);
            let _ = tx.send(Msg::ImportDone(r));
            ctx.request_repaint();
        });
    }

    pub fn use_import(&mut self) {
        if let Some(v) = self.import.result.clone() {
            self.motion.remember(&self.settings);
            self.settings = state::migrate(v);
            self.path = None;
            self.bufs.clear();
            self.edited();
            self.tab = Tab::Animation;
        }
    }

    pub fn load_history(&mut self, id: &str) {
        if let Some(h) = self.history.iter().find(|h| h.id == id).cloned() {
            self.motion.remember(&self.settings);
            self.settings = state::migrate(h.settings);
            self.path = None;
            self.bufs.clear();
            self.edited();
            self.tab = Tab::Animation;
        }
    }

    pub fn delete_history(&mut self, id: &str) {
        if let Some(d) = paths::config_dir() {
            state::history_delete(&d, id);
        }
        self.reload_history();
    }

    pub fn add_history(&mut self) {
        if let Some(d) = paths::config_dir() {
            state::history_add(&d, &self.settings, None);
        }
        self.reload_history();
    }

    /// Set one top-level setting from edited text (and fix up the buffer when it was out of range).
    pub fn set_field(&mut self, id: &str, text: &str) {
        let before = self.settings.clone();
        if state::set_field(&mut self.settings, id, text) {
            self.motion.remember_coalesced(&before);
            if id == "fps" && self.settings["fps"].as_f64().unwrap_or(0.0) > engine::settings::MAX_FPS as f64 {
                self.settings["fps"] = json!(engine::settings::MAX_FPS as f64);
                self.bufs.remove(id);
            }
            self.edited();
        }
    }
}

pub fn label(p: &str) -> String {
    Path::new(p).file_stem().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| p.to_string())
}

fn write_png(path: &Path, w: usize, h: usize, rgba: &[u8]) -> Result<(), String> {
    let file = std::fs::File::create(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w as u32, h as u32);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header().map_err(|e| e.to_string())?.write_image_data(rgba).map_err(|e| e.to_string())
}

/// Writes the frames into `dir` in the sizes the settings ask for; with `clean`, the followpoint frames already there that this did
/// not write again (those of an earlier, longer animation, or of a size not exported now) are removed. Gives (written, removed).
pub fn export(settings: &Value, dir: &Path, clean: bool) -> Result<(usize, usize), String> {
    let parsed = Settings::from_json(settings);
    let sizes: &[(usize, &str)] = match settings["export"].as_str().unwrap_or("1x") {
        "2x" => &[(2, "@2x")],
        "both" => &[(1, ""), (2, "@2x")],
        _ => &[(1, "")],
    };
    let mut written = std::collections::HashSet::new();
    for (scale, suffix) in sizes {
        let frames = engine::gen::build_frames(&parsed, *scale, &Default::default());
        for (i, f) in frames.iter().enumerate() {
            let name = format!("followpoint-{i}{suffix}.png");
            let path = dir.join(&name);
            match f {
                Some(img) => write_png(&path, img.w, img.h, &img.to_straight_u8())?,
                None => write_png(&path, 1, 1, &[0, 0, 0, 0])?,
            }
            written.insert(name);
        }
    }
    let mut removed = 0;
    if clean {
        for p in crate::export::frame_files(dir) {
            let name = p.file_name().map(|s| s.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
            if !written.contains(&name) && std::fs::remove_file(&p).is_ok() {
                removed += 1;
            }
        }
    }
    Ok((written.len(), removed))
}

pub fn load_settings_file(path: &Path) -> Result<Value, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let v: Value = serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(state::migrate(v))
}

pub fn save_settings_file(path: &Path, v: &Value) -> Result<(), String> {
    std::fs::write(path, serde_json::to_string_pretty(v).map_err(|e| e.to_string())?).map_err(|e| format!("{}: {e}", path.display()))
}

/// The hit sound of a skin: its own `normal-hitnormal` when it has one, else the one of the skin the hit sounds fall back to.
fn find_hitsound(skin: &str, sound_skin: &str) -> Option<PathBuf> {
    let skin_path = PathBuf::from(if skin.is_empty() { "argon" } else { skin });
    let _ = paths::ensure_skin(&skin_path); // a skin of osu!lazer's database is copied out first
    let mut skins: Vec<game::skin::Skin> = vec![];
    if let Ok(s) = game::skin::Skin::open(&skin_path) {
        if s.style == game::skin::Style::Legacy {
            skins.push(s);
        }
    }
    if !sound_skin.is_empty() {
        if let Ok(s) = game::skin::Skin::open(std::path::Path::new(sound_skin)) {
            skins.push(s);
        }
    }
    skins.iter().find_map(|s| s.find_sound("normal-hitnormal"))
}
