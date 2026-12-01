//! Win32: single instance (named mutex + event), the main window in the tray, autostart (the
//! registry's Run key), and the user environment variable that turns on telemetry in 4.10.

use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HWND};
use windows::Win32::System::Threading::{
    CreateEventW, CreateMutexW, EVENT_MODIFY_STATE, INFINITE, OpenEventW, SetEvent,
    WaitForSingleObject,
};
use windows::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow};
use windows::core::{HSTRING, w};

// ------------------------------------------------------------------ single instance

/// Debug builds get their own names, so a development build runs next to an installed one.
const BASE: &str = if cfg!(debug_assertions) {
    "Local\\ScMon.debug"
} else {
    "Local\\ScMon"
};

pub struct InstanceEvent(HANDLE);
// SAFETY: a kernel event handle may be used from any thread.
unsafe impl Send for InstanceEvent {}

impl InstanceEvent {
    fn handle(&self) -> HANDLE {
        self.0
    }
}

/// `Some` for the first running copy; `None` when another copy runs (it was woken).
pub fn claim_instance() -> Option<InstanceEvent> {
    let mutex_name = HSTRING::from(format!("{BASE}.instance"));
    let event_name = HSTRING::from(format!("{BASE}.show"));
    // SAFETY: plain kernel object calls; the handles live as long as the process.
    unsafe {
        let mutex = CreateMutexW(None, false, &mutex_name);
        let running = GetLastError() == ERROR_ALREADY_EXISTS;
        if mutex.is_err() || !running {
            let event = CreateEventW(None, false, false, &event_name).ok()?;
            return Some(InstanceEvent(event));
        }
        if let Ok(event) = OpenEventW(EVENT_MODIFY_STATE, false, &event_name) {
            let _ = AllowSetForegroundWindow(ASFW_ANY);
            let _ = SetEvent(event);
        }
        None
    }
}

/// Calls `show` whenever a later start signals the event.
pub fn listen_instance(event: InstanceEvent, show: Box<dyn Fn() + Send>) {
    let spawned = std::thread::Builder::new()
        .name("scmon-instance".into())
        .spawn(move || {
            loop {
                // SAFETY: the handle stays open for the life of the process.
                let r = unsafe { WaitForSingleObject(event.handle(), INFINITE) };
                if r.0 != 0 {
                    return;
                }
                show();
            }
        });
    if let Err(e) = spawned {
        log::error!("single instance listener: {e}");
    }
}

// ------------------------------------------------------------------ main window

/// The main window's native handle; plain data, so tray callbacks and threads can hold it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Window(isize);

impl Window {
    fn hwnd(self) -> HWND {
        HWND(self.0 as *mut _)
    }
}

pub fn main_window(cc: &eframe::CreationContext<'_>) -> Option<Window> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match cc.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(Window(h.hwnd.get())),
        _ => None,
    }
}

/// Puts the window into the tray: a transparent, click-through tool window (off the taskbar
/// and Alt+Tab). Not SW_HIDE: Windows does not paint hidden windows, so eframe would stop
/// running frames (the same approach as JoystickGobloon).
pub fn hide_to_tray(window: Window) {
    use windows::Win32::UI::WindowsAndMessaging::{SW_HIDE, SW_SHOWNOACTIVATE, ShowWindowAsync};
    let hwnd = window.hwnd();
    set_tray_style(hwnd, true);
    // SAFETY: the app's own top-level window; async calls only post requests.
    unsafe {
        let _ = ShowWindowAsync(hwnd, SW_HIDE);
        let _ = ShowWindowAsync(hwnd, SW_SHOWNOACTIVATE);
    }
}

/// Shows the window again and brings it to the front.
pub fn show_window(window: Window) {
    use windows::Win32::UI::WindowsAndMessaging::{
        IsIconic, SW_HIDE, SW_RESTORE, SW_SHOW, SetForegroundWindow, ShowWindowAsync,
    };
    let hwnd = window.hwnd();
    let from_tray = in_tray(window);
    set_tray_style(hwnd, false);
    // SAFETY: the app's own top-level window.
    unsafe {
        if from_tray {
            let _ = ShowWindowAsync(hwnd, SW_HIDE);
        }
        let _ = ShowWindowAsync(hwnd, SW_SHOW);
        if from_tray || IsIconic(hwnd).as_bool() {
            let _ = ShowWindowAsync(hwnd, SW_RESTORE);
        }
        let _ = SetForegroundWindow(hwnd);
    }
}

pub fn in_tray(window: Window) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{
        GWL_EXSTYLE, GetWindowLongPtrW, WS_EX_TOOLWINDOW,
    };
    // SAFETY: reading the style of the app's own window.
    let style = unsafe { GetWindowLongPtrW(window.hwnd(), GWL_EXSTYLE) };
    style & WS_EX_TOOLWINDOW.0 as isize != 0
}

fn set_tray_style(hwnd: HWND, on: bool) {
    use windows::Win32::Foundation::COLORREF;
    use windows::Win32::UI::WindowsAndMessaging::{
        GWL_EXSTYLE, GetWindowLongPtrW, LWA_ALPHA, SetLayeredWindowAttributes, SetWindowLongPtrW,
        WS_EX_APPWINDOW, WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
    };
    let tray = (WS_EX_TOOLWINDOW.0 | WS_EX_LAYERED.0 | WS_EX_TRANSPARENT.0) as isize;
    // SAFETY: changing the extended style of the app's own window.
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        if on {
            SetWindowLongPtrW(
                hwnd,
                GWL_EXSTYLE,
                (style | tray) & !(WS_EX_APPWINDOW.0 as isize),
            );
            let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 0, LWA_ALPHA);
        } else {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, style & !tray);
        }
    }
}

/// Small icon size: 16 px at 100 % scaling, 20 at 125 %, ...
pub fn tray_icon_size() -> u32 {
    use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSMICON};
    // SAFETY: a plain metrics query.
    unsafe { GetSystemMetrics(SM_CXSMICON) }.max(16) as u32
}

// ------------------------------------------------------------------ registry

const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";

fn set_value(key: &str, name: &str, value: Option<&str>) -> Result<(), String> {
    use windows::Win32::System::Registry::{
        HKEY_CURRENT_USER, REG_SZ, RegDeleteKeyValueW, RegSetKeyValueW,
    };
    let (k, n) = (HSTRING::from(key), HSTRING::from(name));
    // SAFETY: plain registry calls with valid, NUL-terminated strings.
    let status = unsafe {
        match value {
            Some(v) => {
                let data: Vec<u16> = v.encode_utf16().chain([0]).collect();
                RegSetKeyValueW(
                    HKEY_CURRENT_USER,
                    &k,
                    &n,
                    REG_SZ.0,
                    Some(data.as_ptr().cast()),
                    (data.len() * 2) as u32,
                )
            }
            None => RegDeleteKeyValueW(HKEY_CURRENT_USER, &k, &n),
        }
    };
    // Deleting a value that is not there is fine.
    if status.is_ok() || (value.is_none() && status.0 == 2) {
        Ok(())
    } else {
        Err(format!("registry error {}", status.0))
    }
}

fn get_value(key: &str, name: &str) -> Option<String> {
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegGetValueW};
    let (k, n) = (HSTRING::from(key), HSTRING::from(name));
    let mut buf = [0u16; 512];
    let mut size = (buf.len() * 2) as u32;
    // SAFETY: reads at most `size` bytes into `buf`.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            &k,
            &n,
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&raw mut size),
        )
    };
    if status.is_err() {
        return None;
    }
    let len = (size as usize / 2).saturating_sub(1);
    Some(String::from_utf16_lossy(&buf[..len.min(buf.len())]))
}

/// Starts ScMon with `arg` at logon, or stops doing so.
pub fn set_autostart(enabled: bool, arg: &str) -> Result<(), String> {
    let command = match enabled {
        true => {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            Some(format!("\"{}\" {arg}", exe.display()))
        }
        false => None,
    };
    set_value(RUN_KEY, "ScMon", command.as_deref())
}

/// The 4.10 switch: the user environment variable the RSI Launcher passes on to the game.
pub const TELEMETRY_ENV: &str = "GRPC_CLIENT_SERVER_ENABLED";

/// Whether `GRPC_CLIENT_SERVER_ENABLED=true` is set for the user.
pub fn telemetry_env_set() -> bool {
    get_value("Environment", TELEMETRY_ENV)
        .or_else(|| std::env::var(TELEMETRY_ENV).ok())
        .is_some_and(|v| v.eq_ignore_ascii_case("true") || v == "1")
}

/// Sets the variable for the user (like `setx`) and tells running programs; the RSI Launcher
/// must be restarted to pick it up.
pub fn set_telemetry_env() -> Result<(), String> {
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{
        HWND_BROADCAST, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_SETTINGCHANGE,
    };
    set_value("Environment", TELEMETRY_ENV, Some("true"))?;
    // SAFETY: broadcast with a static string; the result is not needed.
    unsafe {
        let _ = SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SETTINGCHANGE,
            WPARAM(0),
            LPARAM(w!("Environment").as_ptr() as isize),
            SMTO_ABORTIFHUNG,
            2000,
            None,
        );
    }
    Ok(())
}

/// Opens a file or URL with its default program.
pub fn open(target: &str) {
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let t = HSTRING::from(target);
    // SAFETY: plain shell call with valid strings.
    unsafe {
        ShellExecuteW(None, w!("open"), &t, None, None, SW_SHOWNORMAL);
    }
}

/// The UI language of Windows as a code ScMon has (`ru`, else `en`).
pub fn system_language() -> &'static str {
    // SAFETY: plain query.
    let lang = unsafe { windows::Win32::Globalization::GetUserDefaultUILanguage() };
    // Primary language id 0x19: Russian.
    if lang & 0x3ff == 0x19 { "ru" } else { "en" }
}
