//! The window: one winit + wgpu surface. The map is drawn into it at the display's refresh rate (one new frame per
//! refresh, paced to the compositor), the interface is egui drawn over it, and both share the same frame.
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::ViewportId;
use preview_window::session::{Fading, Session};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::WindowEvent;
use egui_winit::accesskit_winit;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::window::{Window, WindowId};

use crate::studio::Studio;
use crate::theme;
use crate::ui::{self, SessionView, UiOut, PANEL_W};

/// Scroll acceleration for the mouse wheel: a notch or two scrolls as usual, a fast run of notches scrolls faster and faster.
#[derive(Default)]
struct Wheel {
    last: Option<Instant>,
    streak: u32,
    /// The direction of the last notch (-1, 0, 1): turning the wheel back starts again.
    dir: i32,
}

impl Wheel {
    /// The factor for the next notch, `gap` seconds after the previous one (`None`: the first), turned in direction `dir`.
    fn next(&mut self, gap: Option<f32>, dir: i32) -> f32 {
        if gap.is_none_or(|g| g > 0.16) || dir != self.dir {
            self.streak = 0;
        } else {
            self.streak = (self.streak + 1).min(60);
        }
        self.dir = dir;
        wheel_factor(self.streak)
    }
}

/// 1 for the first three notches of a run, then more and more, up to 10 times as fast.
fn wheel_factor(streak: u32) -> f32 {
    (1.0 + 0.4 * streak.saturating_sub(2) as f32).min(10.0)
}

struct Live {
    wheel: Wheel,
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    device: wgpu::Device,
    queue: wgpu::Queue,
    format: wgpu::TextureFormat,
    ctx: egui::Context,
    egui_state: egui_winit::State,
    egui_renderer: egui_wgpu::Renderer,
    blur: crate::blur::Blur,
    studio: Studio,
    session: Option<Session>,
    /// A skin sheet being rasterized for the current window size.
    rescale: Option<std::sync::mpsc::Receiver<preview_window::session::Rescaled>>,
    last_resize: Instant,
    /// The view's place last frame: while it changes (a panel sliding), the skin is not rasterized again.
    last_vp: [f32; 4],
    last: Instant,
    atlas_seen: u64,
    cs_ar_seen: (f32, f32),
    fps_count: u32,
    fps_since: Instant,
    /// The usual length of a frame (an average that follows the display's refresh), for telling a hitch from a normal frame.
    frame_avg_ms: f32,
    /// The skin editor was open on the last frame, and the gameplay was playing when it was opened.
    was_in_skin: bool,
    resume_after_skin: bool,
    /// The music of sessions that were replaced, easing out.
    fading: Vec<Fading>,
}

pub struct App {
    live: Option<Live>,
    /// Where screen readers' requests (through AccessKit) come back to the event loop.
    proxy: EventLoopProxy<accesskit_winit::Event>,
    /// The graphics device, being opened from the start of the program while the window is made (`early_gpu`).
    early: Option<std::thread::JoinHandle<Option<EarlyGpu>>>,
}

impl App {
    pub fn new(proxy: EventLoopProxy<accesskit_winit::Event>, early: std::thread::JoinHandle<Option<EarlyGpu>>) -> App {
        App { live: None, proxy, early: Some(early) }
    }
}

/// When the app started, for the times in the slow-frame log.
static APP_START: std::sync::LazyLock<Instant> = std::sync::LazyLock::new(Instant::now);

type Gpu = (wgpu::Surface<'static>, wgpu::Adapter, wgpu::Device, wgpu::Queue);
type EarlyGpu = (wgpu::Instance, wgpu::Adapter, wgpu::Device, wgpu::Queue);

/// The device asks for all the card has and, when that is refused, for the least that is enough.
fn open_device(adapter: &wgpu::Adapter) -> Result<(wgpu::Device, wgpu::Queue), wgpu::RequestDeviceError> {
    let ask = |limits: wgpu::Limits| pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor { required_limits: limits, ..Default::default() }));
    ask(adapter.limits()).or_else(|_| ask(wgpu::Limits::downlevel_webgl2_defaults().using_resolution(adapter.limits())))
}

/// The usual device (DirectX 12 alone on Windows: also starting Vulkan only to choose DirectX 12 after all took a third of a second), opened
/// on another thread at the start, without the window: `resumed` checks that it can draw to the window, and falls back to `open_gpu`.
fn early_gpu(prefer: wgpu::PowerPreference) -> Option<EarlyGpu> {
    let backends = if cfg!(windows) { wgpu::Backends::DX12 } else { wgpu::Backends::PRIMARY };
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor { backends, ..wgpu::InstanceDescriptor::new_without_display_handle() });
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions { power_preference: prefer, ..Default::default() })).ok()?;
    let (device, queue) = open_device(&adapter).ok()?;
    Some((instance, adapter, device, queue))
}

/// The graphics to draw with: the card `prefer`red (the more powerful one, unless the Settings menu says otherwise), else the
/// other, else OpenGL (an older driver), else the system's software renderer (WARP on Windows: slow, but it draws).
fn open_gpu(window: &Arc<Window>, prefer: wgpu::PowerPreference) -> Result<Gpu, String> {
    let other = if prefer == wgpu::PowerPreference::HighPerformance { wgpu::PowerPreference::LowPower } else { wgpu::PowerPreference::HighPerformance };
    let tries = [(wgpu::Backends::PRIMARY, prefer, false), (wgpu::Backends::PRIMARY, other, false), (wgpu::Backends::GL, prefer, false), (wgpu::Backends::all(), prefer, true)];
    let mut last = String::from("no graphics adapter was found");
    for (backends, power, software) in tries {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor { backends, ..wgpu::InstanceDescriptor::new_without_display_handle() });
        let Ok(surface) = instance.create_surface(window.clone()) else { continue };
        let opts = wgpu::RequestAdapterOptions { power_preference: power, compatible_surface: Some(&surface), force_fallback_adapter: software, ..Default::default() };
        let adapter = match pollster::block_on(instance.request_adapter(&opts)) {
            Ok(a) => a,
            Err(e) => {
                last = e.to_string();
                continue;
            }
        };
        match open_device(&adapter) {
            Ok((device, queue)) => return Ok((surface, adapter, device, queue)),
            Err(e) => last = e.to_string(),
        }
    }
    Err(last)
}

/// The card the Settings menu prefers: the more powerful one, unless it says otherwise.
fn power_preference() -> wgpu::PowerPreference {
    if crate::paths::Config::load().high_performance_gpu { wgpu::PowerPreference::HighPerformance } else { wgpu::PowerPreference::LowPower }
}

fn wait_for_refresh() {
    #[cfg(windows)]
    unsafe {
        windows_sys::Win32::Graphics::Dwm::DwmFlush();
    }
}

/// The interface is laid out in points; this is how many pixels one point is, so the settings panel (570 points wide
/// in lazer's own proportions) keeps a sensible size on a 1080p screen and on a 4K one.
/// The application icon (the title bar, the taskbar and Alt-Tab); the same picture is built into the Windows executable.
fn app_icon() -> Option<winit::window::Icon> {
    let mut dec = png::Decoder::new(std::io::Cursor::new(&include_bytes!("../assets/icon-256.png")[..]));
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut r = dec.read_info().ok()?;
    let mut buf = vec![0; r.output_buffer_size()?];
    let info = r.next_frame(&mut buf).ok()?;
    if info.color_type != png::ColorType::Rgba {
        return None;
    }
    winit::window::Icon::from_rgba(buf[..(info.width * info.height * 4) as usize].to_vec(), info.width, info.height).ok()
}

/// Points per pixel of the interface: the system's scaling times the chosen size.
fn ui_scale(window: &Window, chosen: f32) -> f32 {
    window.scale_factor() as f32 * chosen.clamp(0.5, 2.0)
}

/// The interface sizes to step through with the keyboard (as factors, 10% apart).
pub const UI_SIZES: [f32; 16] = [0.5, 0.6, 0.7, 0.8, 0.9, 1.0, 1.1, 1.2, 1.3, 1.4, 1.5, 1.6, 1.7, 1.8, 1.9, 2.0];

/// The next size up or down from `current` (the factor in use now).
pub fn next_ui_size(current: f32, up: bool) -> f32 {
    if up {
        UI_SIZES.iter().copied().find(|s| *s > current + 0.01).unwrap_or(UI_SIZES[UI_SIZES.len() - 1])
    } else {
        UI_SIZES.iter().rev().copied().find(|s| *s < current - 0.01).unwrap_or(UI_SIZES[0])
    }
}

impl ApplicationHandler<accesskit_winit::Event> for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.live.is_some() {
            return;
        }
        let mut attrs = Window::default_attributes().with_title("skin studio").with_inner_size(LogicalSize::new(1600.0, 940.0)).with_min_inner_size(LogicalSize::new(960.0, 540.0)).with_visible(false);
        #[cfg(windows)]
        {
            use winit::platform::windows::{IconExtWindows, WindowAttributesExtWindows};
            let small = winit::window::Icon::from_resource(1, Some(winit::dpi::PhysicalSize::new(32, 32))).ok().or_else(app_icon);
            let big = winit::window::Icon::from_resource(1, None).ok().or_else(|| small.clone());
            if let Some(ic) = small {
                attrs = attrs.with_window_icon(Some(ic));
            }
            if let Some(ic) = big {
                attrs = attrs.with_taskbar_icon(Some(ic));
            }
        }
        #[cfg(not(windows))]
        if let Some(icon) = app_icon() {
            attrs = attrs.with_window_icon(Some(icon));
        }
        let window = Arc::new(el.create_window(attrs).expect("window"));
        let early = self.early.take().and_then(|h| h.join().ok().flatten()).and_then(|(instance, adapter, device, queue)| {
            let surface = instance.create_surface(window.clone()).ok()?;
            adapter.is_surface_supported(&surface).then_some((surface, adapter, device, queue))
        });
        let gpu = early.map(Ok).unwrap_or_else(|| open_gpu(&window, power_preference()));
        let (surface, adapter, device, queue) = match gpu {
            Ok(g) => g,
            Err(e) => {
                let text = format!("skin studio could not start its graphics: {e}\n\nIt needs a graphics card (or the graphics built into the processor) with DirectX 12, Vulkan or OpenGL 3.3, and its newest driver.");
                eprintln!("{text}");
                rfd::MessageDialog::new().set_level(rfd::MessageLevel::Error).set_title("skin studio").set_description(text).show();
                el.exit();
                return;
            }
        };
        let caps = surface.get_capabilities(&adapter);
        let format = caps.formats.iter().copied().find(|f| !f.is_srgb()).unwrap_or(caps.formats[0]);
        let size = window.inner_size();
        let mut config = surface.get_default_config(&adapter, size.width.max(1), size.height.max(1)).expect("config");
        config.format = format;
        config.present_mode = wgpu::PresentMode::Fifo;
        config.desired_maximum_frame_latency = 1;
        surface.configure(&device, &config);
        // (the shaders are compiled on three threads at once)
        let (d, q, size) = (device.clone(), queue.clone(), (config.width, config.height));
        std::thread::spawn(move || preview::game_renderer::warm(&d, &q, format, size));
        let d = device.clone();
        let blur = std::thread::spawn(move || crate::blur::Blur::new(&d, format));

        let ctx = egui::Context::default();
        // the interface size is ours (config, Ctrl + and Ctrl -): egui must not zoom on its own as well
        ctx.options_mut(|o| o.zoom_with_keyboard = false);
        let mut studio = Studio::new(ctx.clone());
        let info = adapter.get_info();
        studio.gpu_info = format!("Drawing with {} ({:?}).", info.name.trim(), info.backend);
        theme::install(&ctx);
        let mut egui_state = egui_winit::State::new(ctx.clone(), ViewportId::ROOT, &*window, Some(window.scale_factor() as f32), window.theme(), Some(device.limits().max_texture_dimension_2d as usize));
        // screen readers: AccessKit has to be set up while the window is still hidden
        egui_state.init_accesskit(el, &window, self.proxy.clone());
        let egui_renderer = egui_wgpu::Renderer::new(&device, format, egui_wgpu::RendererOptions::default());
        let blur = blur.join().expect("blur");
        self.live = Some(Live { window, surface, config, device, queue, format, ctx, egui_state, egui_renderer, blur, studio, session: None, rescale: None, last_resize: Instant::now(), last_vp: [0.0; 4], last: Instant::now(), atlas_seen: 0, cs_ar_seen: (0.0, 0.0), wheel: Wheel::default(), fps_count: 0, fps_since: Instant::now(), frame_avg_ms: 16.7, was_in_skin: false, resume_after_skin: false, fading: Vec::new() });
        el.set_control_flow(ControlFlow::Poll);
        // shown only now that the slow GPU setup is done: the taskbar asks the window for its icon when it appears, and gives
        // up (showing the generic program icon for good) when the window does not answer in time
        self.live.as_ref().unwrap().window.set_visible(true);
        self.live.as_ref().unwrap().window.request_redraw();
        // the graphics card for the edits, found in the background so the first edit does not wait for it (only now: opening a second
        // device alongside the window's made both slower)
        std::thread::spawn(engine::gpu::warm);
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _id: WindowId, ev: WindowEvent) {
        let Some(l) = self.live.as_mut() else { return };
        // (every frame is drawn anyway, see the end of `frame`: what egui says about repainting is not needed)
        let _ = l.egui_state.on_window_event(&l.window, &ev);
        match ev {
            WindowEvent::CloseRequested => {
                l.studio.save_config();
                l.session = None;
                el.exit();
            }
            WindowEvent::Resized(sz) if sz.width > 0 && sz.height > 0 => {
                l.config.width = sz.width;
                l.config.height = sz.height;
                l.surface.configure(&l.device, &l.config);
                if let Some(s) = &mut l.session {
                    s.resize((sz.width, sz.height));
                }
                l.last_resize = Instant::now();
            }
            WindowEvent::RedrawRequested => self.frame(el),
            _ => {}
        }
    }

    /// A screen reader started or stopped reading the window, or asked for an action (press this button, focus that one).
    fn user_event(&mut self, _el: &ActiveEventLoop, ev: accesskit_winit::Event) {
        let Some(l) = self.live.as_mut() else { return };
        match ev.window_event {
            accesskit_winit::WindowEvent::InitialTreeRequested => l.ctx.enable_accesskit(),
            accesskit_winit::WindowEvent::ActionRequested(req) => l.egui_state.on_accesskit_action_request(req),
            accesskit_winit::WindowEvent::AccessibilityDeactivated => l.ctx.disable_accesskit(),
        }
        l.window.request_redraw();
    }
}

/// Draws interface shapes onto `target` (each call is submitted on its own: the renderer's buffers are written again by the next).
fn draw_ui(l: &mut Live, shapes: Vec<egui::epaint::ClippedShape>, ppp: f32, target: &wgpu::TextureView) {
    let prims = l.ctx.tessellate(shapes, ppp);
    let desc = egui_wgpu::ScreenDescriptor { size_in_pixels: [l.config.width, l.config.height], pixels_per_point: ppp };
    let mut enc = l.device.create_command_encoder(&Default::default());
    let extra = l.egui_renderer.update_buffers(&l.device, &l.queue, &mut enc, &prims, &desc);
    {
        let pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("egui"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: target, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store } })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        let mut pass = pass.forget_lifetime();
        l.egui_renderer.render(&mut pass, &prims, &desc);
    }
    l.queue.submit(extra.into_iter().chain(Some(enc.finish())));
}

impl App {
    fn frame(&mut self, el: &ActiveEventLoop) {
        let Some(l) = self.live.as_mut() else { return };
        let t0 = Instant::now();
        let dt = t0.duration_since(l.last).as_secs_f32() * 1000.0;
        l.last = t0;

        // worker results
        if let Some(s) = l.studio.drain() {
            install_session(l, s);
        }
        let t_drain = t0.elapsed();
        // a map that was to replace this one failed to load: its music comes back
        if !l.studio.load.loading {
            if let Some(s) = &mut l.session {
                s.cancel_fade();
            }
        }
        // a song that has faded out is let go on another thread: closing its audio stream took about 10 ms
        for mut f in std::mem::take(&mut l.fading) {
            if f.tick() {
                l.fading.push(f);
            } else {
                std::thread::spawn(move || drop(f));
            }
        }
        l.studio.pump_regen();
        let t_regen = t0.elapsed();
        if l.studio.atlas_gen != l.atlas_seen {
            l.atlas_seen = l.studio.atlas_gen;
            if let Some(s) = &mut l.session {
                s.set_follow(l.studio.atlas.clone());
            }
        }
        // a rescaled skin sheet that finished rasterizing
        if let Some(rx) = &l.rescale {
            if let Ok(r) = rx.try_recv() {
                if let Some(s) = &mut l.session {
                    s.apply_base(r);
                }
                l.rescale = None;
            }
        }
        let t_sheet = t0.elapsed();

        // the interface
        // Ctrl + and Ctrl - make the interface bigger and smaller, Ctrl 0 goes back to 100%
        {
            let sf = l.window.scale_factor() as f32;
            let now = ui_scale(&l.window, l.studio.cfg.ui_scale) / sf;
            let (up, down, reset) = l.ctx.input_mut(|i| {
                let m = egui::Modifiers::COMMAND;
                (i.consume_key(m, egui::Key::Plus) || i.consume_key(m, egui::Key::Equals), i.consume_key(m, egui::Key::Minus), i.consume_key(m, egui::Key::Num0))
            });
            let new = if up { Some(next_ui_size(now, true)) } else if down { Some(next_ui_size(now, false)) } else if reset { Some(1.0) } else { None };
            if let Some(v) = new {
                l.studio.cfg.ui_scale = v;
            }
        }
        let ppp = ui_scale(&l.window, l.studio.cfg.ui_scale);
        l.studio.ui_now = ppp / l.window.scale_factor() as f32;
        l.ctx.set_pixels_per_point(ppp);
        let mut raw = l.egui_state.take_egui_input(&l.window);
        // acceleration for the wheel over the scrollable panel on the left and in the map browser (not the sidebar, not a touchpad, and not for zooming)
        let over_panel = l.studio.maps.open || l.studio.cfg.panel_open && l.ctx.input(|i| i.pointer.latest_pos()).is_some_and(|p| p.x >= 152.0 && p.x < PANEL_W && p.y > 56.0);
        for ev in raw.events.iter_mut() {
            if let egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Line, delta, modifiers, .. } = ev {
                if over_panel && !modifiers.any() && delta.y != 0.0 {
                    let now = Instant::now();
                    let gap = l.wheel.last.map(|t| now.duration_since(t).as_secs_f32());
                    l.wheel.last = Some(now);
                    let k = l.wheel.next(gap, delta.y.signum() as i32);
                    delta.y *= k;
                }
            }
        }
        let sv = match &l.session {
            Some(s) => SessionView { loaded: true, clock: s.clock_ms, start: s.start_ms, end: s.end_ms, playing: s.playing, info: s.info.clone(), auto_offset: s.auto_offset_text(), link: s.map_link(), map_offset: Some(s.map_offset_ms) },
            None => SessionView::default(),
        };
        let t_prep = t0.elapsed();
        let mut out = UiOut::default();
        let studio = &mut l.studio;
        let full = l.ctx.run_ui(raw, |ui| {
            ui::draw(ui, studio, &sv, &mut out);
            // Global shortcuts run AFTER ui::draw so focused text boxes, sliders, and the motion dock win automatically.
            if !ui.ctx().memory(|m| m.focused().is_some()) {
                let (save_as, save, redo, undo) = ui.input_mut(|i| {
                    let cmd = egui::Modifiers::COMMAND;
                    let cmd_shift = egui::Modifiers::COMMAND | egui::Modifiers::SHIFT;
                    // Check Shift combinations first: egui's consume_key ignores extra Shift on plain Command shortcuts.
                    (
                        i.consume_key(cmd_shift, egui::Key::S),
                        i.consume_key(cmd, egui::Key::S),
                        i.consume_key(cmd_shift, egui::Key::Z) || i.consume_key(cmd, egui::Key::Y),
                        i.consume_key(cmd, egui::Key::Z),
                    )
                });
                if studio.mode == crate::studio::Mode::Skin {
                    if save_as && studio.skin_ed.current.is_some() {
                        studio.pick(crate::studio::PickKind::SkinEditSaveAs, crate::studio::How::Save);
                    } else if save {
                        studio.with_editor(crate::skin_editor::save_page);
                    }
                } else {
                    if save {
                        studio.save();
                    }
                    if undo {
                        crate::motion::undo(studio);
                    } else if redo {
                        crate::motion::redo(studio);
                    }
                    let (space, up, down, left, right, f2) = ui.input_mut(|i| {
                        let none = egui::Modifiers::NONE;
                        (
                            i.consume_key(none, egui::Key::Space),
                            i.consume_key(none, egui::Key::ArrowUp),
                            i.consume_key(none, egui::Key::ArrowDown),
                            i.consume_key(none, egui::Key::ArrowLeft),
                            i.consume_key(none, egui::Key::ArrowRight),
                            // F2 is "random" in osu!'s song select
                            i.consume_key(none, egui::Key::F2),
                        )
                    });
                    if space {
                        out.toggle_play = true;
                    }
                    if f2 && !studio.load.loading {
                        studio.new_map();
                    }
                    if up || down {
                        let v = (studio.cfg.volume + if up { 0.05 } else { -0.05 }).clamp(0.0, 1.0);
                        studio.cfg.volume = v;
                        studio.cfg.muted = v <= 0.0;
                        out.volume = Some(studio.effective_volume());
                    }
                    if left {
                        out.seek_by = Some(-5000.0);
                    } else if right {
                        out.seek_by = Some(5000.0);
                    }
                }
            }
        });
        let t_ui = t0.elapsed();
        l.egui_state.handle_platform_output(&l.window, full.platform_output);

        // what the interface asked of the session
        if let Some(s) = &mut l.session {
            if out.toggle_play {
                s.toggle_play();
            }
            if let Some(f) = out.seek {
                s.seek_to(s.start_ms + (s.end_ms - s.start_ms) * f);
            }
            if let Some(ms) = out.seek_by {
                s.seek_by(ms);
            }
            if let Some(v) = out.volume {
                s.set_volume(v);
            }
            if let Some(m) = out.mix {
                s.set_mix(m);
            }
            if let Some(v) = out.offset {
                s.set_offset(v);
            }
            if let Some(v) = out.cursor {
                s.set_cursor_scale(v);
            }
            if let Some(v) = out.cursor_visible {
                s.set_cursor_visible(v);
            }
            if let Some(v) = out.speed {
                s.set_speed(v);
            }
            if let Some(v) = out.hit_lighting {
                s.set_hit_lighting(v);
            }
            if let Some((a, b)) = out.snaking {
                s.set_snaking(a, b);
            }
            if let Some(hd) = out.hidden {
                s.set_hidden(hd);
            }
            if let Some((cs, ar, hr)) = out.difficulty {
                s.set_difficulty(cs, ar, hr);
                l.cs_ar_seen = (0.0, 0.0);
            }
        }
        let t_cmd = t0.elapsed();
        let size_px = (l.config.width as f32, l.config.height as f32);
        let vp_px = out.viewport.map(|r| [r.min.x * ppp, r.min.y * ppp, r.width() * ppp, r.height() * ppp]).unwrap_or([0.0, 0.0, size_px.0, size_px.1]);
        // what the view needs, from the window and the settings panel (the first frame has no layout yet)
        let from_window = ((size_px.0 - if l.studio.cfg.panel_open { PANEL_W * ppp } else { 0.0 }) / 640.0).min((size_px.1 - (46.0 + 360.0) * ppp) / 480.0);
        let from_layout = (vp_px[2] / 640.0).min(vp_px[3] / 480.0);
        if vp_px != l.last_vp {
            l.last_vp = vp_px;
            l.last_resize = Instant::now();
        }
        let mut want_ss = (if from_layout.is_finite() && from_layout > 0.2 && from_layout < 8.0 { from_layout } else { from_window }).clamp(0.4, 4.0);
        // the skin editor has no gameplay view, so there is no size to follow: without this the whole window counted as the view and the
        // skin sheet of the gameplay was rasterized again and again in the background
        if l.studio.mode == crate::studio::Mode::Skin {
            want_ss = l.session.as_ref().map(|s| s.built_ss).unwrap_or(want_ss);
        }

        if l.studio.load.pending.is_some() && l.rescale.is_none() {
            // a skin change carries on from the moment being played
            l.studio.load.resume = l.session.as_ref().map(|s| (s.clock_ms, s.playing));
            let gpu = (l.device.clone(), l.queue.clone(), l.format, (l.config.width, l.config.height));
            if l.studio.start_session_load(want_ss, gpu) {
                // another map is coming: this one's music eases out while it loads
                if let Some(s) = &mut l.session {
                    s.fade_out();
                }
            }
        }
        // keep the skin sharp when the window is resized: rasterize again once the size has settled
        if let Some(s) = &l.session {
            let off = (want_ss / s.built_ss - 1.0).abs();
            if off > 0.08 && l.rescale.is_none() && l.last_resize.elapsed() > Duration::from_millis(350) && !l.studio.load.loading {
                let job = s.rescale_job(want_ss);
                let (tx, rx) = std::sync::mpsc::channel();
                std::thread::spawn(move || {
                    let r = job();
                    let _ = tx.send(r);
                });
                l.rescale = Some(rx);
            }
        }
        // the seamless line follows the CS and AR of the map being played
        if let Some(s) = &l.session {
            let cs_ar = (s.map.cs, s.map.ar);
            if cs_ar != l.cs_ar_seen {
                l.cs_ar_seen = cs_ar;
                l.studio.map_cs_ar = Some(cs_ar);
                if l.studio.settings.is_seamless() {
                    l.studio.regen_pending = true;
                }
            }
        }

        // draw
        let t_a = t0.elapsed();
        let frame = match l.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(f) | wgpu::CurrentSurfaceTexture::Suboptimal(f) => f,
            _ => {
                l.surface.configure(&l.device, &l.config);
                l.window.request_redraw();
                return;
            }
        };
        let t_acq = t0.elapsed();
        let view = frame.texture.create_view(&Default::default());
        // the interface, split where a window over everything starts (ui.rs marks the place): what is under it is drawn into a
        // texture of its own and shown blurred
        let mut below = full.shapes;
        let above = below.iter().position(|c| matches!(&c.shape, egui::Shape::Rect(r) if r.rect == crate::ui::BLUR_MARK)).map(|i| {
            let mut rest = below.split_off(i);
            let amount = match rest.remove(0).shape {
                egui::Shape::Rect(r) => r.fill.r() as f32 / 255.0,
                _ => 1.0,
            };
            (rest, amount)
        });
        let scene_view = if above.is_some() { l.blur.target(&l.device, (l.config.width, l.config.height)) } else { view.clone() };
        // the skin editor has no gameplay: it is held (and silent) while that half of the application is open, and goes on when it is left
        let in_skin = l.studio.mode == crate::studio::Mode::Skin;
        if in_skin != l.was_in_skin {
            l.was_in_skin = in_skin;
            if let Some(s) = &mut l.session {
                if in_skin {
                    l.resume_after_skin = s.playing;
                    s.set_playing(false);
                } else if l.resume_after_skin {
                    s.set_playing(true);
                }
            }
        }
        if let Some(s) = l.session.as_mut().filter(|_| !in_skin) {
            s.advance(dt);
            if s.ended {
                // the map has played out: a random one goes on to the next, a chosen one plays again
                if l.studio.cfg.map == "random" {
                    if l.studio.load.pending.is_none() && !l.studio.load.loading {
                        l.studio.new_map();
                    }
                } else {
                    s.restart();
                }
            }
            s.set_viewport(vp_px[0], vp_px[1], vp_px[2], vp_px[3]);
            s.render(&scene_view);
        } else {
            // nothing loaded yet: just the background
            let mut enc = l.device.create_command_encoder(&Default::default());
            drop(enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: &scene_view, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color { r: 0.0, g: 0.0, b: 0.0, a: 1.0 }), store: wgpu::StoreOp::Store } })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            }));
            l.queue.submit(Some(enc.finish()));
        }
        let t_scene = t0.elapsed();
        // the interface on top
        // when egui wants nothing drawn soon (nothing is animating): how long it can wait
        for (id, deltas) in &full.textures_delta.set {
            for d in deltas.iter() {
                l.egui_renderer.update_texture(&l.device, &l.queue, *id, d);
            }
        }
        draw_ui(l, below, full.pixels_per_point, &scene_view);
        if let Some((above, amount)) = above {
            l.blur.draw(&l.device, &l.queue, &view, amount);
            draw_ui(l, above, full.pixels_per_point, &view);
        }
        for id in &full.textures_delta.free {
            l.egui_renderer.free_texture(id);
        }
        let t_render = t0.elapsed();
        l.window.pre_present_notify();
        l.queue.present(frame);
        let t_present = t0.elapsed();
        let _ = l.format;
        wait_for_refresh();
        // A frame much longer than the usual one (2.5 times, and over 6 ms: three missed refreshes at 480 Hz, a missed one at 144 and
        // 60 Hz) is a hitch the eye can catch: where its time went goes into the log next to the settings, with the time of day, so a
        // stutter that was seen can be found. STUDIO_SLOW_MS sets the limit by hand.
        static SLOW_MS: std::sync::LazyLock<Option<f32>> = std::sync::LazyLock::new(|| std::env::var("STUDIO_SLOW_MS").ok().and_then(|v| v.parse().ok()));
        let total_ms = t0.elapsed().as_secs_f32() * 1000.0;
        let limit = SLOW_MS.unwrap_or((2.5 * l.frame_avg_ms).max(6.0));
        // (a hitch counts for little in the average, so one long frame does not hide the next)
        l.frame_avg_ms += (total_ms.min(l.frame_avg_ms * 1.5) - l.frame_avg_ms) * 0.02;
        if total_ms > limit {
            if let Some(dir) = std::env::var_os("APPDATA") {
                use std::io::Write;
                let ms = |d: Duration| d.as_secs_f64() * 1000.0;
                let unix = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0);
                if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(std::path::Path::new(&dir).join("skin-studio").join("slow-frames.log")) {
                    let _ = writeln!(f, "unix {unix:.2}, at {:.1} s, skin={} total {:.1} ms (usual {:.1}): prepare {:.1} (new map {:.1}, regen {:.1}, sheet {:.1}), ui {:.1}, commands {:.1}, render {:.1} (acquire {:.1}, gameplay {:.1}, interface {:.1}), present {:.1}, display wait {:.1}", APP_START.elapsed().as_secs_f64(), in_skin, total_ms, l.frame_avg_ms, ms(t_prep), ms(t_drain), ms(t_regen - t_drain), ms(t_sheet - t_regen), ms(t_ui - t_prep), ms(t_cmd - t_ui), ms(t_render.saturating_sub(t_a)), ms(t_acq.saturating_sub(t_a)), ms(t_scene - t_acq), ms(t_render - t_scene), ms(t_present - t_render), ms(t0.elapsed() - t_present));
                }
            }
        }
        // (not while a slider is held: the file is written when it is let go)
        if !l.ctx.input(|i| i.pointer.any_down()) {
            l.studio.save_config();
        }
        l.fps_count += 1;
        if l.fps_since.elapsed() >= Duration::from_secs(2) {
            if std::env::var("STUDIO_FPS").is_ok() {
                eprintln!("{:.0} frames/s, {:.2} ms of work", l.fps_count as f64 / l.fps_since.elapsed().as_secs_f64(), t0.elapsed().as_secs_f64() * 1000.0);
            }
            l.fps_count = 0;
            l.fps_since = Instant::now();
        }
        // Drawn once per display refresh in every tab. (Waiting on a timer instead made the skin editor stutter, and window dragging
        // crawl at a few frames a second, because Windows runs its own loop while a window is dragged.)
        el.set_control_flow(ControlFlow::Poll);
        l.window.request_redraw();
    }
}

fn install_session(l: &mut Live, s: Box<Session>) {
    let mut s = *s;
    // the window may have changed size while it was built
    let size = (l.config.width, l.config.height);
    s.resize(size);
    // the map the worker picked decides how the seamless line is spaced
    l.cs_ar_seen = (0.0, 0.0);
    // (the worker built it with the frames of when it started; only newer ones are uploaded here)
    if !s.follows(&l.studio.atlas) {
        s.set_follow(l.studio.atlas.clone());
    }
    // after a skin change the same map carries on from where the old session has got to, not from where it was when loading began
    if let (Some(old), Some(_)) = (&l.session, l.studio.load.resume) {
        if old.map_path_eq(&s) {
            s.seek_to(old.clock_ms);
            s.set_playing(old.playing);
        }
    }
    s.start();
    // the old music eases out under the new one; the rest of the old session (its textures and buffers) is freed on another thread
    if let Some(mut old) = l.session.replace(s) {
        if let Some(f) = old.take_fading() {
            l.fading.push(f);
        }
        std::thread::spawn(move || drop(old));
    }
    l.studio.load.loading = false;
    l.studio.load.error.clear();
}

pub fn run() {
    std::sync::LazyLock::force(&APP_START);
    share_the_cpu();
    // (before anything looks for a copy there)
    game::move_old_work_dir();
    let early = std::thread::spawn(|| early_gpu(power_preference()));
    // lazer's library, read while the window is made: the first map and the list of skins come from it
    std::thread::spawn(|| game::realm::lazer_dir().map(|d| game::realm::library(&d)));
    // the copies of lazer's maps and skins that earlier versions made (they are read where lazer keeps them now), once
    let started = std::time::SystemTime::now();
    std::thread::spawn(move || game::realm::drop_old_copies(started));
    let cfg = crate::paths::Config::load();
    engine::gpu::set_high_performance(cfg.high_performance_gpu);
    engine::gpu::set_allowed(cfg.gpu_edits);
    crate::theme::set_reduce_motion(cfg.reduce_motion);
    let mut builder = EventLoop::<accesskit_winit::Event>::with_user_event();
    #[cfg(windows)]
    {
        use winit::platform::windows::EventLoopBuilderExtWindows;
        builder.with_any_thread(true);
    }
    let event_loop = builder.build().expect("event loop");
    let mut app = App::new(event_loop.create_proxy(), early);
    event_loop.run_app(&mut app).expect("run");
}

/// The window's thread draws every frame, so it must not wait for the edits, the skin loading and the scans (rayon's pool): those
/// get one core fewer than the machine has (left to the window, the music and the rest of the system) and a lower priority, and the
/// window's thread a higher one, so on a busy machine a frame is drawn first and the work done in the time between.
fn share_the_cpu() {
    let n = std::thread::available_parallelism().map_or(2, |n| n.get());
    let _ = rayon::ThreadPoolBuilder::new().num_threads(n.saturating_sub(1).max(1)).start_handler(|_| set_thread_priority(false)).build_global();
    set_thread_priority(true);
}

/// Above normal for the window's thread (`ui`), below normal for a worker. (Windows only; elsewhere the default.)
fn set_thread_priority(ui: bool) {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_ABOVE_NORMAL, THREAD_PRIORITY_BELOW_NORMAL};
        SetThreadPriority(GetCurrentThread(), if ui { THREAD_PRIORITY_ABOVE_NORMAL } else { THREAD_PRIORITY_BELOW_NORMAL });
    }
    #[cfg(not(windows))]
    let _ = ui;
}

#[cfg(test)]
mod scale_tests {
    use super::*;

    #[test]
    fn the_wheel_speeds_up_in_a_run_of_notches_and_starts_again_after_a_pause_or_a_turn() {
        let mut w = Wheel::default();
        // a notch or two: normal
        assert_eq!(w.next(None, -1), 1.0);
        assert_eq!(w.next(Some(0.3), -1), 1.0, "after a pause it starts again");
        assert_eq!(w.next(Some(0.05), -1), 1.0);
        // a fast run: faster and faster, up to a limit
        let run: Vec<f32> = (0..30).map(|_| w.next(Some(0.03), -1)).collect();
        assert!(run.windows(2).all(|p| p[1] >= p[0]) && run[5] > 1.5 && run[29] == 10.0, "{run:?}");
        // turning the wheel back, or a pause, ends it
        assert_eq!(w.next(Some(0.03), 1), 1.0);
        for _ in 0..10 {
            w.next(Some(0.03), 1);
        }
        assert_eq!(w.next(Some(0.5), 1), 1.0);
    }

    #[test]
    fn the_interface_size_steps_up_and_down_through_the_list() {
        assert_eq!(next_ui_size(1.0, true), 1.1);
        assert_eq!(next_ui_size(1.0, false), 0.9);
        assert_eq!(next_ui_size(1.37, true), 1.4, "from an in-between size to the next one");
        assert_eq!(next_ui_size(1.37, false), 1.3);
        assert_eq!(next_ui_size(2.0, true), 2.0);
        assert_eq!(next_ui_size(0.5, false), 0.5);
        assert_eq!(next_ui_size(0.7, false), 0.6);
        assert!(UI_SIZES.windows(2).all(|w| w[0] < w[1]));
    }
}
