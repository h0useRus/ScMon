//! Other systems: ScMon targets Windows; this only keeps the crate building for tests.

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
    Err("autostart is only available on Windows".into())
}

pub const TELEMETRY_ENV: &str = "GRPC_CLIENT_SERVER_ENABLED";

pub fn telemetry_env_set() -> bool {
    std::env::var(TELEMETRY_ENV).is_ok_and(|v| v.eq_ignore_ascii_case("true") || v == "1")
}

pub fn set_telemetry_env() -> Result<(), String> {
    Err("only available on Windows".into())
}

pub fn open(_target: &str) {}

pub fn system_language() -> &'static str {
    match std::env::var("LANG") {
        Ok(l) if l.starts_with("ru") => "ru",
        _ => "en",
    }
}
