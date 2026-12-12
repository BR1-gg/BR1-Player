//! File and folder pickers. On Windows and Linux this is `rfd` (the system
//! dialogs). Android has no such dialogs for a native app: pickers there go
//! through the system's document picker, which hands back content URIs
//! rather than paths, so for now they return nothing and the phone uses its
//! Music folder as the library (see `platform::home`).

use std::path::PathBuf;

#[cfg(not(target_os = "android"))]
pub struct FileDialog(rfd::FileDialog);

#[cfg(not(target_os = "android"))]
impl FileDialog {
    pub fn new() -> Self {
        Self(rfd::FileDialog::new())
    }

    pub fn add_filter(self, name: &str, extensions: &[impl ToString]) -> Self {
        Self(self.0.add_filter(name, extensions))
    }

    pub fn set_title(self, title: &str) -> Self {
        Self(self.0.set_title(title))
    }

    pub fn pick_file(self) -> Option<PathBuf> {
        self.0.pick_file()
    }

    pub fn pick_files(self) -> Option<Vec<PathBuf>> {
        self.0.pick_files()
    }

    pub fn pick_folder(self) -> Option<PathBuf> {
        self.0.pick_folder()
    }
}

#[cfg(target_os = "android")]
pub struct FileDialog;

#[cfg(target_os = "android")]
impl FileDialog {
    pub fn new() -> Self {
        Self
    }

    pub fn add_filter(self, _name: &str, _extensions: &[impl ToString]) -> Self {
        self
    }

    pub fn set_title(self, _title: &str) -> Self {
        self
    }

    pub fn pick_file(self) -> Option<PathBuf> {
        None
    }

    pub fn pick_files(self) -> Option<Vec<PathBuf>> {
        None
    }

    pub fn pick_folder(self) -> Option<PathBuf> {
        None
    }
}
