//! Desktop integration: single instance, the window in the tray, autostart, the user's
//! environment. Win32 in `windows.rs`; other systems get no-ops (ScMon targets Windows,
//! the rest only has to build for tests).

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::*;

#[cfg(not(windows))]
mod none;
#[cfg(not(windows))]
pub use none::*;
