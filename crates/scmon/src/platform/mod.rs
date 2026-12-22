//! Desktop integration: single instance, the window in the tray, autostart, the user's
//! environment, memory, updates. Win32 in `windows.rs`, Linux in `linux.rs`; other systems
//! get no-ops (they only have to build).

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::*;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::*;

#[cfg(not(any(windows, target_os = "linux")))]
mod none;
#[cfg(not(any(windows, target_os = "linux")))]
pub use none::*;

/// What the process uses: its working set and the CPU time it has had.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Usage {
    pub memory: u64,
    pub cpu_time: std::time::Duration,
}
