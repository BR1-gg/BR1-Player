//! The system tray icon: the BR1 logo next to the clock. Left click opens
//! the mini player, right click the quick menu; both are BR1's own small
//! windows (see `mini_player.rs`), drawn like the rest of the app instead of
//! the plain Windows menu.
//!
//! Tray events arrive on another thread, so they go through a channel and
//! wake the winit event loop with an empty user event; the app drains them
//! in `about_to_wait`.

use std::sync::mpsc::{channel, Receiver};

use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use winit::event_loop::EventLoopProxy;

use crate::app::NowPlaying;
use crate::mini_player::PopupKind;

/// The tray icon's position and size in physical screen pixels.
#[derive(Clone, Copy, Debug)]
pub struct Anchor {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// What a tray interaction asks the app to do.
#[derive(Clone, Copy, Debug)]
pub enum TrayAction {
    /// Open or close a popup (mini player or quick menu) above the icon.
    TogglePopup(PopupKind, Anchor),
    ShowWindow,
}

pub struct Tray {
    icon: TrayIcon,
    events: Receiver<TrayIconEvent>,
    /// The tooltip line last shown, so it is only rewritten on change.
    shown: Option<String>,
}

impl Tray {
    /// Creates the tray icon, or says why Windows refused it.
    pub fn new(proxy: EventLoopProxy<()>) -> Result<Self, String> {
        let (sender, events) = channel();
        TrayIconEvent::set_event_handler(Some(move |event| {
            let _ = sender.send(event);
            let _ = proxy.send_event(());
        }));

        // Resource 1 is the BR1 logo embedded in the exe (build.rs).
        let icon = Icon::from_resource(1, Some((32, 32)))
            .map_err(|err| format!("tray icon resource: {err}"))?;
        let tray = TrayIconBuilder::new()
            .with_tooltip("BR1 Player")
            .with_icon(icon)
            .build()
            .map_err(|err| format!("tray icon: {err}"))?;

        Ok(Self {
            icon: tray,
            events,
            shown: None,
        })
    }

    /// Keeps the tooltip on the current song.
    pub fn sync(&mut self, now: &NowPlaying) {
        let line = if now.index.is_some() {
            format!("BR1 Player — {} · {}", now.title, now.artist)
        } else {
            "BR1 Player".to_string()
        };
        // Tooltips are limited to 127 characters.
        let line: String = line.chars().take(120).collect();
        if self.shown.as_ref() != Some(&line) {
            let _ = self.icon.set_tooltip(Some(&line));
            self.shown = Some(line);
        }
    }

    /// Everything clicked since the last call.
    pub fn poll(&self) -> Vec<TrayAction> {
        let mut actions = Vec::new();
        while let Ok(event) = self.events.try_recv() {
            match event {
                TrayIconEvent::Click {
                    rect,
                    button,
                    button_state: MouseButtonState::Up,
                    ..
                } => {
                    let anchor = Anchor {
                        x: rect.position.x,
                        y: rect.position.y,
                        width: rect.size.width as f64,
                        height: rect.size.height as f64,
                    };
                    match button {
                        MouseButton::Left => {
                            actions.push(TrayAction::TogglePopup(PopupKind::Player, anchor))
                        }
                        MouseButton::Right => {
                            actions.push(TrayAction::TogglePopup(PopupKind::Menu, anchor))
                        }
                        _ => {}
                    }
                }
                TrayIconEvent::DoubleClick {
                    button: MouseButton::Left,
                    ..
                } => actions.push(TrayAction::ShowWindow),
                _ => {}
            }
        }
        actions
    }
}
