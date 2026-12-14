use egui::{
    self, pos2, vec2, Align2, Color32, CornerRadius, CursorIcon, FontId, Painter, Rect, Response,
    Sense, Stroke, TextureHandle, Ui,
};

use crate::glass::GlassSlot;
use crate::theme::{self, with_alpha, Theme};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Glyph {
    Prev,
    Play,
    Pause,
    Next,
    Search,
    Plus,
    Close,
    Sliders,
    Gear,
    Volume,
    Mute,
    Note,
    Shuffle,
    Repeat,
    RepeatOne,
    Minimize,
    Maximize,
    Restore,
    Power,
    Check,
    AppWindow,
    Folder,
    Image,
    Video,
    Back,
}

/* ---------- covers ---------- */

pub fn paint_cover(
    ui: &Ui,
    rect: Rect,
    texture: Option<&TextureHandle>,
    radius: f32,
    theme: &Theme,
) {
    match texture {
        Some(texture) => {
            egui::Image::new(egui::load::SizedTexture::from_handle(texture))
                .corner_radius(radius)
                .uv(theme::texture_uv(texture.size_vec2(), rect.size()))
                .paint_at(ui, rect);
        }
        None => placeholder_cover(ui.painter(), rect, radius, theme),
    }
}

pub fn placeholder_cover(painter: &Painter, rect: Rect, radius: f32, theme: &Theme) {
    theme::gradient_rect(
        painter,
        rect,
        radius,
        theme::lerp_color(Color32::from_rgb(26, 24, 38), theme.accent_a, 0.22),
        theme::lerp_color(Color32::from_rgb(13, 13, 19), theme.accent_b, 0.12),
        theme.angle,
    );
    let size = rect.width().min(rect.height());
    painter.circle_filled(
        rect.center() - vec2(0.0, size * 0.05),
        size * 0.28,
        with_alpha(theme.accent_a, 34),
    );
    paint_glyph(
        painter,
        rect.center(),
        size * 0.46,
        Glyph::Note,
        with_alpha(theme.accent_b, 210),
    );
}

/* ---------- glyphs ---------- */

/// Font family names for the two Phosphor weights the app uses.
const ICONS_REGULAR: &str = "phosphor";
const ICONS_FILL: &str = "phosphor-fill";

/// Registers the Phosphor icon fonts (regular and fill) with egui. Called
/// once when the app starts.
pub fn install_icon_fonts(ctx: &egui::Context) {
    use egui_phosphor as phosphor;
    let mut fonts = egui::FontDefinitions::default();
    phosphor::add_font_bytes_as_family(
        &mut fonts,
        ICONS_REGULAR,
        phosphor::Variant::Regular.font_bytes(),
    );
    phosphor::add_font_bytes_as_family(
        &mut fonts,
        ICONS_FILL,
        phosphor::Variant::Fill.font_bytes(),
    );
    ctx.set_fonts(fonts);
}

/// The Phosphor codepoint for a glyph, and whether it uses the filled weight
/// (transport controls are solid, everything else is a line icon).
fn glyph_icon(glyph: Glyph) -> (&'static str, bool) {
    use egui_phosphor::regular as icon;
    match glyph {
        Glyph::Prev => (icon::SKIP_BACK, true),
        Glyph::Play => (icon::PLAY, true),
        Glyph::Pause => (icon::PAUSE, true),
        Glyph::Next => (icon::SKIP_FORWARD, true),
        Glyph::Search => (icon::MAGNIFYING_GLASS, false),
        Glyph::Plus => (icon::PLUS, false),
        Glyph::Close => (icon::X, false),
        Glyph::Sliders => (icon::SLIDERS_HORIZONTAL, false),
        Glyph::Gear => (icon::GEAR_SIX, false),
        Glyph::Volume => (icon::SPEAKER_HIGH, false),
        Glyph::Mute => (icon::SPEAKER_X, false),
        Glyph::Note => (icon::MUSIC_NOTES, false),
        Glyph::Shuffle => (icon::SHUFFLE, false),
        Glyph::Repeat => (icon::REPEAT, false),
        Glyph::RepeatOne => (icon::REPEAT_ONCE, false),
        Glyph::Minimize => (icon::MINUS, false),
        Glyph::Maximize => (icon::SQUARE, false),
        Glyph::Restore => (icon::COPY, false),
        Glyph::Power => (icon::POWER, false),
        Glyph::Check => (icon::CHECK, false),
        Glyph::AppWindow => (icon::APP_WINDOW, false),
        Glyph::Folder => (icon::FOLDER_SIMPLE, true),
        Glyph::Image => (icon::IMAGE, false),
        Glyph::Video => (icon::FILM_STRIP, false),
        Glyph::Back => (icon::CARET_LEFT, false),
    }
}

/// A bare icon that toggles a mode (shuffle, repeat): accent-coloured with a
/// small dot underneath while on, a quiet disc under the pointer.
pub fn toggle_icon_button(
    ui: &Ui,
    rect: Rect,
    id: &str,
    glyph: Glyph,
    active: bool,
    theme: &Theme,
) -> Response {
    let response = ui
        .interact(rect, ui.scope_id().with(id), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let painter = ui.painter();
    if response.hovered() || response.is_pointer_button_down_on() {
        painter.circle_filled(
            rect.center(),
            rect.width() * 0.5,
            Color32::from_white_alpha(if response.is_pointer_button_down_on() { 30 } else { 16 }),
        );
    }
    let color = if active {
        theme::lerp_color(theme.accent_b, Color32::WHITE, 0.2)
    } else if response.hovered() {
        Color32::WHITE
    } else {
        theme.muted()
    };
    paint_glyph(painter, rect.center(), rect.width() * 0.95, glyph, color);
    if active {
        painter.circle_filled(
            pos2(rect.center().x, rect.bottom() - 2.0),
            2.0,
            theme.accent_b,
        );
    }
    response
}

/// Paints a Phosphor icon centred on `center`. `scale` is the size of the
/// control the icon sits in; the icon takes about 60% of it.
pub fn paint_glyph(
    painter: &Painter,
    center: egui::Pos2,
    scale: f32,
    glyph: Glyph,
    color: Color32,
) {
    let (codepoint, filled) = glyph_icon(glyph);
    let family = egui::FontFamily::Name(if filled { ICONS_FILL } else { ICONS_REGULAR }.into());
    let size = (scale * 0.6).max(6.0);
    let galley = painter.layout_no_wrap(codepoint.to_string(), FontId::new(size, family), color);
    // Centre the glyph's own box (not the line box) on the point.
    let offset = galley.rect.center() - egui::Pos2::ZERO;
    painter.galley(center - offset, galley, color);
}

pub fn glyph_button(
    ui: &Ui,
    rect: Rect,
    id: &str,
    glyph: Glyph,
    filled: bool,
    theme: &Theme,
    slot: GlassSlot,
) -> Response {
    glyph_button_inner(ui, rect, id, glyph, filled, theme, slot, false)
}

/// A glyph button that always paints its button face in egui. The player uses
/// this because its artwork is drawn above the real glass pass, which would
/// otherwise leave prev/play/next looking like floating icons.
pub fn glyph_button_solid(
    ui: &Ui,
    rect: Rect,
    id: &str,
    glyph: Glyph,
    filled: bool,
    theme: &Theme,
    slot: GlassSlot,
) -> Response {
    glyph_button_inner(ui, rect, id, glyph, filled, theme, slot, true)
}

#[allow(clippy::too_many_arguments)]
fn glyph_button_inner(
    ui: &Ui,
    rect: Rect,
    id: &str,
    glyph: Glyph,
    filled: bool,
    theme: &Theme,
    slot: GlassSlot,
    solid: bool,
) -> Response {
    let response = ui
        .interact(rect, ui.scope_id().with(id), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let painter = ui.painter();

    let glass = !solid
        && crate::glass::paint_button(
            painter,
            rect,
            theme,
            response.hovered(),
            response.is_pointer_button_down_on(),
            false,
            filled,
            slot,
        );

    let pressed = response.is_pointer_button_down_on();
    if !glass {
        let radius = rect.width() * 0.5;
        if filled {
            // The main action: an accent gradient disc with a soft glow
            // around it; it brightens on hover and sinks a little on press.
            // Two stacked soft halos so the glow fades without a visible ring.
            let glow = if response.hovered() { 30 } else { 20 };
            theme::radial_glow(painter, rect.center(), radius * 2.0, theme.accent_a, glow);
            theme::radial_glow(painter, rect.center(), radius * 1.45, theme.accent_a, glow);
            let disc_radius = if pressed { radius * 0.94 } else { radius };
            let lift = if response.hovered() { 0.14 } else { 0.0 };
            theme::gradient_circle(
                painter,
                rect.center(),
                disc_radius,
                theme::lerp_color(theme.accent_a, Color32::WHITE, lift),
                theme::lerp_color(theme.accent_b, Color32::WHITE, lift),
                135.0,
            );
        } else if pressed || response.hovered() {
            // Secondary controls are bare icons; a quiet disc appears only
            // under the pointer.
            painter.circle_filled(
                rect.center(),
                radius,
                Color32::from_white_alpha(if pressed { 34 } else { 18 }),
            );
        }
    }
    paint_glyph(
        painter,
        rect.center(),
        if filled { rect.width() * 0.8 } else { rect.width() * 1.05 },
        glyph,
        if filled {
            theme.on_accent()
        } else if response.hovered() {
            Color32::WHITE
        } else {
            theme.text()
        },
    );

    response
}

pub fn circle_button(
    ui: &Ui,
    rect: Rect,
    id: &str,
    glyph: Glyph,
    theme: &Theme,
    slot: GlassSlot,
) -> Response {
    let response = ui
        .interact(rect, ui.scope_id().with(id), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    theme::paint_icon_button(
        ui.painter(),
        rect,
        theme,
        response.hovered(),
        false,
        slot,
    );
    paint_glyph(
        ui.painter(),
        rect.center(),
        rect.width() * 0.78,
        glyph,
        Color32::WHITE,
    );
    response
}

pub fn pill_button_sized(
    ui: &mut Ui,
    width: f32,
    label: &str,
    primary: bool,
    theme: &Theme,
    slot: GlassSlot,
) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(width, 32.0), Sense::click());
    let painter = ui.painter();
    theme::paint_pill(
        painter,
        rect,
        theme,
        response.hovered(),
        response.is_pointer_button_down_on(),
        false,
        primary,
        slot,
    );
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(12.5),
        if primary {
            theme.on_accent()
        } else {
            theme.text()
        },
    );
    response.on_hover_cursor(CursorIcon::PointingHand)
}

pub fn chip_button(
    ui: &mut Ui,
    label: &str,
    active: bool,
    width: f32,
    theme: &Theme,
    slot: GlassSlot,
) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(width, 26.0), Sense::click());
    let painter = ui.painter();
    theme::paint_pill(
        painter,
        rect,
        theme,
        response.hovered(),
        response.is_pointer_button_down_on(),
        active,
        false,
        slot,
    );
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(11.0),
        chip_text_color(theme, active),
    );
    response.on_hover_cursor(CursorIcon::PointingHand)
}

pub fn chip(
    ui: &Ui,
    rect: Rect,
    id: &str,
    label: &str,
    active: bool,
    theme: &Theme,
    slot: GlassSlot,
) -> Response {
    chip_inner(ui, rect, id, label, active, theme, slot, false)
}

/// A chip that always paints its pill face in egui, for use over artwork where
/// the real glass pass is hidden.
#[allow(dead_code)]
pub fn chip_solid(
    ui: &Ui,
    rect: Rect,
    id: &str,
    label: &str,
    active: bool,
    theme: &Theme,
    slot: GlassSlot,
) -> Response {
    chip_inner(ui, rect, id, label, active, theme, slot, true)
}

#[allow(clippy::too_many_arguments)]
fn chip_inner(
    ui: &Ui,
    rect: Rect,
    id: &str,
    label: &str,
    active: bool,
    theme: &Theme,
    slot: GlassSlot,
    solid: bool,
) -> Response {
    let response = ui
        .interact(rect, ui.scope_id().with(id), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let painter = ui.painter();
    if solid {
        theme::paint_pill_solid(
            painter,
            rect,
            theme,
            response.hovered(),
            response.is_pointer_button_down_on(),
            active,
            false,
            slot,
        );
    } else {
        theme::paint_pill(
            painter,
            rect,
            theme,
            response.hovered(),
            response.is_pointer_button_down_on(),
            active,
            false,
            slot,
        );
    }
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(11.0),
        chip_text_color(theme, active),
    );
    response
}

/// Flat progress/volume slider. Returns the requested fraction when the user clicks or drags.
pub fn slider(
    ui: &Ui,
    rect: Rect,
    id: &str,
    fraction: f32,
    enabled: bool,
    theme: &Theme,
) -> (Response, Option<f32>) {
    let response = if enabled {
        ui.interact(rect, ui.scope_id().with(id), Sense::click_and_drag())
    } else {
        ui.interact(rect, ui.scope_id().with(id), Sense::hover())
    };

    let painter = ui.painter();
    let track = Rect::from_center_size(rect.center(), vec2(rect.width(), 4.0));
    let fraction = fraction.clamp(0.0, 1.0);

    painter.rect_filled(
        track,
        2.0,
        Color32::from_rgba_unmultiplied(255, 255, 255, 26),
    );

    let filled = Rect::from_min_max(
        track.min,
        pos2(track.left() + track.width() * fraction, track.max.y),
    );
    theme::gradient_rect(
        painter,
        filled,
        2.0,
        theme.accent_a,
        theme.accent_b,
        theme.angle,
    );

    if enabled && (response.hovered() || response.dragged()) {
        let knob = pos2(filled.right(), track.center().y);
        if !crate::glass::paint_orb(
            painter,
            knob,
            5.5,
            theme,
            response.hovered(),
            response.dragged(),
        ) {
            painter.circle_filled(knob, 5.5, Color32::WHITE);
        }
    }

    let mut requested = None;
    if enabled && (response.dragged() || response.clicked()) {
        if let Some(pointer) = response.interact_pointer_pos() {
            let value = ((pointer.x - track.left()) / track.width()).clamp(0.0, 1.0);
            requested = Some(value);
        }
    }

    (response, requested)
}

/* ---------- text/feedback ---------- */

/// Shortens `text` with an ellipsis so it fits `max_width` points.
pub fn ellipsize(
    painter: &Painter,
    text: &str,
    font: &FontId,
    color: Color32,
    max_width: f32,
) -> String {
    if max_width <= 0.0 {
        return String::new();
    }
    if painter
        .layout_no_wrap(text.to_string(), font.clone(), color)
        .size()
        .x
        <= max_width
    {
        return text.to_string();
    }

    let chars: Vec<char> = text.chars().collect();
    let mut low = 0usize;
    let mut high = chars.len();

    while low < high {
        let mid = (low + high).div_ceil(2);
        let mut candidate: String = chars[..mid].iter().collect();
        candidate.push('…');

        if painter
            .layout_no_wrap(candidate, font.clone(), color)
            .size()
            .x
            <= max_width
        {
            low = mid;
        } else {
            high = mid - 1;
        }
    }

    let mut output: String = chars[..low].iter().collect();
    output.push('…');
    output
}

/// Thin progress bar. `None` fraction draws a moving segment (unknown size).
pub fn progress_bar(
    painter: &Painter,
    rect: Rect,
    fraction: Option<f32>,
    color: Color32,
    time: f64,
    theme: &Theme,
) {
    let radius = CornerRadius::from(rect.height() * 0.5);
    painter.rect_filled(
        rect,
        radius,
        Color32::from_rgba_unmultiplied(255, 255, 255, 24),
    );

    match fraction {
        Some(value) => {
            let width = rect.width() * value.clamp(0.0, 1.0);
            if width > 0.5 {
                theme::gradient_rect(
                    painter,
                    Rect::from_min_size(rect.min, vec2(width, rect.height())),
                    rect.height() * 0.5,
                    color,
                    theme.accent_b,
                    theme.angle,
                );
            }
        }
        None => {
            let segment = rect.width() * 0.3;
            let progress = ((time * 0.55) % 1.0) as f32;
            let start = rect.left() - segment + (rect.width() + segment) * progress;
            let from = start.max(rect.left());
            let to = (start + segment).min(rect.right());
            if to > from {
                painter.rect_filled(
                    Rect::from_min_max(pos2(from, rect.top()), pos2(to, rect.bottom())),
                    radius,
                    color,
                );
            }
        }
    }
}

/// Menu row with a tick indicator, used by the component menu.
pub fn menu_toggle_item(ui: &mut Ui, label: &str, enabled: bool, theme: &Theme) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::click());
    let painter = ui.painter();

    if response.hovered() {
        painter.rect_filled(
            rect,
            CornerRadius::from(9.0),
            Color32::from_rgba_unmultiplied(255, 255, 255, 18),
        );
    }

    let box_rect = Rect::from_center_size(
        pos2(rect.left() + 20.0, rect.center().y),
        vec2(15.0, 15.0),
    );
    if enabled {
        painter.rect_filled(box_rect, 4.0, theme.accent_b);
        let center = box_rect.center();
        let ink = Color32::from_rgb(12, 12, 18);
        painter.line_segment(
            [pos2(center.x - 3.6, center.y + 0.2), pos2(center.x - 0.9, center.y + 2.9)],
            Stroke::new(1.7_f32, ink),
        );
        painter.line_segment(
            [pos2(center.x - 0.9, center.y + 2.9), pos2(center.x + 3.8, center.y - 2.8)],
            Stroke::new(1.7_f32, ink),
        );
    } else {
        painter.rect_stroke(
            box_rect,
            4.0,
            Stroke::new(1.4_f32, theme.muted()),
            egui::StrokeKind::Inside,
        );
    }

    painter.text(
        pos2(rect.left() + 40.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(12.0),
        if enabled { theme.text() } else { theme.muted() },
    );

    response
}

pub fn menu_item(ui: &mut Ui, label: &str, glyph: Glyph, theme: &Theme) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::click());
    let painter = ui.painter();
    if response.hovered() {
        if theme.real_glass {
            painter.rect_filled(
                rect,
                CornerRadius::from(9.0),
                Color32::from_rgba_unmultiplied(255, 255, 255, 18),
            );
        } else {
            let glass = crate::glass::paint_button(
                painter,
                rect.shrink2(vec2(2.0, 1.0)),
                theme,
                true,
                false,
                false,
                false,
                GlassSlot::Menu,
            );
            if !glass {
                painter.rect_filled(
                    rect,
                    CornerRadius::from(9.0),
                    Color32::from_rgba_unmultiplied(255, 255, 255, 18),
                );
            }
        }
    }
    paint_glyph(
        painter,
        pos2(rect.left() + 20.0, rect.center().y),
        24.0,
        glyph,
        theme.accent_b,
    );
    painter.text(
        pos2(rect.left() + 40.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(13.0),
        theme.text(),
    );
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// Small text with an accent dot, used for "live" and scanning states.
pub fn status_dot(ui: &Ui, pos: egui::Pos2, label: &str, active: bool, theme: &Theme) {
    let painter = ui.painter();
    let color = if active {
        theme.accent_b
    } else {
        theme.muted()
    };
    painter.circle_filled(pos, 3.5, color);
    painter.text(
        pos + vec2(10.0, 0.0),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(11.0),
        color,
    );
}

/// Chip label colour: the accent, lifted toward white, when the chip is on.
fn chip_text_color(theme: &Theme, active: bool) -> Color32 {
    if active {
        theme::lerp_color(theme.accent_b, Color32::WHITE, 0.35)
    } else {
        theme.muted()
    }
}

/// Settings slider in the design's style: a thin rail that fills with the
/// accent, a solid white knob with a soft shadow (ringed in the accent under
/// the pointer), then an editable number box and the label. Drop-in for
/// `egui::Slider::new(value, range).text(label)` on `f32` values.
pub struct ValueSlider<'a> {
    value: &'a mut f32,
    range: std::ops::RangeInclusive<f32>,
    text: String,
}

impl<'a> ValueSlider<'a> {
    pub fn new(value: &'a mut f32, range: std::ops::RangeInclusive<f32>) -> Self {
        Self {
            value,
            range,
            text: String::new(),
        }
    }

    pub fn text(mut self, text: impl Into<String>) -> Self {
        self.text = text.into();
        self
    }
}

impl egui::Widget for ValueSlider<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let Self { value, range, text } = self;
        let (min, max) = (*range.start(), *range.end());
        let span = (max - min).max(f32::EPSILON);
        let accent = ui.visuals().selection.bg_fill;
        let ring = ui.visuals().widgets.hovered.bg_stroke.color;

        ui.horizontal(|ui| {
            let size = vec2(ui.spacing().slider_width, ui.spacing().interact_size.y);
            let (rect, mut response) = ui.allocate_exact_size(size, Sense::click_and_drag());
            let knob = 8.0;
            let rail = Rect::from_min_max(
                pos2(rect.left() + knob, rect.center().y - 2.0),
                pos2(rect.right() - knob, rect.center().y + 2.0),
            );
            if response.dragged() || response.clicked() {
                if let Some(pointer) = response.interact_pointer_pos() {
                    let t = ((pointer.x - rail.left()) / rail.width().max(1.0)).clamp(0.0, 1.0);
                    let next = min + t * span;
                    if (next - *value).abs() > f32::EPSILON {
                        *value = next;
                        response.mark_changed();
                    }
                }
            }

            let t = ((*value - min) / span).clamp(0.0, 1.0);
            let x = rail.left() + rail.width() * t;
            let center = pos2(x, rail.center().y);
            let painter = ui.painter();
            painter.rect_filled(rail, 2.0, Color32::from_white_alpha(26));
            painter.rect_filled(
                Rect::from_min_max(rail.min, pos2(x, rail.max.y)),
                2.0,
                accent,
            );
            painter.circle_filled(center + vec2(0.0, 1.0), knob + 1.0, Color32::from_black_alpha(80));
            painter.circle_filled(center, knob, Color32::WHITE);
            if response.hovered() || response.dragged() {
                painter.circle_stroke(center, knob + 3.0, Stroke::new(1.5, ring));
            }
            if response.hovered() || response.dragged() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }

            let number = ui.add(
                egui::DragValue::new(value)
                    .range(range.clone())
                    .speed(span / 300.0)
                    .max_decimals(3),
            );
            if number.changed() {
                response.mark_changed();
            }
            if !text.is_empty() {
                ui.label(text);
            }
            response
        })
        .inner
    }
}

/// On/off switch with its label, used for every yes/no option in Settings:
/// an accent-filled track with a white knob that slides across. Drop-in for
/// `ui.checkbox(value, label)`.
pub struct Toggle<'a> {
    value: &'a mut bool,
    label: String,
}

impl<'a> Toggle<'a> {
    pub fn new(value: &'a mut bool, label: impl Into<String>) -> Self {
        Self {
            value,
            label: label.into(),
        }
    }
}

impl egui::Widget for Toggle<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let Self { value, label } = self;
        let accent = ui.visuals().selection.bg_fill;
        let text_color = ui.visuals().widgets.inactive.fg_stroke.color;
        let font = FontId::proportional(13.0);
        let galley = ui
            .painter()
            .layout_no_wrap(label, font, text_color);
        let track = vec2(36.0, 20.0);
        let gap = if galley.size().x > 0.0 { 10.0 } else { 0.0 };
        let size = vec2(track.x + gap + galley.size().x, track.y.max(galley.size().y) + 4.0);
        let (rect, mut response) = ui.allocate_exact_size(size, Sense::click());
        if response.clicked() {
            *value = !*value;
            response.mark_changed();
        }
        let response = response.on_hover_cursor(CursorIcon::PointingHand);

        let t = ui.ctx().animate_bool(response.id, *value);
        let track_rect = Rect::from_min_size(pos2(rect.left(), rect.center().y - track.y * 0.5), track);
        let painter = ui.painter();
        paint_switch(painter, track_rect, t, response.hovered(), accent);
        painter.galley(
            pos2(track_rect.right() + gap, rect.center().y - galley.size().y * 0.5),
            galley,
            text_color,
        );
        response
    }
}

/// The on/off switch face: an opaque grey track that fills with `accent` as
/// `t` goes from 0 (off) to 1 (on), and a white knob that slides across.
pub fn paint_switch(painter: &Painter, track: Rect, t: f32, hovered: bool, accent: Color32) {
    let off = Color32::from_gray(if hovered { 70 } else { 56 });
    let radius = track.height() * 0.5;
    painter.rect_filled(track, radius, theme::lerp_color(off, accent, t.clamp(0.0, 1.0)));
    if hovered {
        painter.rect_stroke(
            track,
            radius,
            Stroke::new(1.0, Color32::from_white_alpha(60)),
            egui::StrokeKind::Inside,
        );
    }
    let knob_r = radius - 3.0;
    let knob_x = egui::lerp(
        (track.left() + 3.0 + knob_r)..=(track.right() - 3.0 - knob_r),
        t.clamp(0.0, 1.0),
    );
    let knob = pos2(knob_x, track.center().y);
    painter.circle_filled(knob + vec2(0.0, 1.0), knob_r, Color32::from_black_alpha(60));
    painter.circle_filled(knob, knob_r, Color32::WHITE);
}

/// A title-bar control of the frameless window (minimize, maximize, close):
/// a bare line icon with a soft disc under the pointer. `danger` turns that
/// disc red, for close.
pub fn window_button(ui: &Ui, rect: Rect, id: &str, glyph: Glyph, danger: bool, theme: &Theme) -> Response {
    let response = ui.interact(rect, ui.scope_id().with(id), Sense::click());
    let painter = ui.painter();
    let hot = response.hovered() || response.is_pointer_button_down_on();
    if hot {
        let fill = if danger {
            Color32::from_rgb(229, 72, 77)
        } else {
            Color32::from_white_alpha(if response.is_pointer_button_down_on() { 30 } else { 18 })
        };
        painter.circle_filled(rect.center(), rect.width() * 0.5, fill);
    }
    let color = if hot { Color32::WHITE } else { theme.muted() };
    paint_glyph(painter, rect.center(), rect.width() * 0.62, glyph, color);
    response
}

/* ---------- audio visualizer styles ---------- */

/// Draws the visualizer in `plot` (the area above the baseline) in the
/// chosen style. `spectrum` and `peaks` are 0..1 per band (low to high),
/// `wave` is the recent waveform in −1..1. Shared by the visualizer panel
/// and the style previews in Settings.
pub fn paint_visualizer(
    painter: &Painter,
    plot: Rect,
    style: crate::config::VisualizerStyle,
    spectrum: &[f32],
    peaks: &[f32],
    wave: &[f32],
    theme: &Theme,
) {
    use crate::config::VisualizerStyle as Style;
    if plot.width() < 8.0 || plot.height() < 8.0 || spectrum.is_empty() {
        return;
    }
    let bands = spectrum.len();
    let gap = if plot.width() / bands as f32 > 6.0 { 3.0 } else { 1.0 };
    let bar_width = ((plot.width() - gap * (bands - 1) as f32) / bands as f32).max(1.0);
    let x_of = |index: usize| plot.left() + index as f32 * (bar_width + gap);

    match style {
        Style::Bars => {
            for (index, value) in spectrum.iter().enumerate() {
                let height = (value * plot.height()).max(2.0);
                let x = x_of(index);
                let bar = Rect::from_min_max(
                    pos2(x, plot.bottom() - height),
                    pos2(x + bar_width, plot.bottom()),
                );
                theme::gradient_rect(painter, bar, bar_width * 0.35, theme.accent_a, theme.accent_b, 90.0);
            }
        }
        Style::Mirror => {
            let mid = plot.center().y;
            for (index, value) in spectrum.iter().enumerate() {
                let half = (value * plot.height() * 0.5).max(1.5);
                let x = x_of(index);
                let top = Rect::from_min_max(pos2(x, mid - half), pos2(x + bar_width, mid));
                let bottom = Rect::from_min_max(pos2(x, mid), pos2(x + bar_width, mid + half));
                theme::gradient_rect(painter, top, bar_width * 0.35, theme.accent_b, theme.accent_a, 90.0);
                theme::gradient_rect(painter, bottom, bar_width * 0.35, theme.accent_a, theme.accent_b, 90.0);
            }
        }
        Style::Wave => {
            let mid = plot.center().y;
            painter.line_segment(
                [pos2(plot.left(), mid), pos2(plot.right(), mid)],
                Stroke::new(1.0, Color32::from_white_alpha(18)),
            );
            if wave.len() >= 2 {
                let amplitude = plot.height() * 0.46;
                let points: Vec<egui::Pos2> = wave
                    .iter()
                    .enumerate()
                    .map(|(index, sample)| {
                        pos2(
                            plot.left() + plot.width() * index as f32 / (wave.len() - 1) as f32,
                            mid - sample * amplitude,
                        )
                    })
                    .collect();
                // A soft glow under a bright core line.
                painter.add(egui::Shape::line(
                    points.clone(),
                    Stroke::new(7.0, with_alpha(theme.accent_b, 46)),
                ));
                painter.add(egui::Shape::line(
                    points,
                    Stroke::new(2.4, theme::lerp_color(theme.accent_b, Color32::WHITE, 0.25)),
                ));
            }
        }
        Style::Spectrum => {
            // Smooth curve through the bands (cosine interpolation), filled
            // with a fading gradient and outlined by a bright line.
            let steps = (bands * 3).max(2);
            let level = |t: f32| {
                let f = t * (bands - 1) as f32;
                let k = f.floor() as usize;
                let u = f - k as f32;
                let a = spectrum[k.min(bands - 1)];
                let b = spectrum[(k + 1).min(bands - 1)];
                let w = (1.0 - (u * std::f32::consts::PI).cos()) * 0.5;
                a + (b - a) * w
            };
            let points: Vec<egui::Pos2> = (0..=steps)
                .map(|step| {
                    let t = step as f32 / steps as f32;
                    pos2(
                        plot.left() + plot.width() * t,
                        plot.bottom() - (level(t) * plot.height()).max(1.0),
                    )
                })
                .collect();
            let mut mesh = egui::Mesh::default();
            let top_color = with_alpha(theme.accent_b, 170);
            let bottom_color = with_alpha(theme.accent_a, 12);
            for point in &points {
                mesh.colored_vertex(*point, top_color);
                mesh.colored_vertex(pos2(point.x, plot.bottom()), bottom_color);
            }
            for index in 0..points.len() as u32 - 1 {
                let (a, b, c, d) = (index * 2, index * 2 + 1, index * 2 + 2, index * 2 + 3);
                mesh.add_triangle(a, b, c);
                mesh.add_triangle(b, d, c);
            }
            painter.add(egui::Shape::mesh(mesh));
            painter.add(egui::Shape::line(
                points,
                Stroke::new(2.0, theme::lerp_color(theme.accent_b, Color32::WHITE, 0.3)),
            ));
        }
        Style::Led => {
            // Fewer, wider columns; each is the loudest of its bands.
            let columns = ((plot.width() / 16.0) as usize).clamp(8, 24).min(bands);
            let rows = ((plot.height() / 12.0) as usize).clamp(6, 18);
            let column_w = plot.width() / columns as f32;
            let row_h = plot.height() / rows as f32;
            let hot = Color32::from_rgb(255, 79, 180);
            for column in 0..columns {
                let from = column * bands / columns;
                let to = ((column + 1) * bands / columns).max(from + 1);
                let value = spectrum[from..to].iter().fold(0.0f32, |m, v| m.max(*v));
                let lit = (value * rows as f32).round() as usize;
                for row in 0..rows {
                    let cell = Rect::from_min_size(
                        pos2(
                            plot.left() + column as f32 * column_w + 1.5,
                            plot.bottom() - (row + 1) as f32 * row_h + 1.5,
                        ),
                        vec2((column_w - 3.0).max(1.0), (row_h - 3.0).max(1.0)),
                    );
                    let height = row as f32 / rows as f32;
                    let color = if row >= lit {
                        Color32::from_white_alpha(14)
                    } else if height >= 0.72 {
                        hot
                    } else if height >= 0.45 {
                        theme.accent_a
                    } else {
                        theme.accent_b
                    };
                    painter.rect_filled(cell, 2.0, color);
                }
            }
        }
        Style::Peaks => {
            let thin = (bar_width * 0.8).max(1.5);
            for (index, value) in spectrum.iter().enumerate() {
                let x = x_of(index) + (bar_width - thin) * 0.5;
                let height = (value * plot.height()).max(1.0);
                let bar = Rect::from_min_max(
                    pos2(x, plot.bottom() - height),
                    pos2(x + thin, plot.bottom()),
                );
                theme::gradient_rect(
                    painter,
                    bar,
                    1.0,
                    with_alpha(theme.accent_a, 150),
                    with_alpha(theme.accent_b, 230),
                    90.0,
                );
                let peak = peaks.get(index).copied().unwrap_or(*value).max(*value);
                let cap_y = plot.bottom() - (peak * plot.height()).max(2.0);
                painter.rect_filled(
                    Rect::from_min_max(pos2(x - 0.5, cap_y - 3.0), pos2(x + thin + 0.5, cap_y)),
                    1.0,
                    Color32::WHITE,
                );
            }
        }
    }
}

/// A made-up but music-like spectrum and waveform, for the style previews.
pub fn sample_visualizer_data(bands: usize) -> (Vec<f32>, Vec<f32>, Vec<f32>) {
    let spectrum: Vec<f32> = (0..bands)
        .map(|index| {
            let x = index as f32 / bands as f32;
            let body = (-((x - 0.28) / 0.22).powi(2)).exp() * 0.8 + 0.22 * (1.0 - x);
            (body * (0.75 + 0.25 * (index as f32 * 1.7).sin().abs()) + 0.04).clamp(0.04, 1.0)
        })
        .collect();
    let peaks = spectrum.iter().map(|v| (v + 0.12).min(1.0)).collect();
    let wave = (0..80)
        .map(|index| {
            let t = index as f32 / 80.0 * std::f32::consts::TAU;
            ((t * 2.0).sin() * 0.55 + (t * 5.0).sin() * 0.25 + (t * 11.0).sin() * 0.1).clamp(-1.0, 1.0)
        })
        .collect();
    (spectrum, peaks, wave)
}
