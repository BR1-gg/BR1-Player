//! Tells Windows that BR1 Player is a music player.
//!
//! BR1 Player is portable (no installer), so it registers itself for the
//! current user on start, under HKEY_CURRENT_USER only (no admin rights):
//!
//! - a ProgID, `BR1Player.Audio`, whose open command plays the file;
//! - `Applications\<exe>` with the audio types it supports;
//! - each audio extension's `OpenWithProgids`, so it is offered in
//!   "Open with" for those files;
//! - `Capabilities` + `RegisteredApplications`, so it is listed in
//!   Settings → Apps → Default apps and can be picked as the music player.
//!
//! It never takes over an extension by itself: Windows only lets the user
//! choose the default. The keys are rewritten only when the exe moved or
//! the registration layout changed, so a normal start writes nothing.

// Debug builds do not register (see main), so nothing here is used there.
#![cfg_attr(debug_assertions, allow(dead_code))]

/// Audio extensions offered to Windows. `.mp4` is left out on purpose: it
/// is mostly video, and the player should not show up for every video.
const EXTENSIONS: &[&str] = &[
    "mp3", "m4a", "aac", "flac", "wav", "ogg", "oga", "opus", "wma", "aiff", "aif", "weba",
];

const PROG_ID: &str = "BR1Player.Audio";
const APP_NAME: &str = "BR1 Player";
const APP_USER_MODEL_ID: &str = "BR1gg.BR1Player";
const CAPABILITIES: &str = r"Software\BR1\BR1 Player\Capabilities";
/// Bump when the keys written below change, so existing installs rewrite them.
const REVISION: &str = "1";

#[cfg(windows)]
pub fn register() {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let exe_path = exe.display().to_string();
    let exe_name = exe
        .file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_else(|| "BR1 Player.exe".to_string());

    let command = format!("\"{exe_path}\" \"%1\"");
    let icon = format!("\"{exe_path}\",0");

    // Already registered for this exe: nothing to do.
    if reg::get(CAPABILITIES, "BR1Command").as_deref() == Some(command.as_str())
        && reg::get(CAPABILITIES, "BR1Revision").as_deref() == Some(REVISION)
    {
        return;
    }

    // Every write must succeed before the markers say it is done.
    let mut ok = true;
    let mut put = |key: &str, name: &str, value: &str| ok &= reg::set(key, name, value);

    let classes = r"Software\Classes";

    // The ProgID the file types point at.
    let prog = format!(r"{classes}\{PROG_ID}");
    put(&prog, "", "Audio file (BR1 Player)");
    put(&prog, "FriendlyTypeName", "Audio file (BR1 Player)");
    put(&prog, "AppUserModelID", APP_USER_MODEL_ID);
    put(&format!(r"{prog}\DefaultIcon"), "", &icon);
    put(&format!(r"{prog}\shell"), "", "open");
    put(&format!(r"{prog}\shell\open"), "FriendlyAppName", APP_NAME);
    put(&format!(r"{prog}\shell\open\command"), "", &command);

    // The application itself, for "Open with" and the app picker.
    let app = format!(r"{classes}\Applications\{exe_name}");
    put(&app, "FriendlyAppName", APP_NAME);
    put(&format!(r"{app}\DefaultIcon"), "", &icon);
    put(&format!(r"{app}\shell\open\command"), "", &command);
    for ext in EXTENSIONS {
        put(&format!(r"{app}\SupportedTypes"), &format!(".{ext}"), "");
    }

    // Offered in "Open with" for each audio type, and for audio in general.
    for ext in EXTENSIONS {
        put(&format!(r"{classes}\.{ext}\OpenWithProgids"), PROG_ID, "");
    }
    put(
        &format!(r"{classes}\SystemFileAssociations\audio\OpenWithList\{exe_name}"),
        "",
        "",
    );

    // Listed under Default apps, where the user can make it the music player.
    put(CAPABILITIES, "ApplicationName", APP_NAME);
    put(
        CAPABILITIES,
        "ApplicationDescription",
        "Desktop music player with equalizer, visualizer and spatial audio",
    );
    put(CAPABILITIES, "ApplicationIcon", &icon);
    for ext in EXTENSIONS {
        put(&format!(r"{CAPABILITIES}\FileAssociations"), &format!(".{ext}"), PROG_ID);
    }
    put(r"Software\RegisteredApplications", APP_NAME, CAPABILITIES);

    // Markers last: a registration cut short is retried on the next start.
    if ok {
        reg::set(CAPABILITIES, "BR1Command", &command);
        reg::set(CAPABILITIES, "BR1Revision", REVISION);
    }
    reg::notify_associations_changed();
}

#[cfg(not(windows))]
pub fn register() {}

#[cfg(windows)]
mod reg {
    use std::ptr::{null, null_mut};

    // HKEY_CURRENT_USER is ((HKEY)(LONG)0x80000001): sign-extended to 64 bits.
    const HKEY_CURRENT_USER: isize = 0x8000_0001u32 as i32 as isize;
    const REG_SZ: u32 = 1;
    const RRF_RT_REG_SZ: u32 = 0x0000_0002;
    const SHCNE_ASSOCCHANGED: i32 = 0x0800_0000;
    const SHCNF_IDLIST: u32 = 0;

    #[link(name = "advapi32")]
    extern "system" {
        fn RegSetKeyValueW(
            key: isize,
            sub_key: *const u16,
            value_name: *const u16,
            kind: u32,
            data: *const u8,
            size: u32,
        ) -> i32;
        fn RegGetValueW(
            key: isize,
            sub_key: *const u16,
            value_name: *const u16,
            flags: u32,
            kind: *mut u32,
            data: *mut u8,
            size: *mut u32,
        ) -> i32;
    }

    #[link(name = "shell32")]
    extern "system" {
        fn SHChangeNotify(event: i32, flags: u32, item1: *const u8, item2: *const u8);
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// Writes a string value under HKCU, creating the key if needed. An empty
    /// `name` is the key's default value.
    pub fn set(key: &str, name: &str, value: &str) -> bool {
        let key = wide(key);
        let name = wide(name);
        let data = wide(value);
        // SAFETY: null-terminated UTF-16 buffers that outlive the call; the
        // size is the data's length in bytes, terminator included.
        let status = unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                name.as_ptr(),
                REG_SZ,
                data.as_ptr() as *const u8,
                (data.len() * 2) as u32,
            )
        };
        status == 0
    }

    /// Reads a string value under HKCU.
    pub fn get(key: &str, name: &str) -> Option<String> {
        let key = wide(key);
        let name = wide(name);
        let mut size: u32 = 0;
        // SAFETY: first call only asks for the size; second call writes at
        // most `size` bytes into a buffer of that size.
        unsafe {
            let status = RegGetValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                name.as_ptr(),
                RRF_RT_REG_SZ,
                null_mut(),
                null_mut(),
                &mut size,
            );
            if status != 0 || size == 0 {
                return None;
            }
            let mut buffer = vec![0u16; (size as usize).div_ceil(2)];
            let status = RegGetValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                name.as_ptr(),
                RRF_RT_REG_SZ,
                null_mut(),
                buffer.as_mut_ptr() as *mut u8,
                &mut size,
            );
            if status != 0 {
                return None;
            }
            let len = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
            Some(String::from_utf16_lossy(&buffer[..len]))
        }
    }

    /// Lets Explorer pick up the new associations without a sign-out.
    pub fn notify_associations_changed() {
        // SAFETY: documented call with no item pointers for this event.
        unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, null(), null()) }
    }
}

