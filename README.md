# BR1 Player

A polished music player for Windows, macOS, Linux and Android with playlist
downloads, a real 10-band equalizer, a live visualizer and true binaural spatial
audio.

![BR1 Player — Aurora dashboard](screenshots/01-aurora-dashboard.png)

## What it is

BR1 Player is a local-first music player. Keep your music in folders, build
playlists from those folders, or download playlists from YouTube and Spotify.
It is a portable app for Windows, macOS, Linux and Android with no account, no
cloud library and no installer.

## What you can do

- **Play your library** — scan a music folder, browse playlists and covers, and
  play MP3, FLAC, WAV, OGG and M4A/AAC files.
- **Download music** — paste a YouTube or Spotify playlist link and let BR1
  Player download, convert and tag the tracks. Choose the MP3 quality, run
  several downloads at once, and watch per-track progress. The downloader is
  in Settings → Downloads.
- **Shape the sound** — a real 10-band equalizer with Flat, Bass, Vocal and Club
  presets, in Settings → Equalizer.
- **See the music** — a live visualizer in six styles: Bars, Mirror, Wave (the
  real waveform), Spectrum, LED and Peaks. Pick one in Settings → Appearance →
  Visualizer style; every style follows the theme colours.
- **Listen in 3D** — true binaural spatial audio for headphones. Front, back,
  above and below sound like different directions, not just left/right volume.
  Move the sound around, set its distance and height, turn the listener's head,
  choose built-in or measured head-related profiles, compare with normal stereo
  panning, and use the built-in listening tests. The ON/OFF chip in its header
  switches the whole renderer; while it is off — or while the component is not on
  the dashboard — playback stays untouched stereo.
- **Control it from the tray** — the BR1 logo sits next to the clock. Left
  click opens a mini player (cover, seek bar, transport, volume); right click
  opens a quick menu (play/pause, next, previous, shuffle, repeat, show, quit);
  double click brings the window back.
- **Make it yours** — eight theme presets, a custom gradient and frame, your own
  photo or looping video background with independent DIM and BLUR controls,
  and optional Liquid Glass surfaces. Components snap to a dashboard grid whose
  gutters follow the spacing setting, so changing the spacing reflows the whole
  layout at once. Add, remove and arrange the components from the `+` menu.
- **A clean window** — a frameless window with rounded corners that follow the
  dashboard and the panels inside it, its own minimize/maximize/close controls
  next to the settings gear, and a player that shows the cover beside the song
  (or across the whole player, if you prefer).
- **A real Windows music player** — BR1 Player registers itself with Windows
  on start (for your user only, no admin rights): it shows up in **Open with**
  for MP3, FLAC, WAV, OGG, M4A and the other audio types, and in **Settings →
  Apps → Default apps**, where you can make it your music player. Opening a
  song plays it straight away. While it plays, Windows knows: the song, artist
  and cover show in the volume flyout and on the lock screen, the keyboard
  media keys work, and apps that list the running media players see BR1
  Player and can play, pause, skip and seek it.
- **Keep it local** — your music, settings and playback stay on your computer.
  No account and no cloud library.

## Screenshots

### Aurora — main dashboard

![Aurora dashboard](screenshots/01-aurora-dashboard.png)

### Sunset — spatial audio

![Sunset spatial audio](screenshots/02-sunset-spatial.png)

### Ocean — visualizer and equalizer

![Ocean visualizer and equalizer](screenshots/03-ocean-visualizer.png)

### Royal — main dashboard with Liquid Glass

![Royal dashboard with Liquid Glass](screenshots/04-royal-dashboard.png)

### Neon — full-cover player

![Neon dashboard with the full-cover player](screenshots/05-neon-full-cover.png)

### Neon — appearance settings

![Neon appearance settings](screenshots/06-neon-settings.png)

## Getting started

1. Download the latest release from the **Releases** page.
2. Start it:
   - **Windows 10 or 11 (64-bit):** unzip `BR1-Player-<version>.zip` and run
     `BR1 Player.exe`.
   - **Linux (x86_64):** unpack `BR1-Player-<version>-linux-x86_64.tar.gz` and
     run `./br1-player`, or run `./install.sh` once to add BR1 Player to your
     app menu (it installs for your user only, no root needed).
   - **macOS 11 or later (Apple Silicon or Intel):** unzip
     `BR1-Player-<version>-macos.zip` and move **BR1 Player** to Applications.
     The app is not notarized by Apple yet, so the first time right-click it
     and choose **Open** (or allow it in System Settings → Privacy & Security).
   - **Android 8.0 or later (64-bit ARM, beta):** download
     `BR1-Player-<version>-android-arm64.apk` on the phone and open it. Android
     asks once to allow installing from your browser or file manager.
3. On the first start, BR1 Player automatically downloads its music tools and
   two measured KEMAR headphone profiles. There is nothing to install by hand,
   and this setup only happens once. Later starts use what is already there.

If a first-run download is interrupted, open **Settings → Downloads →
Download missing files** and it will fetch only what is missing.

On Linux, settings live in `~/.config/BR1 Player` and the tools in
`~/.local/share/BR1 Player/bin`. If yt-dlp, spotDL or FFmpeg are already
installed with your package manager, BR1 Player uses those instead of
downloading its own copy. Linux needs the usual desktop libraries (ALSA, GTK 3,
Vulkan or OpenGL drivers), which every desktop distribution already has.

On macOS, settings and tools live in `~/Library/Application Support/BR1 Player`,
and yt-dlp, spotDL or FFmpeg installed with Homebrew are used if present.

### Android (beta)

The Android app is the same player in a phone layout that fits the screen:
the current playlist on top, the player under it and the playlists as a strip
at the bottom, inside a fixed frame. **+** shows or hides components; Liquid
Glass, the visualizer, the equalizer (in Settings), spatial audio and the
themes all work as on the desktop.

- It plays the music in the phone's **Music** folder and asks for access to
  it on the first start.
- Background photos and videos are picked with the phone's own file picker;
  **Settings → Appearance → ADJUST** chooses which part of them shows. Videos
  play with the phone's own decoder.
- Downloading is not on Android yet: it needs yt-dlp, spotDL and FFmpeg as
  separate programs, which Android apps cannot run.
- The APK is signed with a test key, so it installs by hand but is not on the
  Play Store.

## Good to know

- The screenshots use a demo library of made-up songs.
- The player works offline; an internet connection is only needed for downloads
  and the first-run setup.
- The tray icon, the Windows media controls and "Open with" registration are
  Windows-only for now; everything else works the same on macOS and Linux.
- Windows 11 puts new tray icons behind the **^** arrow next to the clock. Drag
  the BR1 logo onto the taskbar, or turn it on under Settings → Personalization
  → Taskbar → Other system tray icons, to keep it visible.
- The release is not code-signed yet, so Windows SmartScreen or Defender may
  warn about it. The full source is in this repository.
- Downloads are saved under your chosen music folder. Playlist downloads get
  their own subfolder and cover.
- Only download music you have the rights to. You are responsible for following
  the terms of service of the sites you use.

## License

MIT — see [LICENSE](LICENSE).

Third-party components and downloaded assets keep their own licenses. The KEMAR
headphone data is downloaded from its public database and is credited in the
`ATTRIBUTION.txt` file next to the downloaded profiles.
