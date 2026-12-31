//! System bits: one running copy, local time, the UI language.

#[cfg(windows)]
pub fn claim_instance() -> bool {
    use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError};
    use windows::Win32::System::Threading::CreateMutexW;
    use windows::core::HSTRING;
    // Several record the promo picture at once (tools/promo).
    if cfg!(debug_assertions) && std::env::var_os("SCCOPILOT_FILM").is_some() {
        return true;
    }
    let name = HSTRING::from(if cfg!(debug_assertions) {
        "Local\\ScCoPilot.debug.instance"
    } else {
        "Local\\ScCoPilot.instance"
    });
    // SAFETY: plain kernel object call; the handle lives as long as the process.
    unsafe {
        let m = CreateMutexW(None, false, &name);
        m.is_err() || GetLastError() != ERROR_ALREADY_EXISTS
    }
}

/// Linux: an abstract Unix socket named after the user, held while the app runs (nothing is
/// left behind after a crash).
#[cfg(target_os = "linux")]
pub fn claim_instance() -> bool {
    use std::os::linux::net::SocketAddrExt;
    use std::os::unix::net::{SocketAddr, UnixListener};
    use std::sync::OnceLock;
    static HELD: OnceLock<UnixListener> = OnceLock::new();
    // SAFETY: getuid cannot fail.
    let uid = unsafe { libc::getuid() };
    let base = if cfg!(debug_assertions) {
        "ScCoPilot.debug"
    } else {
        "ScCoPilot"
    };
    let Ok(addr) = SocketAddr::from_abstract_name(format!("{base}.{uid}").as_bytes()) else {
        return true;
    };
    match UnixListener::bind_addr(&addr) {
        Ok(l) => {
            let _ = HELD.set(l);
            true
        }
        Err(e) => e.kind() != std::io::ErrorKind::AddrInUse,
    }
}

#[cfg(not(any(windows, target_os = "linux", target_os = "android")))]
pub fn claim_instance() -> bool {
    true
}

/// Local wall clock (hours, minutes, seconds).
#[cfg(windows)]
pub fn local_time() -> (u16, u16, u16) {
    // SAFETY: plain query.
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    (t.wHour, t.wMinute, t.wSecond)
}

#[cfg(any(target_os = "linux", target_os = "android"))]
pub fn local_time() -> (u16, u16, u16) {
    // SAFETY: localtime_r fills the struct it is given; time(NULL) takes no pointer.
    unsafe {
        let now = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        if libc::localtime_r(&now, &mut tm).is_null() {
            return (0, 0, 0);
        }
        (tm.tm_hour as u16, tm.tm_min as u16, tm.tm_sec as u16)
    }
}

#[cfg(not(any(windows, target_os = "linux", target_os = "android")))]
pub fn local_time() -> (u16, u16, u16) {
    let s = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    (
        ((s / 3600) % 24) as u16,
        ((s / 60) % 60) as u16,
        (s % 60) as u16,
    )
}

/// Unix seconds as seconds of the wall clock here, with the offset of that time (summer time).
#[cfg(windows)]
pub fn local_secs(utc: i64) -> i64 {
    use scmon_model::{civil_from_days, days_from_civil};
    use windows::Win32::Foundation::SYSTEMTIME;
    use windows::Win32::System::Time::SystemTimeToTzSpecificLocalTime;
    let (y, m, d) = civil_from_days(utc.div_euclid(86_400));
    let s = utc.rem_euclid(86_400);
    let from = SYSTEMTIME {
        wYear: y as u16,
        wMonth: m as u16,
        wDay: d as u16,
        wHour: (s / 3600) as u16,
        wMinute: (s % 3600 / 60) as u16,
        wSecond: (s % 60) as u16,
        ..Default::default()
    };
    let mut t = SYSTEMTIME::default();
    // SAFETY: both structs live here.
    if unsafe { SystemTimeToTzSpecificLocalTime(None, &from, &mut t) }.is_err() {
        return utc;
    }
    let days = days_from_civil(i64::from(t.wYear), u32::from(t.wMonth), u32::from(t.wDay));
    days * 86_400 + i64::from(t.wHour) * 3600 + i64::from(t.wMinute) * 60 + i64::from(t.wSecond)
}

#[cfg(any(target_os = "linux", target_os = "android"))]
pub fn local_secs(utc: i64) -> i64 {
    let at = utc as libc::time_t;
    // SAFETY: localtime_r fills the struct it is given.
    unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        if libc::localtime_r(&at, &mut tm).is_null() {
            return utc;
        }
        utc + tm.tm_gmtoff as i64
    }
}

#[cfg(not(any(windows, target_os = "linux", target_os = "android")))]
pub fn local_secs(utc: i64) -> i64 {
    utc
}

#[cfg(windows)]
pub fn system_language() -> &'static str {
    // SAFETY: plain query.
    let lang = unsafe { windows::Win32::Globalization::GetUserDefaultUILanguage() };
    if lang & 0x3ff == 0x19 { "ru" } else { "en" }
}

#[cfg(target_os = "android")]
pub fn system_language() -> &'static str {
    match crate::android::language() {
        Some(l) if l.eq_ignore_ascii_case("ru") => "ru",
        _ => "en",
    }
}

/// A phone: too small for the 4:3 panels, its screens fill the wide display instead.
pub fn phone() -> bool {
    #[cfg(target_os = "android")]
    return crate::android::phone();
    #[cfg(not(target_os = "android"))]
    false
}

/// How this device calls itself when it asks ScMon for access; `None` on a computer.
#[cfg(target_os = "android")]
pub fn device() -> Option<String> {
    Some(crate::android::device().unwrap_or_else(|| "Android".into()))
}

#[cfg(not(target_os = "android"))]
pub fn device() -> Option<String> {
    None
}

#[cfg(not(any(windows, target_os = "android")))]
pub fn system_language() -> &'static str {
    let lang = ["LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .filter_map(|k| std::env::var(k).ok())
        .find(|v| !v.is_empty())
        .unwrap_or_default();
    if lang.starts_with("ru") { "ru" } else { "en" }
}

/// The window of ours with this title without the thin border and the rounded corners Windows 11
/// draws around every window (`on`), or with them again. Returns whether the window was found.
#[cfg(windows)]
pub fn borderless(title: &str, on: bool) -> bool {
    use windows::Win32::Graphics::Dwm::{
        DWMWA_BORDER_COLOR, DWMWA_WINDOW_CORNER_PREFERENCE, DwmSetWindowAttribute,
    };
    use windows::Win32::UI::WindowsAndMessaging::FindWindowW;
    use windows::core::PCWSTR;
    let wide: Vec<u16> = title.encode_utf16().chain(Some(0)).collect();
    let Ok(hwnd) = (unsafe { FindWindowW(PCWSTR::null(), PCWSTR(wide.as_ptr())) }) else {
        return false;
    };
    // DWMWA_COLOR_NONE / DWMWA_COLOR_DEFAULT; DWMWCP_DONOTROUND / DWMWCP_DEFAULT.
    let color: u32 = if on { 0xFFFF_FFFE } else { 0xFFFF_FFFF };
    let corners: u32 = if on { 1 } else { 0 };
    // Fails harmlessly before Windows 11.
    unsafe {
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_BORDER_COLOR, (&color as *const u32).cast(), 4);
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&corners as *const u32).cast(),
            4,
        );
    }
    true
}

#[cfg(not(windows))]
pub fn borderless(_title: &str, _on: bool) -> bool {
    true
}

/// The window of ours with this title does not become the active one when it is clicked or
/// tapped (`on`), so the game keeps the keyboard; or it does again.
#[cfg(windows)]
pub fn passive(title: &str, on: bool) {
    use windows::Win32::UI::WindowsAndMessaging::{
        FindWindowW, GWL_EXSTYLE, GetWindowLongPtrW, SetWindowLongPtrW, WS_EX_APPWINDOW,
        WS_EX_NOACTIVATE,
    };
    use windows::core::PCWSTR;
    let wide: Vec<u16> = title.encode_utf16().chain(Some(0)).collect();
    // SAFETY: the title lives here; the window is found by it and only its style changed.
    unsafe {
        let Ok(hwnd) = FindWindowW(PCWSTR::null(), PCWSTR(wide.as_ptr())) else {
            return;
        };
        let old = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        // Such a window would leave the taskbar without the second style.
        let bits = (WS_EX_NOACTIVATE | WS_EX_APPWINDOW).0 as isize;
        let new = if on {
            old | bits
        } else {
            old & !(WS_EX_NOACTIVATE.0 as isize)
        };
        if new != old {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, new);
        }
    }
}

#[cfg(not(windows))]
pub fn passive(_title: &str, _on: bool) {}

/// The window of ours with this title to this place (x, y, width, height in pixels), if it is
/// not there.
#[cfg(windows)]
pub fn place(title: &str, at: [f32; 4]) {
    use windows::Win32::Foundation::RECT;
    use windows::Win32::UI::WindowsAndMessaging::{
        FindWindowW, GetWindowRect, IsIconic, SWP_NOACTIVATE, SWP_NOZORDER, SetWindowPos,
    };
    use windows::core::PCWSTR;
    let wide: Vec<u16> = title.encode_utf16().chain(Some(0)).collect();
    let [x, y, w, h] = at.map(|v| v as i32);
    // SAFETY: the title lives here; the window is found by it.
    unsafe {
        let Ok(hwnd) = FindWindowW(PCWSTR::null(), PCWSTR(wide.as_ptr())) else {
            return;
        };
        let mut r = RECT::default();
        let known = GetWindowRect(hwnd, &mut r).is_ok();
        let there = [r.left, r.top, r.right - r.left, r.bottom - r.top] == [x, y, w, h];
        if !known || there || IsIconic(hwnd).as_bool() {
            return;
        }
        // Twice: on the way to a display of another scale the window is resized by it.
        for _ in 0..2 {
            let _ = SetWindowPos(hwnd, None, x, y, w, h, SWP_NOACTIVATE | SWP_NOZORDER);
        }
    }
}

#[cfg(not(windows))]
pub fn place(_title: &str, _at: [f32; 4]) {}

/// Whether our window with this title is what lies at this place (pixels), with no other over it.
#[cfg(windows)]
pub fn lies_at(title: &str, x: f32, y: f32) -> bool {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::UI::WindowsAndMessaging::{
        FindWindowW, GA_ROOT, GetAncestor, WindowFromPoint,
    };
    use windows::core::PCWSTR;
    let wide: Vec<u16> = title.encode_utf16().chain(Some(0)).collect();
    let at = POINT {
        x: x as i32,
        y: y as i32,
    };
    // SAFETY: the title lives here; the window handles are only compared.
    unsafe {
        FindWindowW(PCWSTR::null(), PCWSTR(wide.as_ptr()))
            .is_ok_and(|own| GetAncestor(WindowFromPoint(at), GA_ROOT) == own)
    }
}

#[cfg(not(windows))]
pub fn lies_at(_title: &str, _x: f32, _y: f32) -> bool {
    true
}

/// Whether [keep_screen_on] does something here (Android keeps the screen on by itself).
pub const KEEPS_SCREEN_ON: bool = cfg!(windows);

/// No screen saver and no display switched off (`on`), until told otherwise or the app ends.
/// Windows knows that only for all displays together, so our windows are marked too: Monitor
/// Gobloon, which lets single displays sleep, finds by the mark the ones in use. `changed`: not
/// said before; the windows are marked each time, there may be new ones. From the thread of the
/// windows.
#[cfg(windows)]
pub fn keep_screen_on(on: bool, changed: bool) {
    use windows::Win32::Foundation::{HANDLE, HWND, LPARAM};
    use windows::Win32::System::Power::{
        ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED, SetThreadExecutionState,
    };
    use windows::Win32::System::Threading::GetCurrentThreadId;
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumThreadWindows, GetWindowTextLengthW, IsWindowVisible, RemovePropW, SetPropW,
    };
    use windows::core::{BOOL, PCWSTR, w};
    const MARK: PCWSTR = w!("Gobloon.KeepScreenOn");
    unsafe extern "system" fn each(hwnd: HWND, on: LPARAM) -> BOOL {
        // SAFETY: a window of this thread; the mark is a number, no handle.
        unsafe {
            if on.0 == 0 {
                let _ = RemovePropW(hwnd, MARK);
            } else if IsWindowVisible(hwnd).as_bool() && GetWindowTextLengthW(hwnd) > 0 {
                let _ = SetPropW(hwnd, MARK, Some(HANDLE(1 as _)));
            }
        }
        true.into()
    }
    // SAFETY: plain calls; the state belongs to this thread and ends with it.
    unsafe {
        if changed {
            let keep = ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED;
            SetThreadExecutionState(if on {
                ES_CONTINUOUS | keep
            } else {
                ES_CONTINUOUS
            });
        }
        let _ = EnumThreadWindows(GetCurrentThreadId(), Some(each), LPARAM(on as isize));
    }
}

#[cfg(not(windows))]
pub fn keep_screen_on(_on: bool, _changed: bool) {}

/// A display.
pub struct Monitor {
    /// x, y, width, height in pixels, as it lies on the desktop.
    pub rect: [f32; 4],
    /// Its scale (1.0 = 100 %).
    pub scale: f32,
}

/// The displays; empty where they are not known.
#[cfg(windows)]
pub fn monitors() -> Vec<Monitor> {
    use windows::Win32::Foundation::{LPARAM, RECT};
    use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, HDC, HMONITOR};
    use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
    use windows::core::BOOL;
    unsafe extern "system" fn each(m: HMONITOR, _: HDC, r: *mut RECT, to: LPARAM) -> BOOL {
        // SAFETY: Windows gives a valid rectangle, `to` is the vector below for the whole call.
        let (r, to) = unsafe { (&*r, &mut *(to.0 as *mut Vec<Monitor>)) };
        let (mut dpi, mut same) = (96, 96);
        // SAFETY: both numbers live here; they stay as they are when it fails.
        let _ = unsafe { GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut dpi, &mut same) };
        to.push(Monitor {
            rect: [r.left, r.top, r.right - r.left, r.bottom - r.top].map(|v| v as f32),
            scale: dpi as f32 / 96.0,
        });
        true.into()
    }
    let mut list: Vec<Monitor> = Vec::new();
    // SAFETY: the vector outlives the call.
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(each), LPARAM(&raw mut list as isize));
    }
    list
}

#[cfg(not(windows))]
pub fn monitors() -> Vec<Monitor> {
    Vec::new()
}

#[cfg(target_os = "android")]
pub use crate::android::Player;

/// Says the messages, where it can.
#[cfg(not(target_os = "android"))]
pub use sc_voice::Player;

/// Whether [Player] makes sound here.
pub const SOUND: bool = sc_voice::SOUND || crate::MOBILE;

/// ScMon next to ScCoPilot, if installed.
pub fn scmon_exe() -> Option<std::path::PathBuf> {
    let dir = std::env::current_exe().ok()?.parent()?.to_path_buf();
    let exe = dir.join(if cfg!(windows) { "ScMon.exe" } else { "ScMon" });
    exe.is_file().then_some(exe)
}
