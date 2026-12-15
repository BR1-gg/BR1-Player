//! The few places where Windows and Linux differ: where settings and the
//! downloaded tools live, what the tools' files are called, and finding a
//! tool the system already has.
//!
//! | | Windows | Linux |
//! |---|---|---|
//! | settings | `%APPDATA%\BR1 Player` | `$XDG_CONFIG_HOME/BR1 Player` (`~/.config`) |
//! | tools | `%LOCALAPPDATA%\BR1 Player\bin` | `$XDG_DATA_HOME/BR1 Player/bin` (`~/.local/share`) |
//! | home | `%USERPROFILE%` | `$HOME` |
//! | yt-dlp | `yt-dlp.exe` | `yt-dlp` |

use std::path::{Path, PathBuf};

/// File name of a program: `name.exe` on Windows, `name` elsewhere.
pub fn exe(name: &str) -> String {
    if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    }
}

/// The user's home folder.
pub fn home() -> Option<PathBuf> {
    let key = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    std::env::var_os(key)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

/// Base folder for settings (the app adds `BR1 Player` itself).
pub fn config_base() -> Option<PathBuf> {
    if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from)
    } else {
        std::env::var_os("XDG_CONFIG_HOME")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .or_else(|| home().map(|home| home.join(".config")))
    }
}

/// Base folder for downloaded data such as the tools (the app adds
/// `BR1 Player` itself).
pub fn data_base() -> Option<PathBuf> {
    if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
    } else {
        std::env::var_os("XDG_DATA_HOME")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .or_else(|| home().map(|home| home.join(".local").join("share")))
    }
}

/// A program with this name on the system `PATH`, if there is one. On Linux
/// a yt-dlp, spotDL or ffmpeg installed with the package manager is used
/// as-is instead of downloading another copy.
pub fn on_path(name: &str) -> Option<PathBuf> {
    let file = exe(name);
    let dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|paths| std::env::split_paths(&paths).collect())
        .unwrap_or_default();
    dirs.into_iter()
        .map(|dir| dir.join(&file))
        .find(|path| is_program(path))
}

fn is_program(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        path.metadata()
            .map(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
            .unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        path.is_file()
    }
}

/// Marks a downloaded file as a program (Linux needs the executable bit;
/// Windows needs nothing).
pub fn make_executable(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(meta) = path.metadata() {
            let mut permissions = meta.permissions();
            permissions.set_mode(permissions.mode() | 0o755);
            let _ = std::fs::set_permissions(path, permissions);
        }
    }
    #[cfg(not(unix))]
    {
        let _ = path;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn program_names_follow_the_platform() {
        if cfg!(windows) {
            assert_eq!(exe("yt-dlp"), "yt-dlp.exe");
        } else {
            assert_eq!(exe("yt-dlp"), "yt-dlp");
        }
    }
}
