//! Other systems (not Windows, not Linux): only keeps the crate building.

pub fn config_dir() -> Option<std::path::PathBuf> {
    std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".config").join("ScMon"))
}

pub struct InstanceEvent;

pub fn claim_instance() -> Option<InstanceEvent> {
    Some(InstanceEvent)
}

pub fn listen_instance(_event: InstanceEvent, _show: Box<dyn Fn() + Send>) {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Window;

pub fn main_window(_cc: &eframe::CreationContext<'_>) -> Option<Window> {
    None
}

pub fn hide_to_tray(_window: Window) {}

pub fn show_window(_window: Window) {}

pub fn in_tray(_window: Window) -> bool {
    false
}

pub fn tray_icon_size() -> u32 {
    16
}

pub fn set_autostart(_enabled: bool, _arg: &str) -> Result<(), String> {
    Err("autostart is not available on this system".into())
}

pub fn open(_target: &str) {}

pub fn lan_addresses() -> Vec<std::net::Ipv4Addr> {
    Vec::new()
}

pub fn system_language() -> &'static str {
    match std::env::var("LANG") {
        Ok(l) if l.starts_with("ru") => "ru",
        _ => "en",
    }
}

pub fn trim_memory() {}

pub fn usage() -> Option<super::Usage> {
    None
}

pub const EXE_NAME: &str = "scmon";

pub fn installed_copy(_exe_dir: &std::path::Path) -> bool {
    false
}

/// No release file for this system: it never updates.
pub fn update_asset(_installed: bool) -> Option<&'static str> {
    None
}

pub fn run_installer(_setup: &std::path::Path) -> Result<(), String> {
    Err("updates are not available on this system".into())
}

pub fn wait_for_process(_pid: u32, _timeout: std::time::Duration) {}

pub fn peer_exe(_client: std::net::SocketAddr, _server_port: u16) -> Option<std::path::PathBuf> {
    None
}

/// Sticks are read only on Windows so far.
pub fn sticks() -> Vec<crate::sticks::Stick> {
    Vec::new()
}

pub fn stick_axis(_id: u32, _axis: crate::sticks::Axis) -> Option<f32> {
    None
}

/// The overlay is only on Windows so far.
pub fn front_window() -> Option<(u32, super::Screen)> {
    None
}

pub fn window_seen(_pid: u32) -> Option<super::Seen> {
    None
}

pub fn raise_overlays(_pid: u32) -> bool {
    false
}

pub fn process_picture(_pid: u32) -> Option<super::Screen> {
    None
}

pub fn window_screen(_window: Window) -> Option<super::Screen> {
    None
}

/// Reading the screen is only on Windows so far, as the overlay.
pub fn capture(_area: super::Screen) -> Option<crate::scan::Picture> {
    None
}

pub fn plain_overlays() {}

pub struct HotkeyThread;

/// The combinations are written only for Windows so far.
pub fn win_key() -> bool {
    false
}

pub fn hotkey(_pressed: Box<dyn Fn() + Send>) -> Option<HotkeyThread> {
    None
}

impl HotkeyThread {
    pub fn set(&self, _key: Option<scmon_model::Hotkey>) {}

    pub fn refused(&self) -> bool {
        false
    }
}
