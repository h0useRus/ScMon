#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! The desktop app: everything is in the library (lib.rs), which Android shares.

#[cfg(not(target_os = "android"))]
fn main() -> eframe::Result {
    sccopilot::run()
}

/// Android starts the library (`android_main`); cargo still wants a `main` here.
#[cfg(target_os = "android")]
fn main() {}
