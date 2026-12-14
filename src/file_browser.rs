//! In-app file browser, used where the system has no file dialog for the
//! app: on Android (and in the phone layout on the desktop, to try it). It
//! lists the phone's storage directly, folders first, and shows only the
//! files that fit what is being picked (music, a photo, a video).
//!
//! It is drawn as a solid card over the dashboard frame, like Settings, and
//! reports back once: cancelled, or the paths that were picked.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use egui::{pos2, vec2, Align, Align2, Color32, FontId, Id, Layout, Rect, Sense, Stroke, UiBuilder};

use crate::glass::GlassSlot;
use crate::theme::{self, Theme};
use crate::ui::{self, Glyph};

/// What the picked paths are for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PickPurpose {
    /// Songs to add to the library (several at once).
    AddFiles,
    /// A folder of songs to add to the library.
    AddFolder,
    /// The music folder (Settings → Library).
    LibraryFolder,
    /// The music folder on the first-start setup screen.
    SetupFolder,
    BackgroundPhoto,
    BackgroundVideo,
}

impl PickPurpose {
    fn title(self) -> &'static str {
        match self {
            Self::AddFiles => "Add music",
            Self::AddFolder => "Add a music folder",
            Self::LibraryFolder | Self::SetupFolder => "Choose your music folder",
            Self::BackgroundPhoto => "Choose a background photo",
            Self::BackgroundVideo => "Choose a background video",
        }
    }

    /// Picks a folder rather than files.
    fn wants_folder(self) -> bool {
        matches!(self, Self::AddFolder | Self::LibraryFolder | Self::SetupFolder)
    }

    /// The files it lists (folders are always listed).
    fn accepts(self, path: &Path) -> bool {
        let extension = path
            .extension()
            .map(|ext| ext.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        match self {
            Self::AddFiles => crate::library::is_audio(path),
            Self::AddFolder | Self::LibraryFolder | Self::SetupFolder => false,
            Self::BackgroundPhoto => {
                matches!(extension.as_str(), "png" | "jpg" | "jpeg" | "webp" | "bmp" | "gif")
            }
            Self::BackgroundVideo => {
                matches!(extension.as_str(), "mp4" | "webm" | "mkv" | "mov" | "m4v" | "avi")
            }
        }
    }

    /// Where it opens: the first of these that exists under the storage root.
    fn start_folders(self) -> &'static [&'static str] {
        match self {
            Self::BackgroundPhoto => &["Pictures", "DCIM", "Download"],
            Self::BackgroundVideo => &["Movies", "DCIM", "Download"],
            _ => &["Music", "Download"],
        }
    }

    /// Shortcut chips under the path.
    fn shortcuts(self) -> &'static [&'static str] {
        match self {
            Self::BackgroundPhoto => &["Pictures", "DCIM", "Download"],
            Self::BackgroundVideo => &["Movies", "DCIM", "Download"],
            _ => &["Music", "Download", "Documents"],
        }
    }

    fn file_glyph(self) -> Glyph {
        match self {
            Self::BackgroundPhoto => Glyph::Image,
            Self::BackgroundVideo => Glyph::Video,
            _ => Glyph::Note,
        }
    }
}

/// How the browser closed.
pub enum BrowserResult {
    Cancelled,
    Picked(Vec<PathBuf>),
}

struct Entry {
    path: PathBuf,
    name: String,
    is_dir: bool,
}

pub struct FileBrowser {
    pub purpose: PickPurpose,
    /// Top of what it browses (the phone's shared storage); "up" stops here.
    root: PathBuf,
    dir: PathBuf,
    entries: Vec<Entry>,
    /// Songs ticked so far (AddFiles), across folders.
    selected: BTreeSet<PathBuf>,
    error: Option<String>,
}

impl FileBrowser {
    pub fn new(purpose: PickPurpose, root: PathBuf) -> Self {
        let start = purpose
            .start_folders()
            .iter()
            .map(|name| root.join(name))
            .find(|dir| dir.is_dir())
            .unwrap_or_else(|| root.clone());
        let mut browser = Self {
            purpose,
            root,
            dir: start.clone(),
            entries: Vec::new(),
            selected: BTreeSet::new(),
            error: None,
        };
        browser.open(start);
        browser
    }

    fn open(&mut self, dir: PathBuf) {
        self.entries.clear();
        self.error = None;
        match std::fs::read_dir(&dir) {
            Ok(read) => {
                for entry in read.flatten() {
                    let path = entry.path();
                    let name = entry.file_name().to_string_lossy().into_owned();
                    if name.starts_with('.') {
                        continue;
                    }
                    let is_dir = path.is_dir();
                    if is_dir || self.purpose.accepts(&path) {
                        self.entries.push(Entry { path, name, is_dir });
                    }
                }
                self.entries.sort_by(|a, b| {
                    b.is_dir
                        .cmp(&a.is_dir)
                        .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
                });
            }
            Err(err) => {
                self.error = Some(format!(
                    "Cannot open this folder ({err}). On Android, allow BR1 Player to access music, photos and videos in the system settings."
                ));
            }
        }
        self.dir = dir;
    }

    /// The folder, shown relative to the storage root ("Phone › Music").
    fn location(&self) -> String {
        let base = if cfg!(target_os = "android") { "Phone" } else { "Home" };
        match self.dir.strip_prefix(&self.root) {
            Ok(rest) if rest.as_os_str().is_empty() => base.to_string(),
            Ok(rest) => {
                let parts: Vec<String> = rest
                    .components()
                    .map(|part| part.as_os_str().to_string_lossy().into_owned())
                    .collect();
                format!("{base} › {}", parts.join(" › "))
            }
            Err(_) => self.dir.display().to_string(),
        }
    }

    /// Draws the browser as a card over `card` (the dashboard frame on the
    /// phone) and returns how it closed, once it does.
    pub fn show(&mut self, ctx: &egui::Context, card: Rect, theme: &Theme) -> Option<BrowserResult> {
        let screen = ctx.content_rect();
        let mut result = None;
        let mut go_to: Option<PathBuf> = None;

        egui::Area::new(Id::unique("file-browser"))
            // Above everything, Settings included (it can be opened from there).
            .order(egui::Order::Tooltip)
            .fade_in(false)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                // The backdrop takes every touch outside the card.
                let (backdrop, _) = ui.allocate_exact_size(screen.size(), Sense::click_and_drag());
                let painter = ui.painter();
                painter.rect_filled(backdrop, 0.0, Color32::from_black_alpha(160));
                let radius = theme.radius + crate::app::FRAME_GAP;
                let base = theme::lerp_color(Color32::from_rgb(12, 11, 18), theme.accent_a, 0.07);
                painter.rect_filled(card, radius, base);
                theme::gradient_rect(
                    painter,
                    card.shrink(1.0),
                    radius - 1.0,
                    theme::with_alpha(theme.accent_a, 46),
                    Color32::TRANSPARENT,
                    160.0,
                );
                painter.rect_stroke(
                    card,
                    radius,
                    Stroke::new(1.0, Color32::from_white_alpha(30)),
                    egui::StrokeKind::Inside,
                );

                let inner = card.shrink(16.0);
                let mut child = ui.new_child(
                    UiBuilder::new()
                        .max_rect(inner)
                        .layout(Layout::top_down(Align::Min))
                        .id_salt("file-browser-content"),
                );
                child.set_clip_rect(inner);
                child.spacing_mut().item_spacing = vec2(8.0, 8.0);
                let ui = &mut child;

                // Title and close.
                let (head, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::hover());
                ui.painter().text(
                    pos2(head.left(), head.center().y),
                    Align2::LEFT_CENTER,
                    self.purpose.title(),
                    FontId::proportional(16.0),
                    theme.text(),
                );
                let close = Rect::from_center_size(pos2(head.right() - 20.0, head.center().y), vec2(40.0, 40.0));
                if ui::circle_button(ui, close, "file-browser-close", Glyph::Close, theme, GlassSlot::SettingsControl)
                    .clicked()
                {
                    result = Some(BrowserResult::Cancelled);
                }

                // Back, and where we are.
                let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::hover());
                let can_go_up = self.dir != self.root && self.dir.starts_with(&self.root);
                let mut text_left = row.left();
                if can_go_up {
                    let back = Rect::from_min_size(row.min, vec2(36.0, 36.0));
                    if ui::circle_button(ui, back, "file-browser-up", Glyph::Back, theme, GlassSlot::SettingsControl)
                        .clicked()
                    {
                        go_to = self.dir.parent().map(Path::to_path_buf);
                    }
                    text_left = back.right() + 10.0;
                }
                let location = self.location();
                let painter = ui.painter();
                painter.text(
                    pos2(text_left, row.center().y),
                    Align2::LEFT_CENTER,
                    ui::ellipsize(painter, &location, &FontId::proportional(12.5), theme.muted(), row.right() - text_left),
                    FontId::proportional(12.5),
                    theme.muted(),
                );

                // Shortcuts.
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                    for name in self.purpose.shortcuts() {
                        let dir = self.root.join(name);
                        if !dir.is_dir() {
                            continue;
                        }
                        let label = name.to_uppercase();
                        if ui::chip_button(ui, &label, self.dir == dir, label.len() as f32 * 6.4 + 22.0, theme, GlassSlot::SettingsControl)
                            .clicked()
                        {
                            go_to = Some(dir);
                        }
                    }
                });

                // The listing, with room left for the footer.
                let footer_height = 44.0;
                let list_height = (ui.available_height() - footer_height - 8.0).max(60.0);
                egui::ScrollArea::vertical()
                    .id_salt(("file-browser-list", self.dir.display().to_string()))
                    .auto_shrink([false, false])
                    .max_height(list_height)
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.spacing_mut().item_spacing.y = 2.0;
                        if let Some(error) = &self.error {
                            ui.label(egui::RichText::new(error).size(12.0).color(theme.muted()));
                        } else if self.entries.is_empty() {
                            let empty = if self.purpose.wants_folder() {
                                "No folders here. Use this folder, or go back."
                            } else {
                                "Nothing to pick here. Open a folder, or go back."
                            };
                            ui.add_space(12.0);
                            ui.label(egui::RichText::new(empty).size(12.0).color(theme.faint()));
                        }
                        for entry in &self.entries {
                            let (rect, response) =
                                ui.allocate_exact_size(vec2(ui.available_width(), 48.0), Sense::click());
                            let ticked = self.selected.contains(&entry.path);
                            let painter = ui.painter();
                            if ticked {
                                painter.rect_filled(rect, 10.0, theme::with_alpha(theme.accent_a, 60));
                            } else if response.hovered() {
                                painter.rect_filled(rect, 10.0, Color32::from_white_alpha(10));
                            }
                            let glyph = if entry.is_dir { Glyph::Folder } else { self.purpose.file_glyph() };
                            let icon_color = if entry.is_dir { theme.accent_b } else { theme.muted() };
                            ui::paint_glyph(painter, pos2(rect.left() + 22.0, rect.center().y), 34.0, glyph, icon_color);
                            let right_pad = if ticked { 40.0 } else { 12.0 };
                            painter.text(
                                pos2(rect.left() + 46.0, rect.center().y),
                                Align2::LEFT_CENTER,
                                ui::ellipsize(painter, &entry.name, &FontId::proportional(13.5), theme.text(), rect.width() - 46.0 - right_pad),
                                FontId::proportional(13.5),
                                theme.text(),
                            );
                            if ticked {
                                ui::paint_glyph(painter, pos2(rect.right() - 20.0, rect.center().y), 28.0, Glyph::Check, theme.accent_b);
                            }
                            if response.clicked() {
                                if entry.is_dir {
                                    go_to = Some(entry.path.clone());
                                } else if self.purpose == PickPurpose::AddFiles {
                                    if !self.selected.remove(&entry.path) {
                                        self.selected.insert(entry.path.clone());
                                    }
                                } else {
                                    result = Some(BrowserResult::Picked(vec![entry.path.clone()]));
                                }
                            }
                        }
                    });

                // Footer: what tapping does, or the button that finishes.
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    match self.purpose {
                        PickPurpose::AddFiles => {
                            let count = self.selected.len();
                            let label = if count == 0 {
                                "Tap songs to tick them".to_string()
                            } else {
                                format!("Add {count} song{}", if count == 1 { "" } else { "s" })
                            };
                            if ui::pill_button_sized(ui, 190.0, &label, count > 0, theme, GlassSlot::SettingsControl)
                                .clicked()
                                && count > 0
                            {
                                result = Some(BrowserResult::Picked(self.selected.iter().cloned().collect()));
                            }
                            if ui::pill_button_sized(ui, 120.0, "Whole folder", false, theme, GlassSlot::SettingsControl)
                                .clicked()
                            {
                                result = Some(BrowserResult::Picked(vec![self.dir.clone()]));
                            }
                        }
                        purpose if purpose.wants_folder() => {
                            if ui::pill_button_sized(ui, 190.0, "Use this folder", true, theme, GlassSlot::SettingsControl)
                                .clicked()
                            {
                                result = Some(BrowserResult::Picked(vec![self.dir.clone()]));
                            }
                        }
                        _ => {
                            ui.label(egui::RichText::new("Tap a file to choose it.").size(12.0).color(theme.faint()));
                        }
                    }
                });
            });

        if let Some(dir) = go_to {
            self.open(dir);
        }
        result
    }
}
