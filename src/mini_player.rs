//! The tray mini player: a small rounded window that opens above the tray
//! icon on left click, with the current song, a seek bar, the transport
//! controls and the volume. It has its own egui context and wgpu surface on
//! the main window's device, and closes when it loses focus.

use std::sync::Arc;

use egui::{pos2, vec2, Align2, Color32, FontId, Rect, Stroke, TextureHandle, ViewportId};
use winit::dpi::{LogicalSize, PhysicalPosition};
use winit::event::WindowEvent;
use winit::event_loop::ActiveEventLoop;
use winit::window::{Window, WindowLevel};

use crate::app::{NowPlaying, PlayerApp, RemoteCommand, RepeatMode};
use crate::glass::GlassSlot;
use crate::theme::{self, Theme};
use crate::ui::{self, Glyph};

const RADIUS: f32 = 20.0;
const PAD: f32 = 16.0;
/// Quick menu geometry: rows, separators and the song header.
const MENU_RADIUS: f32 = 14.0;
const MENU_ROW: f32 = 36.0;
const MENU_SEPARATOR: f32 = 9.0;
const MENU_HEADER: f32 = 58.0;
const MENU_INSET: f32 = 6.0;

/// Which tray popup a window is: the left-click mini player or the
/// right-click quick menu.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PopupKind {
    Player,
    Menu,
}

impl PopupKind {
    /// Logical size of the popup window.
    fn size(self) -> (f64, f64) {
        match self {
            Self::Player => (360.0, 264.0),
            Self::Menu => (
                260.0,
                (MENU_INSET * 2.0 + MENU_HEADER + MENU_SEPARATOR * 3.0 + MENU_ROW * 7.0) as f64,
            ),
        }
    }

    fn radius(self) -> f32 {
        match self {
            Self::Player => RADIUS,
            Self::Menu => MENU_RADIUS,
        }
    }
}

/// What a popup asks of the app besides playback commands.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MiniAction {
    ShowMainWindow,
    Quit,
    /// The quick menu ran a command and closes, like any menu.
    Close,
}

pub struct MiniPlayer {
    pub kind: PopupKind,
    pub window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    renderer: egui_wgpu::Renderer,
    ctx: egui::Context,
    state: egui_winit::State,
    /// Cover texture of the song it belongs to.
    cover: Option<(Option<usize>, Option<TextureHandle>)>,
}

impl MiniPlayer {
    /// Opens the mini player above (or below, for a top taskbar) the tray
    /// icon at `anchor` = (x, y, width, height) in physical pixels.
    pub fn open(
        event_loop: &ActiveEventLoop,
        gpu: &crate::Gpu,
        anchor: (f64, f64, f64, f64),
        kind: PopupKind,
    ) -> Option<Self> {
        let (width, height) = kind.size();
        let attributes = Window::default_attributes()
            .with_title("BR1 Player")
            .with_decorations(false)
            .with_resizable(false)
            .with_visible(false)
            .with_inner_size(LogicalSize::new(width, height))
            .with_window_level(WindowLevel::AlwaysOnTop);
        #[cfg(windows)]
        let attributes = {
            use winit::platform::windows::WindowAttributesExtWindows;
            attributes.with_skip_taskbar(true)
        };
        let window = Arc::new(event_loop.create_window(attributes).ok()?);

        // Centre it over the icon, keep it on the icon's monitor, and leave
        // a small gap to the taskbar.
        let (ax, ay, aw, ah) = anchor;
        let size = window.outer_size();
        let (w, h) = (size.width as f64, size.height as f64);
        let gap = 12.0 * window.scale_factor();
        let mut x = ax + aw * 0.5 - w * 0.5;
        let mut y = ay - h - gap;
        let monitor = event_loop.available_monitors().find(|monitor| {
            let (p, s) = (monitor.position(), monitor.size());
            ax >= p.x as f64
                && ax < p.x as f64 + s.width as f64
                && ay >= p.y as f64
                && ay < p.y as f64 + s.height as f64
        });
        if let Some(monitor) = monitor.or_else(|| event_loop.primary_monitor()) {
            let (p, s) = (monitor.position(), monitor.size());
            let (left, top) = (p.x as f64, p.y as f64);
            let right = left + s.width as f64;
            x = x.clamp(left + gap, (right - w - gap).max(left + gap));
            if y < top + gap {
                // Taskbar at the top: open below the icon.
                y = ay + ah + gap;
            }
        }
        window.set_outer_position(PhysicalPosition::new(x.round() as i32, y.round() as i32));

        let surface = gpu._instance.create_surface(window.clone()).ok()?;
        let capabilities = surface.get_capabilities(&gpu._adapter);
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
            .or_else(|| capabilities.formats.first().copied())?;
        let inner = window.inner_size();
        let mut config =
            surface.get_default_config(&gpu._adapter, inner.width.max(1), inner.height.max(1))?;
        config.format = format;
        config.usage = wgpu::TextureUsages::RENDER_ATTACHMENT;
        config.present_mode = wgpu::PresentMode::Fifo;
        surface.configure(&gpu.device, &config);

        let renderer = egui_wgpu::Renderer::new(
            &gpu.device,
            format,
            egui_wgpu::RendererOptions {
                msaa_samples: 1,
                depth_stencil_format: None,
                dithering: false,
                ..Default::default()
            },
        );
        let ctx = egui::Context::default();
        ui::install_icon_fonts(&ctx);
        let state = egui_winit::State::new(
            ctx.clone(),
            ViewportId::ROOT,
            window.as_ref(),
            Some(window.scale_factor() as f32),
            None,
            Some(gpu.device.limits().max_texture_dimension_2d as usize),
        );

        let radius = (kind.radius() as f64 * window.scale_factor()).round() as u32;
        crate::window_shape::set_rounded(&window, inner.width, inner.height, radius);
        window.set_visible(true);
        window.focus_window();
        window.request_redraw();

        Some(Self {
            kind,
            window,
            surface,
            config,
            renderer,
            ctx,
            state,
            cover: None,
        })
    }

    /// Feeds a window event to egui; true when it wants a repaint.
    pub fn on_event(&mut self, event: &WindowEvent) -> bool {
        self.state.on_window_event(&self.window, event).repaint
    }

    /// Draws one frame and carries out the clicked playback commands.
    pub fn render(&mut self, gpu: &crate::Gpu, player: &mut PlayerApp) -> Option<MiniAction> {
        let size = self.window.inner_size();
        if size.width == 0 || size.height == 0 {
            return None;
        }
        if self.config.width != size.width || self.config.height != size.height {
            self.config.width = size.width;
            self.config.height = size.height;
            self.surface.configure(&gpu.device, &self.config);
        }

        let now = player.now_playing();
        let theme = player.theme();
        if self.cover.as_ref().map(|(index, _)| *index) != Some(now.index) {
            let texture = player.now_playing_cover().map(|cover| {
                let image = egui::ColorImage::from_rgba_unmultiplied(
                    [cover.width, cover.height],
                    &cover.rgba,
                );
                self.ctx
                    .load_texture("mini-cover", image, egui::TextureOptions::LINEAR)
            });
            self.cover = Some((now.index, texture));
        }
        let cover = self.cover.as_ref().and_then(|(_, texture)| texture.clone());

        let mut commands: Vec<RemoteCommand> = Vec::new();
        let mut action = None;
        let raw = self.state.take_egui_input(&self.window);
        let kind = self.kind;
        let output = self.ctx.run_ui(raw, |ui| {
            match kind {
                PopupKind::Player => draw(ui, &theme, &now, cover.as_ref(), &mut commands, &mut action),
                PopupKind::Menu => draw_menu(ui, &theme, &now, cover.as_ref(), &mut commands, &mut action),
            }
        });
        for command in commands {
            player.remote(command);
        }

        self.state
            .handle_platform_output(&self.window, output.platform_output);
        let primitives = self.ctx.tessellate(output.shapes, output.pixels_per_point);
        let screen = egui_wgpu::ScreenDescriptor {
            size_in_pixels: [size.width, size.height],
            pixels_per_point: output.pixels_per_point,
        };
        for (id, deltas) in &output.textures_delta.set {
            for image in deltas {
                self.renderer
                    .update_texture(&gpu.device, &gpu.queue, *id, image);
            }
        }

        let mut encoder = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("mini player encoder"),
            });
        let extra = self.renderer.update_buffers(
            &gpu.device,
            &gpu.queue,
            &mut encoder,
            &primitives,
            &screen,
        );
        if !extra.is_empty() {
            gpu.queue.submit(extra);
        }

        let frame = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(texture) => texture,
            wgpu::CurrentSurfaceTexture::Suboptimal(texture) => texture,
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                self.surface.configure(&gpu.device, &self.config);
                return action;
            }
            _ => return action,
        };
        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        {
            let base = card_base(&theme);
            let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("mini player pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: srgb_to_linear(base.r()),
                            g: srgb_to_linear(base.g()),
                            b: srgb_to_linear(base.b()),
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
            self.renderer
                .render(&mut pass.forget_lifetime(), &primitives, &screen);
        }
        gpu.queue.submit(std::iter::once(encoder.finish()));
        gpu.queue.present(frame);
        for id in &output.textures_delta.free {
            self.renderer.free_texture(id);
        }
        action
    }
}

fn srgb_to_linear(channel: u8) -> f64 {
    let c = channel as f64 / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// The card's solid base colour, like the settings card.
fn card_base(theme: &Theme) -> Color32 {
    theme::lerp_color(Color32::from_rgb(12, 11, 18), theme.accent_a, 0.07)
}

fn format_time(seconds: f32) -> String {
    let seconds = if seconds.is_finite() { seconds.max(0.0) as u32 } else { 0 };
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

fn draw(
    ui: &mut egui::Ui,
    theme: &Theme,
    now: &NowPlaying,
    cover: Option<&TextureHandle>,
    commands: &mut Vec<RemoteCommand>,
    action: &mut Option<MiniAction>,
) {
    let rect = ui.max_rect();
    let painter = ui.painter().clone();

    // Card: solid base, a soft accent wash and a hairline rim (the window
    // region rounds the corners).
    painter.rect_filled(rect, RADIUS, card_base(theme));
    theme::gradient_rect(
        &painter,
        rect.shrink(1.0),
        RADIUS - 1.0,
        theme::with_alpha(theme.accent_a, 40),
        Color32::TRANSPARENT,
        160.0,
    );
    painter.rect_stroke(
        rect,
        RADIUS,
        Stroke::new(1.0, Color32::from_white_alpha(30)),
        egui::StrokeKind::Inside,
    );

    let inner = rect.shrink(PAD);

    // Header: name and "open the full window".
    let header_y = inner.top() + 14.0;
    painter.text(
        pos2(inner.left(), header_y),
        Align2::LEFT_CENTER,
        "BR1 Player",
        FontId::proportional(13.0),
        theme.muted(),
    );
    let open = Rect::from_center_size(pos2(inner.right() - 14.0, header_y), vec2(30.0, 30.0));
    if ui::window_button(ui, open, "mini-open", Glyph::Maximize, false, theme)
        .on_hover_text("Open BR1 Player")
        .clicked()
    {
        *action = Some(MiniAction::ShowMainWindow);
    }

    // Song: cover and text.
    let cover_rect = Rect::from_min_size(pos2(inner.left(), header_y + 22.0), vec2(72.0, 72.0));
    ui::paint_cover(ui, cover_rect, cover, 12.0, theme);
    let text_left = cover_rect.right() + 14.0;
    let text_width = inner.right() - text_left;
    let lines = [
        (now.title.as_str(), 16.0, theme.text(), cover_rect.top() + 16.0),
        (now.artist.as_str(), 12.5, theme::with_alpha(theme.text(), 215), cover_rect.top() + 38.0),
        (now.album.as_str(), 11.0, theme.muted(), cover_rect.top() + 57.0),
    ];
    for (text, size, color, y) in lines {
        if text.is_empty() {
            continue;
        }
        let font = FontId::proportional(size);
        let fitted = ui::ellipsize(&painter, text, &font, color, text_width);
        painter.text(pos2(text_left, y), Align2::LEFT_CENTER, fitted, font, color);
    }

    // Seek bar with times.
    let seek_y = cover_rect.bottom() + 24.0;
    let time_font = FontId::proportional(10.5);
    painter.text(
        pos2(inner.left(), seek_y),
        Align2::LEFT_CENTER,
        format_time(now.position),
        time_font.clone(),
        theme.muted(),
    );
    painter.text(
        pos2(inner.right(), seek_y),
        Align2::RIGHT_CENTER,
        format_time(now.duration),
        time_font,
        theme.muted(),
    );
    let seek_rect = Rect::from_min_max(
        pos2(inner.left() + 40.0, seek_y - 9.0),
        pos2(inner.right() - 40.0, seek_y + 9.0),
    );
    let fraction = if now.duration > 0.0 {
        (now.position / now.duration).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let (_, seek) = ui::slider(ui, seek_rect, "mini-seek", fraction, now.duration > 0.0, theme);
    if let Some(value) = seek {
        commands.push(RemoteCommand::Seek(value));
    }

    // Transport: shuffle · prev · PLAY · next · repeat.
    let row_y = seek_y + 42.0;
    let cx = inner.center().x;
    let play = Rect::from_center_size(pos2(cx, row_y), vec2(50.0, 50.0));
    let play_glyph = if now.playing { Glyph::Pause } else { Glyph::Play };
    if ui::glyph_button_solid(ui, play, "mini-play", play_glyph, true, theme, GlassSlot::None).clicked() {
        commands.push(RemoteCommand::TogglePlay);
    }
    let prev = Rect::from_center_size(pos2(cx - 66.0, row_y), vec2(38.0, 38.0));
    if ui::glyph_button_solid(ui, prev, "mini-prev", Glyph::Prev, false, theme, GlassSlot::None).clicked() {
        commands.push(RemoteCommand::Previous);
    }
    let next = Rect::from_center_size(pos2(cx + 66.0, row_y), vec2(38.0, 38.0));
    if ui::glyph_button_solid(ui, next, "mini-next", Glyph::Next, false, theme, GlassSlot::None).clicked() {
        commands.push(RemoteCommand::Next);
    }
    let shuffle = Rect::from_center_size(pos2(inner.left() + 18.0, row_y), vec2(34.0, 34.0));
    if ui::toggle_icon_button(ui, shuffle, "mini-shuffle", Glyph::Shuffle, now.shuffle, theme)
        .on_hover_text(if now.shuffle { "Shuffle: on" } else { "Shuffle: off" })
        .clicked()
    {
        commands.push(RemoteCommand::ToggleShuffle);
    }
    let repeat = Rect::from_center_size(pos2(inner.right() - 18.0, row_y), vec2(34.0, 34.0));
    let repeat_glyph = if now.repeat == RepeatMode::One { Glyph::RepeatOne } else { Glyph::Repeat };
    if ui::toggle_icon_button(ui, repeat, "mini-repeat", repeat_glyph, now.repeat != RepeatMode::Off, theme)
        .on_hover_text(format!("Repeat: {}", now.repeat.label()))
        .clicked()
    {
        commands.push(RemoteCommand::CycleRepeat);
    }

    // Volume.
    let volume_y = row_y + 46.0;
    ui::paint_glyph(
        &painter,
        pos2(inner.left() + 10.0, volume_y),
        26.0,
        if now.volume <= 0.001 { Glyph::Mute } else { Glyph::Volume },
        theme.muted(),
    );
    let volume_rect = Rect::from_min_max(
        pos2(inner.left() + 30.0, volume_y - 9.0),
        pos2(inner.right() - 44.0, volume_y + 9.0),
    );
    let (_, volume) = ui::slider(ui, volume_rect, "mini-volume", now.volume, true, theme);
    if let Some(value) = volume {
        commands.push(RemoteCommand::SetVolume(value));
    }
    painter.text(
        pos2(inner.right(), volume_y),
        Align2::RIGHT_CENTER,
        format!("{:.0}%", now.volume * 100.0),
        FontId::proportional(11.0),
        theme.muted(),
    );
}

/// What sits at the right end of a quick-menu row.
enum Trailing<'a> {
    None,
    Check(bool),
    Text(&'a str),
}

/// The right-click quick menu, like the mockup: the current song on top,
/// then the playback commands, shuffle and repeat, and the window commands.
/// Every click runs its command and closes the menu.
fn draw_menu(
    ui: &mut egui::Ui,
    theme: &Theme,
    now: &NowPlaying,
    cover: Option<&TextureHandle>,
    commands: &mut Vec<RemoteCommand>,
    action: &mut Option<MiniAction>,
) {
    let rect = ui.max_rect();
    let painter = ui.painter().clone();
    painter.rect_filled(rect, MENU_RADIUS, card_base(theme));
    painter.rect_stroke(
        rect,
        MENU_RADIUS,
        Stroke::new(1.0, Color32::from_white_alpha(30)),
        egui::StrokeKind::Inside,
    );

    // Song header.
    let mut y = rect.top() + MENU_INSET;
    let cover_rect = Rect::from_min_size(pos2(rect.left() + 18.0, y + 11.0), vec2(36.0, 36.0));
    ui::paint_cover(ui, cover_rect, cover, 8.0, theme);
    let text_left = cover_rect.right() + 10.0;
    let text_width = rect.right() - 14.0 - text_left;
    for (text, size, color, dy) in [
        (now.title.as_str(), 13.0, theme.text(), -8.0),
        (now.artist.as_str(), 11.0, theme.muted(), 9.0),
    ] {
        let font = FontId::proportional(size);
        let fitted = ui::ellipsize(&painter, text, &font, color, text_width);
        painter.text(
            pos2(text_left, cover_rect.center().y + dy),
            Align2::LEFT_CENTER,
            fitted,
            font,
            color,
        );
    }
    y += MENU_HEADER;

    let separator = |y: &mut f32| {
        let line_y = *y + MENU_SEPARATOR * 0.5;
        painter.line_segment(
            [pos2(rect.left() + 12.0, line_y), pos2(rect.right() - 12.0, line_y)],
            Stroke::new(1.0, Color32::from_white_alpha(20)),
        );
        *y += MENU_SEPARATOR;
    };

    let row = |ui: &mut egui::Ui,
                   y: &mut f32,
                   id: &str,
                   glyph: Glyph,
                   label: &str,
                   trailing: Trailing,
                   danger: bool|
     -> bool {
        let row = Rect::from_min_size(
            pos2(rect.left() + MENU_INSET, *y),
            vec2(rect.width() - MENU_INSET * 2.0, MENU_ROW),
        );
        *y += MENU_ROW;
        let response = ui
            .interact(row, ui.scope_id().with(id), egui::Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let painter = ui.painter();
        if response.hovered() {
            painter.rect_filled(row, 8.0, Color32::from_white_alpha(18));
        }
        let color = if danger {
            Color32::from_rgb(255, 154, 162)
        } else {
            theme.text()
        };
        ui::paint_glyph(painter, pos2(row.left() + 18.0, row.center().y), 26.0, glyph, color);
        painter.text(
            pos2(row.left() + 40.0, row.center().y),
            Align2::LEFT_CENTER,
            label,
            FontId::proportional(13.0),
            color,
        );
        match trailing {
            Trailing::None => {}
            Trailing::Check(on) => {
                if on {
                    ui::paint_glyph(
                        painter,
                        pos2(row.right() - 16.0, row.center().y),
                        26.0,
                        Glyph::Check,
                        theme.accent_b,
                    );
                }
            }
            Trailing::Text(text) => {
                painter.text(
                    pos2(row.right() - 12.0, row.center().y),
                    Align2::RIGHT_CENTER,
                    text,
                    FontId::proportional(11.0),
                    theme.muted(),
                );
            }
        }
        response.clicked()
    };

    let (play_glyph, play_label) = if now.playing {
        (Glyph::Pause, "Pause")
    } else {
        (Glyph::Play, "Play")
    };
    separator(&mut y);
    if row(ui, &mut y, "menu-play", play_glyph, play_label, Trailing::None, false) {
        commands.push(RemoteCommand::TogglePlay);
    }
    if row(ui, &mut y, "menu-next", Glyph::Next, "Next track", Trailing::None, false) {
        commands.push(RemoteCommand::Next);
    }
    if row(ui, &mut y, "menu-prev", Glyph::Prev, "Previous track", Trailing::None, false) {
        commands.push(RemoteCommand::Previous);
    }
    separator(&mut y);
    if row(ui, &mut y, "menu-shuffle", Glyph::Shuffle, "Shuffle", Trailing::Check(now.shuffle), false) {
        commands.push(RemoteCommand::ToggleShuffle);
    }
    let repeat_glyph = if now.repeat == RepeatMode::One { Glyph::RepeatOne } else { Glyph::Repeat };
    if row(ui, &mut y, "menu-repeat", repeat_glyph, "Repeat", Trailing::Text(now.repeat.label()), false) {
        commands.push(RemoteCommand::CycleRepeat);
    }
    separator(&mut y);
    if row(ui, &mut y, "menu-show", Glyph::AppWindow, "Show BR1 Player", Trailing::None, false) {
        *action = Some(MiniAction::ShowMainWindow);
    }
    if row(ui, &mut y, "menu-quit", Glyph::Power, "Quit", Trailing::None, true) {
        *action = Some(MiniAction::Quit);
    }
    if !commands.is_empty() && action.is_none() {
        *action = Some(MiniAction::Close);
    }
}
