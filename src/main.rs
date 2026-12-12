#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! BR1 Player on Windows and Linux. The app itself (modules, window, event
//! loop) is in `runtime.rs`, which the Android library (`android.rs`) shares.

include!("runtime.rs");
