mod app;
#[cfg(target_os = "android")]
mod android_support;
#[cfg(target_os = "android")]
mod android_video;
mod audio;
mod config;
mod deps;
mod download;
mod file_browser;
mod file_dialog;
mod glass;
mod library;
#[cfg(windows)]
mod media_session;
mod mini_player;
mod platform;
mod queue;
mod shell_register;
mod spatial;
mod theme;
#[cfg(windows)]
mod tray;
mod ui;
mod visualizer;
mod video_bg;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use egui::ViewportId;
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::{Window, WindowId};

use crate::app::{PlayerApp, WindowEdge, WindowRequest};
use crate::config::GlassTone;
use crate::glass::{GlassShapeSpec, GlassSlot, GlassSpec};

const CONTENT_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;

#[cfg(not(target_os = "android"))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut paths: Vec<PathBuf> = Vec::new();
    let mut autoplay = false;
    let mut open_downloads = false;
    let mut download_url: Option<String> = None;

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--play" => autoplay = true,
            "--downloads" => open_downloads = true,
            "--download" => {
                if let Some(url) = args.next() {
                    download_url = Some(url);
                    open_downloads = true;
                }
            }
            "--help" | "-h" => {
                println!("BR1 Player");
                println!("Usage: br1_player [options] [file or folder ...]");
                println!();
                println!("  --play             start playing the first track after loading");
                println!("  --downloads        open the download page at startup");
                println!("  --download <url>   open the download page and start downloading a link");
                println!("  --help             show this help");
                return Ok(());
            }
            other if !other.starts_with("--") => paths.push(PathBuf::from(other)),
            _ => {}
        }
    }

    // Opening a song from Explorer ("Open with", or a double click once BR1
    // Player is the default) passes its path: play it straight away.
    if paths.iter().any(|path| path.is_file() && library::is_audio(path)) {
        autoplay = true;
    }

    // List BR1 Player in Windows as a music player ("Open with" and
    // Settings → Default apps). Debug builds skip it so `cargo run` does
    // not point the associations at target\debug.
    #[cfg(not(debug_assertions))]
    shell_register::register();

    // Before any window exists: a fixed taskbar identity, so the taskbar
    // button takes the window's own logo (see window_shape::set_app_id).
    window_shape::set_app_id();
    let event_loop = EventLoop::new()?;
    event_loop.set_control_flow(ControlFlow::Wait);

    let mut app = App::new(paths, autoplay, open_downloads, download_url);
    // `BR1_MOBILE=1` opens the phone layout in a phone-sized window, to see
    // and test the Android UI on the desktop.
    app.mobile = std::env::var_os("BR1_MOBILE").is_some_and(|value| value == "1");
    app.safe_area_override = std::env::var("BR1_SAFE_AREA").ok().and_then(|value| {
        let (top, bottom) = value.split_once(',')?;
        Some((top.trim().parse().ok()?, bottom.trim().parse().ok()?))
    });
    // The tray's events arrive on other threads; they wake the loop with
    // an empty user event.
    app.proxy = Some(event_loop.create_proxy());
    event_loop.run_app(&mut app)?;
    Ok(())
}

/// Android entry point, called by the NativeActivity on its own thread.
#[cfg(target_os = "android")]
#[no_mangle]
fn android_main(android: winit::platform::android::activity::AndroidApp) {
    use winit::platform::android::EventLoopBuilderExtAndroid;

    // Settings, HRTF sets and covers go to the app's private storage.
    if let Some(dir) = android.internal_data_path() {
        platform::set_android_data(dir);
    }
    android_support::request_music_permission(&android);

    let event_loop = match EventLoop::builder().with_android_app(android.clone()).build() {
        Ok(event_loop) => event_loop,
        Err(err) => {
            eprintln!("BR1 Player could not start: {err}");
            return;
        }
    };
    event_loop.set_control_flow(ControlFlow::Wait);
    let mut app = App::new(Vec::new(), false, false, None);
    app.mobile = true;
    // The app draws under the (translucent) status and navigation bars;
    // their heights become the layout's top and bottom insets.
    app.bar_insets_px = android_support::system_bar_heights(&android);
    app.android = Some(android);
    app.proxy = Some(event_loop.create_proxy());
    if let Err(err) = event_loop.run_app(&mut app) {
        eprintln!("BR1 Player stopped: {err}");
    }
}

struct App {
    initial_paths: Vec<PathBuf>,
    /// Phone layout (Android, or `BR1_MOBILE=1` on the desktop).
    mobile: bool,
    /// The Android activity: soft keyboard, and the surface across
    /// pause / resume.
    #[cfg(target_os = "android")]
    android: Option<winit::platform::android::activity::AndroidApp>,
    /// Whether the on-screen keyboard was last asked to show.
    #[cfg(target_os = "android")]
    keyboard_shown: bool,
    autoplay: bool,
    open_downloads: bool,
    download_url: Option<String>,

    window: Option<Arc<Window>>,
    egui_ctx: egui::Context,
    egui_state: Option<egui_winit::State>,
    gpu: Option<Gpu>,
    player: Option<PlayerApp>,
    liquid: Option<Liquid>,
    last_frame: Instant,
    /// Fingerprint and size of the last background (what the glass
    /// refracts), so the glass can reuse its blur while it stays the same.
    content_fingerprint: Option<(u64, u32, u32)>,
    /// The background must count as changed on the next frame (a new
    /// offscreen texture after an Android resume).
    content_reset: bool,
    /// Height of the status bar (top) and navigation bar (bottom) the app
    /// draws under on Android, in physical pixels.
    bar_insets_px: (f32, f32),
    /// `BR1_SAFE_AREA=top,bottom` (points): pretend there are system bars,
    /// to check the phone layout's insets on the desktop.
    safe_area_override: Option<(f32, f32)>,
    /// The close control was pressed; the event loop exits on its next turn.
    exit_requested: bool,
    /// Size and corner radius (physical px) of the rounded window region last
    /// applied, so it is only rebuilt when one of them changes.
    window_shape: Option<(u32, u32, u32)>,
    proxy: Option<winit::event_loop::EventLoopProxy<()>>,
    #[cfg(windows)]
    tray: Option<tray::Tray>,
    /// The Windows media session, so Windows and other apps see what plays.
    #[cfg(windows)]
    media: Option<media_session::MediaSession>,
    /// The mini player opened from the tray icon, while it is open.
    mini: Option<mini_player::MiniPlayer>,
    /// When the mini player last closed: a click on the tray icon that
    /// closed it (by taking focus) must not reopen it straight away.
    mini_closed_at: Option<Instant>,
    /// Which popup that was.
    mini_closed_kind: Option<mini_player::PopupKind>,
}

impl App {
    fn new(
        initial_paths: Vec<PathBuf>,
        autoplay: bool,
        open_downloads: bool,
        download_url: Option<String>,
    ) -> Self {
        Self {
            initial_paths,
            mobile: false,
            #[cfg(target_os = "android")]
            android: None,
            #[cfg(target_os = "android")]
            keyboard_shown: false,
            autoplay,
            open_downloads,
            download_url,
            window: None,
            egui_ctx: egui::Context::default(),
            egui_state: None,
            gpu: None,
            player: None,
            liquid: None,
            last_frame: Instant::now(),
            content_fingerprint: None,
            content_reset: false,
            bar_insets_px: (0.0, 0.0),
            safe_area_override: None,
            exit_requested: false,
            window_shape: None,
            proxy: None,
            #[cfg(windows)]
            tray: None,
            #[cfg(windows)]
            media: None,
            mini: None,
            mini_closed_at: None,
            mini_closed_kind: None,
        }
    }

    fn close_mini_player(&mut self) {
        if let Some(mini) = self.mini.take() {
            self.mini_closed_at = Some(Instant::now());
            self.mini_closed_kind = Some(mini.kind);
        }
    }

    fn show_main_window(&self) {
        if let Some(window) = &self.window {
            window.set_visible(true);
            window.set_minimized(false);
            window.focus_window();
            window.request_redraw();
        }
    }

    /// Carries out presses on the Windows media controls (media keys, volume
    /// flyout, other apps) and tells Windows what is playing.
    #[cfg(windows)]
    fn handle_media_session(&mut self) {
        let (Some(media), Some(player)) = (self.media.as_mut(), self.player.as_mut()) else {
            return;
        };
        let commands = media.poll(&player.now_playing());
        let pressed = !commands.is_empty();
        for command in commands {
            player.remote(command);
        }
        media.sync(&player.now_playing(), player.now_playing_art());
        if pressed {
            if let Some(window) = &self.window {
                window.request_redraw();
            }
        }
    }

    /// Carries out tray clicks and keeps the tray menu up to date.
    #[cfg(windows)]
    fn handle_tray(&mut self, event_loop: &ActiveEventLoop) {
        let Some(tray) = self.tray.as_mut() else {
            return;
        };
        let actions = tray.poll();
        if let Some(player) = self.player.as_ref() {
            tray.sync(&player.now_playing());
        }
        for action in actions {
            match action {
                tray::TrayAction::ShowWindow => {
                    self.close_mini_player();
                    self.show_main_window();
                }
                tray::TrayAction::TogglePopup(kind, anchor) => {
                    // A click on the icon while its popup is open first
                    // takes focus away (closing it); don't reopen it then.
                    let just_closed = self.mini_closed_kind == Some(kind)
                        && self
                            .mini_closed_at
                            .is_some_and(|at| at.elapsed().as_millis() < 400);
                    let same_open = self.mini.as_ref().is_some_and(|mini| mini.kind == kind);
                    self.close_mini_player();
                    if !same_open && !just_closed {
                        if let Some(gpu) = self.gpu.as_ref() {
                            self.mini = mini_player::MiniPlayer::open(
                                event_loop,
                                gpu,
                                (anchor.x, anchor.y, anchor.width, anchor.height),
                                kind,
                            );
                        }
                    }
                }
            }
        }
    }

    /// Window events of the mini player; true when the event was its own.
    fn mini_player_event(&mut self, window_id: WindowId, event: &WindowEvent) -> bool {
        let Some(mini) = self.mini.as_mut() else {
            return false;
        };
        if mini.window.id() != window_id {
            return false;
        }
        match event {
            WindowEvent::Focused(false) | WindowEvent::CloseRequested => {
                self.close_mini_player();
            }
            WindowEvent::RedrawRequested => {
                let action = match (self.gpu.as_ref(), self.player.as_mut()) {
                    (Some(gpu), Some(player)) => mini.render(gpu, player),
                    _ => None,
                };
                match action {
                    Some(mini_player::MiniAction::ShowMainWindow) => {
                        self.close_mini_player();
                        self.show_main_window();
                    }
                    Some(mini_player::MiniAction::Quit) => {
                        self.close_mini_player();
                        if let Some(player) = self.player.as_mut() {
                            player.on_close();
                        }
                        self.exit_requested = true;
                    }
                    Some(mini_player::MiniAction::Close) => self.close_mini_player(),
                    None => {}
                }
            }
            other => {
                if mini.on_event(other) {
                    mini.window.request_redraw();
                }
            }
        }
        true
    }

    /// Carries out what the player's own title-bar controls asked for, and
    /// keeps the rounded window region in step with the window size.
    fn apply_window_requests(&mut self, window: &Window) {
        let Some(player) = self.player.as_mut() else {
            return;
        };
        if let Some(request) = player.window_request.take() {
            match request {
                WindowRequest::Minimize => window.set_minimized(true),
                WindowRequest::ToggleMaximize => window.set_maximized(!window.is_maximized()),
                WindowRequest::Close => {
                    player.on_close();
                    self.exit_requested = true;
                }
                WindowRequest::Drag => {
                    let _ = window.drag_window();
                }
                WindowRequest::Resize(edge) => {
                    use winit::window::ResizeDirection as Dir;
                    let direction = match edge {
                        WindowEdge::North => Dir::North,
                        WindowEdge::South => Dir::South,
                        WindowEdge::East => Dir::East,
                        WindowEdge::West => Dir::West,
                        WindowEdge::NorthEast => Dir::NorthEast,
                        WindowEdge::NorthWest => Dir::NorthWest,
                        WindowEdge::SouthEast => Dir::SouthEast,
                        WindowEdge::SouthWest => Dir::SouthWest,
                    };
                    let _ = window.drag_resize_window(direction);
                }
            }
        }

        player.window_maximized = window.is_maximized();
        // Only the frameless desktop window is shaped; the phone layout
        // keeps a normal window (or the activity's, on Android).
        if !player.custom_frame {
            return;
        }
        let size = window.inner_size();
        let radius = (player.window_corner_radius() * window.scale_factor() as f32).round() as u32;
        let shape = (size.width, size.height, radius);
        if self.window_shape != Some(shape) && size.width > 0 && size.height > 0 {
            window_shape::set_rounded(window, size.width, size.height, radius);
            self.window_shape = Some(shape);
        }
    }

    fn render(&mut self) {
        let Some(window) = self.window.clone() else {
            return;
        };
        let Some(gpu) = self.gpu.as_mut() else {
            return;
        };
        let Some(state) = self.egui_state.as_mut() else {
            return;
        };
        let Some(player) = self.player.as_mut() else {
            return;
        };
        let Some(liquid) = self.liquid.as_mut() else {
            return;
        };

        let size = window.inner_size();
        if size.width == 0 || size.height == 0 {
            return;
        }
        gpu.ensure_size(size.width, size.height);

        let raw_input = state.take_egui_input(&window);
        // Keep the phone UI clear of the status and navigation bars.
        let (safe_top, safe_bottom) = self.safe_area_override.unwrap_or_else(|| {
            let scale = window.scale_factor() as f32;
            (self.bar_insets_px.0 / scale, self.bar_insets_px.1 / scale)
        });
        player.safe_top = safe_top;
        player.safe_bottom = safe_bottom;
        // The phone's own file picker (background photo and video).
        #[cfg(target_os = "android")]
        if let Some(android) = &self.android {
            if let Some(purpose) = player.take_system_pick_request() {
                let (kind, mime) = match purpose {
                    crate::file_browser::PickPurpose::BackgroundVideo => (2, "video/*"),
                    _ => (1, "image/*"),
                };
                if let Err(error) = android_support::pick_media(android, kind, mime) {
                    player.system_pick_done(Err(error));
                }
            }
            if player.system_pick_pending() {
                match android_support::take_picked(android) {
                    Some(android_support::Picked::File(_, path)) => {
                        player.system_pick_done(Ok(Some(PathBuf::from(path))));
                    }
                    Some(android_support::Picked::Cancelled) => player.system_pick_done(Ok(None)),
                    Some(android_support::Picked::Failed(error)) => {
                        player.system_pick_done(Err(error));
                    }
                    None => {}
                }
            }
        }
        player.update_logic(&self.egui_ctx);
        glass::begin_frame();

        let mut content_shape_count = 0usize;
        let output = self.egui_ctx.run_ui(raw_input, |ui| {
            player.draw_background(ui);
            content_shape_count = self.egui_ctx.graphics(|graphics| {
                graphics
                    .get(egui::LayerId::background())
                    .map(|list| list.all_entries().len())
                    .unwrap_or(0)
            });
            player.draw_foreground(ui);
        });
        let specs = glass::take_specs();

        let egui::FullOutput {
            platform_output,
            mut textures_delta,
            mut shapes,
            pixels_per_point,
            ..
        } = output;

        // A focused text field asks for text input; on Android that is
        // the cue to show the on-screen keyboard.
        #[cfg(target_os = "android")]
        let wants_text = platform_output.ime.is_some();
        state.handle_platform_output(&window, platform_output);
        #[cfg(target_os = "android")]
        if let Some(android) = &self.android {
            android_support::sync_soft_keyboard(android, wants_text, &mut self.keyboard_shown);
        }
        let split = content_shape_count.min(shapes.len());
        let foreground_shapes = shapes.split_off(split);
        let background_shapes = shapes;
        let background_primitives =
            self.egui_ctx.tessellate(background_shapes, pixels_per_point);
        // Did what the glass refracts change since the last frame? If not,
        // the glass reuses its blur pyramid, the costly part (above all on
        // a phone, where scrolling moves only the glass, not the frame).
        let fingerprint = (
            primitives_fingerprint(&background_primitives),
            size.width,
            size.height,
        );
        let content_changed = self.content_reset
            || self.content_fingerprint != Some(fingerprint)
            || !textures_delta.set.is_empty()
            || player.background_animating();
        self.content_fingerprint = Some(fingerprint);
        self.content_reset = false;
        let foreground_primitives =
            self.egui_ctx.tessellate(foreground_shapes, pixels_per_point);
        let screen_descriptor = egui_wgpu::ScreenDescriptor {
            size_in_pixels: [size.width, size.height],
            pixels_per_point,
        };

        apply_textures(
            &mut gpu.renderer_content,
            &gpu.device,
            &gpu.queue,
            &textures_delta,
        );
        apply_textures(
            &mut gpu.renderer_surface,
            &gpu.device,
            &gpu.queue,
            &textures_delta,
        );

        let mut encoder = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("def-player encoder"),
            });
        let background_extra = gpu.renderer_content.update_buffers(
            &gpu.device,
            &gpu.queue,
            &mut encoder,
            &background_primitives,
            &screen_descriptor,
        );
        let foreground_extra = gpu.renderer_surface.update_buffers(
            &gpu.device,
            &gpu.queue,
            &mut encoder,
            &foreground_primitives,
            &screen_descriptor,
        );
        if !background_extra.is_empty() {
            gpu.queue.submit(background_extra);
        }
        if !foreground_extra.is_empty() {
            gpu.queue.submit(foreground_extra);
        }

        {
            let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("egui background pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &gpu.content.view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: 0.0,
                            g: 0.0,
                            b: 0.0,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                    depth_slice: None,
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            gpu.renderer_content.render(
                &mut pass.forget_lifetime(),
                &background_primitives,
                &screen_descriptor,
            );
        }

        let dt = self.last_frame.elapsed().as_secs_f32().min(0.25);
        self.last_frame = Instant::now();
        liquid.sync(&specs, &self.egui_ctx, dt);

        let current = match gpu.surface.as_ref() {
            Some(surface) => surface.get_current_texture(),
            // In the background (Android): nothing to draw on.
            None => return,
        };
        let surface_texture = match current {
            wgpu::CurrentSurfaceTexture::Success(texture) => texture,
            wgpu::CurrentSurfaceTexture::Suboptimal(texture) => texture,
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                gpu.configure();
                return;
            }
            wgpu::CurrentSurfaceTexture::Timeout
            | wgpu::CurrentSurfaceTexture::Occluded
            | wgpu::CurrentSurfaceTexture::Validation => return,
        };
        let target_view = surface_texture
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());

        let liquid_frame = liquid_rust::Frame {
            content: &gpu.content.view,
            target: &target_view,
            size: (size.width, size.height),
            scale: pixels_per_point,
            content_changed,
        };
        liquid
            .renderer
            .render(&gpu.device, &gpu.queue, &mut encoder, &liquid_frame, &liquid.scene);

        {
            let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("egui foreground pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target_view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                    depth_slice: None,
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            gpu.renderer_surface.render(
                &mut pass.forget_lifetime(),
                &foreground_primitives,
                &screen_descriptor,
            );
        }

        gpu.queue.submit(std::iter::once(encoder.finish()));
        gpu.queue.present(surface_texture);

        for id in &textures_delta.free {
            gpu.renderer_content.free_texture(id);
            gpu.renderer_surface.free_texture(id);
        }
        textures_delta.clear();
    }
}

/// A cheap fingerprint of tessellated egui output: clip rects, textures and
/// every vertex. Equal fingerprints mean the same picture (barring a texture
/// whose pixels changed, which `textures_delta` reports separately).
fn primitives_fingerprint(primitives: &[egui::ClippedPrimitive]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let mut mix = |value: u64| {
        hash = (hash ^ value).wrapping_mul(0x0000_0100_0000_01b3).rotate_left(5);
    };
    for primitive in primitives {
        let clip = primitive.clip_rect;
        mix(((clip.min.x.to_bits() as u64) << 32) | clip.min.y.to_bits() as u64);
        mix(((clip.max.x.to_bits() as u64) << 32) | clip.max.y.to_bits() as u64);
        match &primitive.primitive {
            egui::epaint::Primitive::Mesh(mesh) => {
                mix(match mesh.texture_id {
                    egui::TextureId::Managed(id) => id,
                    egui::TextureId::User(id) => id ^ (1 << 63),
                });
                mix(mesh.indices.len() as u64);
                for vertex in &mesh.vertices {
                    mix(((vertex.pos.x.to_bits() as u64) << 32) | vertex.pos.y.to_bits() as u64);
                    mix(((vertex.uv.x.to_bits() as u64) << 32) | vertex.uv.y.to_bits() as u64);
                    mix(u32::from_le_bytes(vertex.color.to_array()) as u64);
                }
            }
            egui::epaint::Primitive::Callback(_) => mix(u64::MAX),
        }
    }
    hash
}

fn apply_textures(
    renderer: &mut egui_wgpu::Renderer,
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    delta: &egui::TexturesDelta,
) {
    for (id, deltas) in &delta.set {
        for image in deltas {
            renderer.update_texture(device, queue, *id, image);
        }
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if let Some(window) = self.window.clone() {
            // Back from the background (Android): the old surface is gone,
            // make a new one on the same window. Everything else survives.
            if let Some(gpu) = self.gpu.as_mut() {
                if let Err(err) = gpu.resume(window.clone()) {
                    eprintln!("could not rebuild the window surface: {err}");
                }
                // The offscreen background texture is new: rebuild the blur.
                self.content_reset = true;
            }
            // Back in front, maybe from the "allow access to music"
            // prompt: pick up what the music folder holds now.
            if self.mobile {
                if let Some(player) = self.player.as_mut() {
                    player.rescan_library();
                }
            }
            window.request_redraw();
            return;
        }

        let attributes = if cfg!(target_os = "android") {
            // The activity's window: full screen, no size of our own.
            Window::default_attributes().with_title("BR1 Player")
        } else if self.mobile {
            // The phone layout on the desktop: a phone-sized, normal window.
            with_app_icon(Window::default_attributes())
                .with_title("BR1 Player — phone layout")
                .with_inner_size(LogicalSize::new(400.0, 860.0))
                .with_min_inner_size(LogicalSize::new(320.0, 560.0))
        } else {
            with_app_icon(Window::default_attributes())
                .with_title("BR1 Player")
                // The app draws its own title bar (controls beside the
                // settings gear) and rounds the window corners itself.
                .with_decorations(false)
                .with_inner_size(LogicalSize::new(1180.0, 760.0))
                .with_min_inner_size(LogicalSize::new(900.0, 560.0))
        };
        let window = Arc::new(
            event_loop
                .create_window(attributes)
                .expect("failed to create the BR1 Player window"),
        );
        window_shape::set_app_icon(&window);

        let gpu = pollster::block_on(Gpu::new(window.clone())).expect("failed to start wgpu");
        let egui_state = egui_winit::State::new(
            self.egui_ctx.clone(),
            ViewportId::ROOT,
            window.as_ref(),
            Some(window.scale_factor() as f32),
            None,
            Some(gpu.device.limits().max_texture_dimension_2d as usize),
        );
        let mut player = PlayerApp::new(
            &self.egui_ctx,
            std::mem::take(&mut self.initial_paths),
            self.autoplay,
            self.open_downloads,
            self.download_url.take(),
            true,
        );
        player.mobile = self.mobile;
        player.custom_frame = !self.mobile;
        player.open_picker_from_env();
        let liquid = Liquid::new(&gpu.device, gpu.config.format);

        self.window = Some(window.clone());
        self.egui_state = Some(egui_state);
        self.gpu = Some(gpu);
        self.player = Some(player);
        self.liquid = Some(liquid);
        self.last_frame = Instant::now();

        #[cfg(windows)]
        if let Some(proxy) = self.proxy.clone() {
            self.tray = match tray::Tray::new(proxy.clone()) {
                Ok(tray) => {
                    config::audit("tray icon ready");
                    eprintln!("tray icon ready");
                    Some(tray)
                }
                Err(err) => {
                    config::audit(&format!("tray icon unavailable: {err}"));
                    eprintln!("tray icon unavailable: {err}");
                    None
                }
            };

            self.media = match media_session::MediaSession::new(&window, proxy) {
                Ok(media) => {
                    config::audit("media session ready");
                    Some(media)
                }
                Err(err) => {
                    config::audit(&format!("media session unavailable: {err}"));
                    eprintln!("media session unavailable: {err}");
                    None
                }
            };
        }

        window.request_redraw();
    }

    /// The app went to the background (Android): its window surface is
    /// about to be destroyed, so let go of it. Playback keeps going.
    fn suspended(&mut self, _event_loop: &ActiveEventLoop) {
        if let Some(gpu) = self.gpu.as_mut() {
            gpu.suspend();
        }
        if let Some(player) = self.player.as_mut() {
            player.save_now();
        }
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        window_id: WindowId,
        event: WindowEvent,
    ) {
        if self.mini_player_event(window_id, &event) {
            return;
        }
        let Some(window) = self.window.clone() else {
            return;
        };
        if window.id() != window_id {
            return;
        }

        let response = self
            .egui_state
            .as_mut()
            .map(|state| state.on_window_event(&window, &event));
        let repaint = response.map(|response| response.repaint).unwrap_or(false);

        match event {
            WindowEvent::CloseRequested => {
                if let Some(player) = self.player.as_mut() {
                    player.on_close();
                }
                event_loop.exit();
            }
            WindowEvent::Resized(size) => {
                if let Some(gpu) = self.gpu.as_mut() {
                    gpu.ensure_size(size.width, size.height);
                }
                self.apply_window_requests(&window);
                window.request_redraw();
            }
            WindowEvent::ScaleFactorChanged { .. } => {
                let size = window.inner_size();
                if let Some(gpu) = self.gpu.as_mut() {
                    gpu.ensure_size(size.width, size.height);
                }
                window.request_redraw();
            }
            WindowEvent::RedrawRequested => {
                self.render();
                self.apply_window_requests(&window);
            }
            _ => {}
        }

        if repaint {
            window.request_redraw();
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        #[cfg(windows)]
        self.handle_tray(event_loop);
        #[cfg(windows)]
        self.handle_media_session();
        if self.exit_requested {
            event_loop.exit();
            return;
        }
        // The mini player shows live progress while it is open.
        if let Some(mini) = &self.mini {
            mini.window.request_redraw();
        }
        let liquid_animating = self.liquid.as_ref().is_some_and(|liquid| liquid.animating);
        if self.egui_ctx.has_requested_repaint() || liquid_animating {
            if let Some(window) = &self.window {
                window.request_redraw();
            }
        }
    }
}

/* ---------- wgpu surface + egui renderer ---------- */

struct Gpu {
    _instance: wgpu::Instance,
    /// The window surface; `None` while the app is in the background on
    /// Android (the system takes the window away until it resumes).
    surface: Option<wgpu::Surface<'static>>,
    _adapter: wgpu::Adapter,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    renderer_content: egui_wgpu::Renderer,
    renderer_surface: egui_wgpu::Renderer,
    content: Offscreen,
}

impl Gpu {
    async fn new(window: Arc<Window>) -> Result<Self, Box<dyn std::error::Error>> {
        let instance = wgpu::Instance::default();
        let surface = instance.create_surface(window.clone())?;
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: Some(&surface),
                force_fallback_adapter: false,
                apply_limit_buckets: false,
            })
            .await?;
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("BR1 Player"),
                ..Default::default()
            })
            .await?;

        let capabilities = surface.get_capabilities(&adapter);
        let format = capabilities
            .formats
            .iter()
            .copied()
            .find(|format| {
                matches!(
                    format,
                    wgpu::TextureFormat::Rgba8UnormSrgb | wgpu::TextureFormat::Bgra8UnormSrgb
                )
            })
            .unwrap_or(capabilities.formats[0]);

        let size = window.inner_size();
        let width = size.width.max(1);
        let height = size.height.max(1);
        let mut config = surface
            .get_default_config(&adapter, width, height)
            .expect("the window surface is not supported by this adapter");
        config.format = format;
        config.usage = wgpu::TextureUsages::RENDER_ATTACHMENT;
        config.present_mode = wgpu::PresentMode::Fifo;
        surface.configure(&device, &config);

        let content = Offscreen::new(&device, width, height);
        let renderer_content = egui_wgpu::Renderer::new(
            &device,
            CONTENT_FORMAT,
            egui_wgpu::RendererOptions {
                msaa_samples: 1,
                depth_stencil_format: None,
                dithering: false,
                ..Default::default()
            },
        );
        let renderer_surface = egui_wgpu::Renderer::new(
            &device,
            format,
            egui_wgpu::RendererOptions {
                msaa_samples: 1,
                depth_stencil_format: None,
                dithering: false,
                ..Default::default()
            },
        );

        Ok(Self {
            _instance: instance,
            surface: Some(surface),
            _adapter: adapter,
            device,
            queue,
            config,
            renderer_content,
            renderer_surface,
            content,
        })
    }

    fn ensure_size(&mut self, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return;
        }
        if self.config.width == width
            && self.config.height == height
            && self.content.width == width
            && self.content.height == height
        {
            return;
        }
        self.config.width = width;
        self.config.height = height;
        if let Some(surface) = &self.surface {
            surface.configure(&self.device, &self.config);
        }
        self.content = Offscreen::new(&self.device, width, height);
    }

    fn configure(&mut self) {
        if let Some(surface) = &self.surface {
            surface.configure(&self.device, &self.config);
        }
    }

    /// Drops the window surface (the app went to the background).
    fn suspend(&mut self) {
        self.surface = None;
    }

    /// Makes a new surface for `window` after `suspend`, at its current size.
    fn resume(&mut self, window: Arc<Window>) -> Result<(), Box<dyn std::error::Error>> {
        if self.surface.is_some() {
            return Ok(());
        }
        let surface = self._instance.create_surface(window.clone())?;
        let size = window.inner_size();
        if size.width > 0 && size.height > 0 {
            self.config.width = size.width;
            self.config.height = size.height;
            self.content = Offscreen::new(&self.device, size.width, size.height);
        }
        surface.configure(&self.device, &self.config);
        self.surface = Some(surface);
        Ok(())
    }
}

struct Offscreen {
    _texture: wgpu::Texture,
    view: wgpu::TextureView,
    width: u32,
    height: u32,
}

impl Offscreen {
    fn new(device: &wgpu::Device, width: u32, height: u32) -> Self {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("egui content"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: CONTENT_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        Self {
            _texture: texture,
            view,
            width,
            height,
        }
    }
}

/* ---------- liquid-rust scene ---------- */

struct Liquid {
    renderer: liquid_rust::Renderer,
    scene: liquid_rust::Scene,
    ids: HashMap<GlassKey, liquid_rust::GlassId>,
    containers: HashMap<u64, liquid_rust::ContainerId>,
    pointer_down: bool,
    animating: bool,
}

/// Which glass a spec is, from one frame to the next: its kind, its
/// container and its place among the glass of that kind this frame. Not its
/// position: then glass that moves (a scrolled list, a resized window, a
/// dragged panel) would count as new every frame, fade out and materialize
/// again, which reads as the glass "refreshing" whenever anything moves.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct GlassKey {
    slot: u8,
    container: Option<u64>,
    ordinal: u32,
}

impl Liquid {
    fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        Self {
            renderer: liquid_rust::Renderer::new(device, format),
            scene: liquid_rust::Scene::new(),
            ids: HashMap::new(),
            containers: HashMap::new(),
            pointer_down: false,
            animating: false,
        }
    }

    fn sync(&mut self, specs: &[GlassSpec], ctx: &egui::Context, dt: f32) {
        if let Some(first) = specs.first() {
            let style = first.style;
            self.scene.appearance.dark = style.dark;
            self.scene.appearance.transparency = style.transparency;
            self.scene.appearance.reduce_transparency = style.reduce_transparency;
            self.scene.appearance.increase_contrast = style.increase_contrast;
            self.scene.appearance.reduce_motion = style.reduce_motion;
            self.scene.appearance.adapt_to_content = style.adapt_to_content;
            self.scene.physics = style.physics;
            self.scene.glass_on_glass = style.glass_on_glass;
            self.scene.set_light_angle(style.light_angle);
        }

        let mut seen = HashSet::with_capacity(specs.len());
        let mut ordinals: HashMap<(u8, Option<u64>), u32> = HashMap::new();
        for spec in specs {
            let ordinal = ordinals.entry((spec.slot as u8, spec.container)).or_insert(0);
            let key = GlassKey {
                slot: spec.slot as u8,
                container: spec.container,
                ordinal: *ordinal,
            };
            *ordinal += 1;
            seen.insert(key);
            let material = material_for(spec);
            let shape = shape_for(spec.shape);
            if let Some(id) = self.ids.get(&key).copied() {
                let frame = rect(spec);
                let moved = self.scene.glass(id).is_none_or(|glass| glass.frame != frame);
                if moved {
                    // Layout moves jump (scrolling, resizing, dragging):
                    // the glass goes with its content at once instead of
                    // springing after it, and takes the new look at once.
                    self.scene.place(id, frame);
                    self.scene.set_material(id, material);
                } else {
                    // In place: hover and press looks fade softly.
                    self.scene
                        .set_material_with(id, material, liquid_rust::Spring::new(0.3, 0.0));
                }
                self.scene.set_shape(id, shape);
            } else {
                let container = spec.container.map(|container| {
                    let scene = &mut self.scene;
                    let id = *self
                        .containers
                        .entry(container)
                        .or_insert_with(|| scene.add_container(spec.spacing, spec.z));
                    scene.set_container_spacing(id, spec.spacing);
                    id
                });
                let mut glass = liquid_rust::Glass::new(rect(spec))
                    .shape(shape)
                    .material(material)
                    .z(spec.z);
                if spec.interactive {
                    glass = glass.interactive();
                }
                if let Some(container) = container {
                    glass = glass.container(container);
                }
                let id = self.scene.add(glass);
                self.ids.insert(key, id);
            }
        }

        {
            let scene = &mut self.scene;
            self.ids.retain(|key, id| {
                if seen.contains(key) {
                    true
                } else {
                    scene.remove(*id);
                    false
                }
            });
        }

        let pointer = ctx.input(|input| input.pointer.hover_pos());
        let down = ctx.input(|input| input.pointer.primary_down());
        if let Some(position) = pointer {
            self.scene
                .pointer_move(liquid_rust::Vec2::new(position.x, position.y));
        }
        if down && !self.pointer_down {
            if let Some(position) = pointer {
                self.scene
                    .pointer_down(liquid_rust::Vec2::new(position.x, position.y));
            }
        } else if !down && self.pointer_down {
            self.scene.pointer_up();
        }
        self.pointer_down = down;
        self.animating = self.scene.update(dt);
    }
}

fn rect(spec: &GlassSpec) -> liquid_rust::Rect {
    let rect = spec.rect;
    liquid_rust::Rect::new(rect.left(), rect.top(), rect.width(), rect.height())
}

fn shape_for(shape: GlassShapeSpec) -> liquid_rust::Shape {
    match shape {
        GlassShapeSpec::Capsule => liquid_rust::Shape::Capsule,
        GlassShapeSpec::Rounded(radius) => liquid_rust::Shape::Rounded(radius),
        GlassShapeSpec::Circular(radius) => liquid_rust::Shape::Circular(radius),
        GlassShapeSpec::Smooth { radius, smoothing } => {
            liquid_rust::Shape::Smooth { radius, smoothing }
        }
    }
}

fn color(color: egui::Color32, alpha: f32) -> liquid_rust::Color {
    liquid_rust::Color {
        r: color.r() as f32 / 255.0,
        g: color.g() as f32 / 255.0,
        b: color.b() as f32 / 255.0,
        a: alpha,
    }
}

fn tone(tone: GlassTone) -> liquid_rust::Tone {
    liquid_rust::Tone {
        lift: tone.lift,
        luminance: tone.luminance,
        luminance_mix: tone.luminance_mix,
        lighten: tone.lighten,
        darken_to: tone.darken_to,
        darken: tone.darken,
    }
}

fn material_for(spec: &GlassSpec) -> liquid_rust::Material {
    let style = spec.style;
    let tint = if spec.primary {
        Some(color(spec.accent_a, 0.88))
    } else if style.tint_enabled {
        Some(liquid_rust::Color {
            r: style.tint_color[0] as f32 / 255.0,
            g: style.tint_color[1] as f32 / 255.0,
            b: style.tint_color[2] as f32 / 255.0,
            a: style.tint_strength,
        })
    } else if spec.active {
        Some(color(spec.accent_b, 0.45))
    } else if spec.hovered && spec.slot != GlassSlot::Panel {
        Some(color(spec.accent_a, 0.18))
    } else {
        None
    };

    let mut material = liquid_rust::Material {
        refraction: style.refraction,
        depth: style.depth,
        dispersion: style.dispersion,
        frost: style.frost,
        splay: style.splay,
        specular: style.specular,
        rim: style.rim,
        rim_shade: style.rim_shade,
        hairline: style.hairline,
        edge: style.edge,
        shadow: liquid_rust::Shadow {
            offset_y: style.shadow.offset_y,
            blur: style.shadow.blur,
            opacity: style.shadow.opacity,
        },
        light_tone: tone(style.light_tone),
        dark_tone: tone(style.dark_tone),
        adaptive: style.adaptive,
        tint,
        dim: style.dim,
    };

    if spec.slot == GlassSlot::Panel && spec.z >= 4 {
        material.dark_tone.darken = material.dark_tone.darken.max(0.45);
        material.light_tone.lighten = material.light_tone.lighten.max(0.55);
        material.rim = material.rim.max(0.30);
        material.edge = material.edge.max(0.40);
        material.shadow.opacity = material.shadow.opacity.max(0.18);
        if material.tint.is_none() {
            material.tint = Some(color(spec.accent_a, 0.20));
        }
    }

    material
}
/* ---------- rounded frameless window (Windows) ---------- */

/// Clips the frameless window to a rounded rectangle with a Win32 window
/// region, so the desktop shows through the corners. `radius` 0 (maximized)
/// removes the region.
#[cfg(windows)]
mod window_shape {
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use winit::window::Window;

    #[link(name = "gdi32")]
    extern "system" {
        fn CreateRoundRectRgn(x1: i32, y1: i32, x2: i32, y2: i32, w: i32, h: i32) -> isize;
    }
    #[link(name = "user32")]
    extern "system" {
        fn SetWindowRgn(hwnd: isize, region: isize, redraw: i32) -> i32;
    }

    pub fn set_rounded(window: &Window, width: u32, height: u32, radius: u32) {
        let Ok(handle) = window.window_handle() else {
            return;
        };
        let RawWindowHandle::Win32(win32) = handle.as_raw() else {
            return;
        };
        let hwnd = win32.hwnd.get();
        // SAFETY: plain Win32 calls on this process's own window handle.
        // After SetWindowRgn succeeds the system owns the region, so it is
        // not freed here.
        unsafe {
            if radius == 0 {
                SetWindowRgn(hwnd, 0, 1);
                return;
            }
            let diameter = (radius * 2) as i32;
            let region = CreateRoundRectRgn(
                0,
                0,
                width as i32 + 1,
                height as i32 + 1,
                diameter,
                diameter,
            );
            if region != 0 {
                SetWindowRgn(hwnd, region, 1);
            }
        }
    }

    #[link(name = "user32")]
    extern "system" {
        fn LoadImageW(instance: isize, name: *const u16, kind: u32, cx: i32, cy: i32, flags: u32) -> isize;
        fn GetSystemMetrics(index: i32) -> i32;
        fn SetClassLongPtrW(hwnd: isize, index: i32, value: isize) -> isize;
        fn SendMessageW(hwnd: isize, message: u32, wparam: usize, lparam: isize) -> isize;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetModuleHandleW(name: *const u16) -> isize;
    }

    #[link(name = "shell32")]
    extern "system" {
        fn SetCurrentProcessExplicitAppUserModelID(id: *const u16) -> i32;
    }

    /// Gives the process a fixed taskbar identity (AppUserModelID). Without
    /// one, Windows identifies the app by its exe path and shows the icon it
    /// cached for that path, which can be stale (the blank square) until
    /// Explorer restarts. With an explicit identity and no shortcut, the
    /// taskbar uses the window's own icon, which `set_app_icon` sets.
    pub fn set_app_id() {
        let id: Vec<u16> = "BR1gg.BR1Player".encode_utf16().chain(std::iter::once(0)).collect();
        // SAFETY: a null-terminated UTF-16 string that outlives the call.
        unsafe {
            SetCurrentProcessExplicitAppUserModelID(id.as_ptr());
        }
    }

    /// Puts the BR1 logo (resource 1, see build.rs) on the window everywhere
    /// Windows looks for it: the window's big and small icons and its window
    /// class icons. The taskbar, Alt-Tab and pinned buttons do not all read
    /// the same one, and winit only sets the window icons, so without the
    /// class icons the taskbar can still show the blank default.
    pub fn set_app_icon(window: &Window) {
        const IMAGE_ICON: u32 = 1;
        const LR_DEFAULTCOLOR: u32 = 0;
        const SM_CXICON: i32 = 11;
        const SM_CXSMICON: i32 = 49;
        const GCLP_HICON: i32 = -14;
        const GCLP_HICONSM: i32 = -34;
        const WM_SETICON: u32 = 0x0080;
        const ICON_SMALL: usize = 0;
        const ICON_BIG: usize = 1;

        let Ok(handle) = window.window_handle() else {
            return;
        };
        let RawWindowHandle::Win32(win32) = handle.as_raw() else {
            return;
        };
        let hwnd = win32.hwnd.get();
        // SAFETY: plain Win32 calls on this process's own window and its own
        // exe's resources. The icons are not shared handles; they live as
        // long as the window, which is the whole run of the app.
        unsafe {
            let module = GetModuleHandleW(std::ptr::null());
            // MAKEINTRESOURCE(1): the resource id travels in the pointer.
            let resource = 1usize as *const u16;
            let big_size = GetSystemMetrics(SM_CXICON).max(32);
            let small_size = GetSystemMetrics(SM_CXSMICON).max(16);
            let big = LoadImageW(module, resource, IMAGE_ICON, big_size, big_size, LR_DEFAULTCOLOR);
            let small = LoadImageW(module, resource, IMAGE_ICON, small_size, small_size, LR_DEFAULTCOLOR);
            if big != 0 {
                SetClassLongPtrW(hwnd, GCLP_HICON, big);
                SendMessageW(hwnd, WM_SETICON, ICON_BIG, big);
            }
            if small != 0 {
                SetClassLongPtrW(hwnd, GCLP_HICONSM, small);
                SendMessageW(hwnd, WM_SETICON, ICON_SMALL, small);
            }
        }
    }
}

#[cfg(not(windows))]
mod window_shape {
    pub fn set_rounded(_window: &winit::window::Window, _width: u32, _height: u32, _radius: u32) {}
    pub fn set_app_icon(_window: &winit::window::Window) {}
    pub fn set_app_id() {}
}

/* ---------- window + taskbar icon ---------- */

/// Gives the window the BR1 logo embedded in the exe (resource 1, see
/// build.rs): a small icon for the window and a large one for the taskbar.
/// Without these the taskbar shows the generic Windows icon even though the
/// exe file itself has the logo.
#[cfg(windows)]
fn with_app_icon(
    attributes: winit::window::WindowAttributes,
) -> winit::window::WindowAttributes {
    use winit::dpi::PhysicalSize;
    use winit::platform::windows::{IconExtWindows, WindowAttributesExtWindows};
    use winit::window::Icon;

    let small = Icon::from_resource(1, Some(PhysicalSize::new(32, 32))).ok();
    let large = Icon::from_resource(1, Some(PhysicalSize::new(256, 256))).ok();
    attributes.with_window_icon(small).with_taskbar_icon(large)
}

/// Linux has no exe resources: the logo is built in from `assets/icon.png`
/// and scaled down to a 256 px window icon (shown by the dock / taskbar and
/// the window switcher).
#[cfg(not(windows))]
fn with_app_icon(
    attributes: winit::window::WindowAttributes,
) -> winit::window::WindowAttributes {
    static ICON_PNG: &[u8] = include_bytes!("../assets/icon.png");
    let icon = image::load_from_memory(ICON_PNG).ok().and_then(|image| {
        let rgba = image
            .resize(256, 256, image::imageops::FilterType::Triangle)
            .to_rgba8();
        let (width, height) = rgba.dimensions();
        winit::window::Icon::from_rgba(rgba.into_raw(), width, height).ok()
    });
    attributes.with_window_icon(icon)
}
