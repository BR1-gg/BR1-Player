//! BR1 Player on Android: the library the APK's NativeActivity loads. It
//! is the same app as on Windows and Linux (`runtime.rs`); `android_main`
//! there starts it. On every other platform this library is empty.

#![cfg(target_os = "android")]
// Desktop-only parts (tray, file dialogs, Windows registration) are unused here.
#![allow(dead_code)]

include!("runtime.rs");
