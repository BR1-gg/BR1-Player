//! The Windows media session (System Media Transport Controls).
//!
//! This is what makes BR1 Player a "playing app" for Windows: the volume
//! flyout, the lock screen, the keyboard media keys and any app that lists
//! the media players running (Windows' media sessions) see the current
//! song, its cover and whether it is playing, and can play, pause, skip and
//! seek.
//!
//! Windows calls the button handlers on its own threads, so presses go
//! through a channel and wake the winit event loop with an empty user
//! event, like the tray (see `tray.rs`); the app drains them in
//! `about_to_wait`.

use std::sync::mpsc::{channel, Receiver};
use std::time::Instant;

use windows::core::{factory, HSTRING};
use windows::Foundation::{TimeSpan, TypedEventHandler};
use windows::Media::{
    MediaPlaybackStatus, MediaPlaybackType, PlaybackPositionChangeRequestedEventArgs,
    SystemMediaTransportControls, SystemMediaTransportControlsButton,
    SystemMediaTransportControlsButtonPressedEventArgs,
    SystemMediaTransportControlsTimelineProperties,
};
use windows::Storage::Streams::{DataWriter, InMemoryRandomAccessStream, RandomAccessStreamReference};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::WinRT::ISystemMediaTransportControlsInterop;
use winit::event_loop::EventLoopProxy;
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::Window;

use crate::app::{NowPlaying, RemoteCommand};

/// A press on a Windows media control.
#[derive(Clone, Copy, Debug)]
enum Press {
    Play,
    Pause,
    Next,
    Previous,
    /// Jump to this many seconds into the song.
    SeekTo(f32),
}

/// What was last handed to Windows, so it is only told about changes.
struct Shown {
    index: Option<usize>,
    playing: bool,
    duration: f32,
    /// Position last reported and when, to notice seeks.
    position: f32,
    at: Instant,
}

pub struct MediaSession {
    controls: SystemMediaTransportControls,
    presses: Receiver<Press>,
    shown: Option<Shown>,
}

/// Windows timestamps count 100 ns ticks.
fn span(seconds: f32) -> TimeSpan {
    TimeSpan {
        Duration: (seconds.max(0.0) as f64 * 10_000_000.0) as i64,
    }
}

impl MediaSession {
    /// Opens the media session for the main window, or says why not.
    pub fn new(window: &Window, proxy: EventLoopProxy<()>) -> Result<Self, String> {
        let handle = window.window_handle().map_err(|err| err.to_string())?;
        let RawWindowHandle::Win32(win32) = handle.as_raw() else {
            return Err("not a Win32 window".to_string());
        };
        let hwnd = HWND(win32.hwnd.get() as *mut _);

        let interop = factory::<SystemMediaTransportControls, ISystemMediaTransportControlsInterop>()
            .map_err(|err| format!("media controls factory: {err}"))?;
        // SAFETY: the main window's own handle, alive for the whole app.
        let controls: SystemMediaTransportControls = unsafe { interop.GetForWindow(hwnd) }
            .map_err(|err| format!("media controls for the window: {err}"))?;

        let setup = || -> windows::core::Result<()> {
            controls.SetIsEnabled(true)?;
            controls.SetIsPlayEnabled(true)?;
            controls.SetIsPauseEnabled(true)?;
            controls.SetIsNextEnabled(true)?;
            controls.SetIsPreviousEnabled(true)?;
            controls.SetPlaybackStatus(MediaPlaybackStatus::Closed)?;
            Ok(())
        };
        setup().map_err(|err| format!("media controls setup: {err}"))?;

        let (sender, presses) = channel();

        let button_sender = sender.clone();
        let button_proxy = proxy.clone();
        controls
            .ButtonPressed(&TypedEventHandler::<
                SystemMediaTransportControls,
                SystemMediaTransportControlsButtonPressedEventArgs,
            >::new(move |_, args| {
                let Ok(args) = args.ok() else {
                    return Ok(());
                };
                let press = match args.Button()? {
                    SystemMediaTransportControlsButton::Play => Press::Play,
                    SystemMediaTransportControlsButton::Pause => Press::Pause,
                    SystemMediaTransportControlsButton::Stop => Press::Pause,
                    SystemMediaTransportControlsButton::Next => Press::Next,
                    SystemMediaTransportControlsButton::Previous => Press::Previous,
                    _ => return Ok(()),
                };
                let _ = button_sender.send(press);
                let _ = button_proxy.send_event(());
                Ok(())
            }))
            .map_err(|err| format!("media buttons: {err}"))?;

        controls
            .PlaybackPositionChangeRequested(&TypedEventHandler::<
                SystemMediaTransportControls,
                PlaybackPositionChangeRequestedEventArgs,
            >::new(move |_, args| {
                let Ok(args) = args.ok() else {
                    return Ok(());
                };
                let seconds = args.RequestedPlaybackPosition()?.Duration as f64 / 10_000_000.0;
                let _ = sender.send(Press::SeekTo(seconds as f32));
                let _ = proxy.send_event(());
                Ok(())
            }))
            .map_err(|err| format!("media seek: {err}"))?;

        Ok(Self {
            controls,
            presses,
            shown: None,
        })
    }

    /// The presses since the last call, as player commands for `now`.
    pub fn poll(&self, now: &NowPlaying) -> Vec<RemoteCommand> {
        let mut commands = Vec::new();
        // Tracks the state the earlier presses of this batch lead to.
        let mut playing = now.playing;
        while let Ok(press) = self.presses.try_recv() {
            let command = match press {
                Press::Play if !playing => Some(RemoteCommand::TogglePlay),
                Press::Pause if playing => Some(RemoteCommand::TogglePlay),
                Press::Play | Press::Pause => None,
                Press::Next => Some(RemoteCommand::Next),
                Press::Previous => Some(RemoteCommand::Previous),
                Press::SeekTo(seconds) if now.duration > 0.0 => {
                    Some(RemoteCommand::Seek(seconds / now.duration))
                }
                Press::SeekTo(_) => None,
            };
            if let Some(command) = command {
                if command == RemoteCommand::TogglePlay {
                    playing = !playing;
                }
                commands.push(command);
            }
        }
        commands
    }

    /// Tells Windows about the current song and playback state. Cheap when
    /// nothing changed; `cover` is the song's embedded picture (JPEG/PNG).
    pub fn sync(&mut self, now: &NowPlaying, cover: Option<&[u8]>) {
        let song_changed = self.shown.as_ref().is_none_or(|shown| shown.index != now.index);
        if song_changed {
            let _ = self.show_song(now, cover);
        }

        let playing_changed = self.shown.as_ref().is_none_or(|shown| shown.playing != now.playing);
        if song_changed || playing_changed {
            let status = match (now.index, now.playing) {
                (None, _) => MediaPlaybackStatus::Closed,
                (Some(_), true) => MediaPlaybackStatus::Playing,
                (Some(_), false) => MediaPlaybackStatus::Paused,
            };
            let _ = self.controls.SetPlaybackStatus(status);
        }

        // The timeline: on any change, on a seek (the position is not where
        // it would have got to by itself), and every few seconds.
        let timeline_due = match &self.shown {
            None => true,
            Some(shown) => {
                let elapsed = shown.at.elapsed().as_secs_f32();
                let expected = if shown.playing { shown.position + elapsed } else { shown.position };
                song_changed
                    || playing_changed
                    || (shown.duration - now.duration).abs() > 0.5
                    || (now.position - expected).abs() > 1.5
                    || elapsed > 5.0
            }
        };
        if timeline_due && now.index.is_some() {
            let _ = self.show_timeline(now);
        }

        if song_changed || playing_changed || timeline_due {
            self.shown = Some(Shown {
                index: now.index,
                playing: now.playing,
                duration: now.duration,
                position: now.position,
                at: Instant::now(),
            });
        }
    }

    fn show_song(&self, now: &NowPlaying, cover: Option<&[u8]>) -> windows::core::Result<()> {
        let display = self.controls.DisplayUpdater()?;
        display.ClearAll()?;
        if now.index.is_some() {
            display.SetType(MediaPlaybackType::Music)?;
            let music = display.MusicProperties()?;
            music.SetTitle(&HSTRING::from(now.title.as_str()))?;
            music.SetArtist(&HSTRING::from(now.artist.as_str()))?;
            music.SetAlbumTitle(&HSTRING::from(now.album.as_str()))?;
            if let Some(bytes) = cover.filter(|bytes| !bytes.is_empty()) {
                // A cover Windows cannot read only loses the picture.
                if let Ok(thumbnail) = thumbnail(bytes) {
                    let _ = display.SetThumbnail(&thumbnail);
                }
            }
        }
        display.Update()
    }

    fn show_timeline(&self, now: &NowPlaying) -> windows::core::Result<()> {
        let timeline = SystemMediaTransportControlsTimelineProperties::new()?;
        let duration = now.duration.max(0.0);
        timeline.SetStartTime(span(0.0))?;
        timeline.SetMinSeekTime(span(0.0))?;
        timeline.SetEndTime(span(duration))?;
        timeline.SetMaxSeekTime(span(duration))?;
        timeline.SetPosition(span(now.position.clamp(0.0, duration)))?;
        self.controls.UpdateTimelineProperties(&timeline)
    }
}

/// The picture bytes as a stream Windows can show.
fn thumbnail(bytes: &[u8]) -> windows::core::Result<RandomAccessStreamReference> {
    let stream = InMemoryRandomAccessStream::new()?;
    let writer = DataWriter::CreateDataWriter(&stream.GetOutputStreamAt(0)?)?;
    writer.WriteBytes(bytes)?;
    // An in-memory store finishes at once; the wait is only a formality.
    writer.StoreAsync()?.join()?;
    writer.FlushAsync()?.join()?;
    writer.DetachStream()?;
    stream.Seek(0)?;
    RandomAccessStreamReference::CreateFromStream(&stream)
}
