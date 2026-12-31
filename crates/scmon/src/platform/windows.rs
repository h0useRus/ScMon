//! Win32: single instance (named mutex + event), the main window in the tray, autostart (the
//! registry's Run key).

use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HWND};
use windows::Win32::System::Threading::{
    CreateEventW, CreateMutexW, EVENT_MODIFY_STATE, INFINITE, OpenEventW, SetEvent,
    WaitForSingleObject,
};
use windows::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow};
use windows::core::{HSTRING, w};

/// Where the settings and the log go: `%APPDATA%\ScMon`.
pub fn config_dir() -> Option<std::path::PathBuf> {
    std::env::var_os("APPDATA").map(|a| std::path::PathBuf::from(a).join("ScMon"))
}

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

// ------------------------------------------------------------------- overlay

fn screen_of(hwnd: HWND) -> Option<super::Screen> {
    use windows::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
    };
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: plain queries; `info` is a valid structure with its size set.
    let ok =
        unsafe { GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut info) };
    let r = info.rcMonitor;
    ok.as_bool().then_some(super::Screen {
        x: r.left,
        y: r.top,
        width: r.right - r.left,
        height: r.bottom - r.top,
    })
}

/// A window without its frame: all of the screen for a borderless one.
fn inside_of(hwnd: HWND) -> Option<super::Screen> {
    use windows::Win32::Foundation::{POINT, RECT};
    use windows::Win32::Graphics::Gdi::ClientToScreen;
    use windows::Win32::UI::WindowsAndMessaging::GetClientRect;
    let (mut r, mut at) = (RECT::default(), POINT::default());
    // SAFETY: plain queries into the two structures; a window that is gone by now fails.
    let ok =
        unsafe { GetClientRect(hwnd, &mut r).is_ok() && ClientToScreen(hwnd, &mut at).as_bool() };
    (ok && r.right > 0 && r.bottom > 0).then_some(super::Screen {
        x: at.x,
        y: at.y,
        width: r.right,
        height: r.bottom,
    })
}

/// The program whose window has the focus, and where that window's inside is.
pub fn front_window() -> Option<(u32, super::Screen)> {
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
    let mut pid = 0;
    // SAFETY: plain queries; a window that is gone by now gives pid 0.
    let hwnd = unsafe {
        let hwnd = GetForegroundWindow();
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        hwnd
    };
    (pid != 0).then(|| Some((pid, inside_of(hwnd)?)))?
}

/// The program's window, when it is to be seen: in front, or with no other window over a part of
/// it that matters (another one, on the next display, has the focus).
pub fn window_seen(pid: u32) -> Option<super::Seen> {
    if let Some((front, picture)) = front_window()
        && front == pid
    {
        return Some(super::Seen {
            picture,
            in_front: true,
        });
    }
    let hwnd = largest_window(pid)?;
    // On another virtual desktop.
    if cloaked(hwnd) {
        return None;
    }
    let picture = inside_of(hwnd)?;
    let above = windows_above(hwnd);
    let free = !above.iter().any(|(_, r)| picture.covered_by(r));
    free.then_some(super::Seen {
        picture,
        in_front: false,
    })
}

/// The overlay's windows over the program's, where they are not (any more): Windows may take a
/// window off the ones on top. Returns whether one was not.
pub fn raise_overlays(pid: u32) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{
        GWL_EXSTYLE, GetWindowLongPtrW, HWND_TOPMOST, SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE,
        SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSIZE, SetWindowPos, WS_EX_TOPMOST,
    };
    let mut raised = false;
    for (hwnd, _) in own_overlays() {
        // SAFETY: a query of our own window.
        let style = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) } as u32;
        let on_top = style & WS_EX_TOPMOST.0 != 0;
        if on_top && !windows_above(hwnd).iter().any(|(p, _)| *p == pid) {
            continue;
        }
        raised = true;
        // SAFETY: our own window; neither its place nor the focus changes.
        let _ = unsafe {
            SetWindowPos(
                hwnd,
                Some(HWND_TOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_ASYNCWINDOWPOS,
            )
        };
    }
    raised
}

/// Hidden by Windows, though it counts as visible: on another virtual desktop, or a store app in
/// the background.
fn cloaked(hwnd: HWND) -> bool {
    use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
    let mut how = 0u32;
    // SAFETY: a query into a u32 of the size given.
    let _ = unsafe { DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, (&raw mut how).cast(), 4) };
    how != 0
}

/// Whether it is one of the overlay's windows.
fn is_overlay(hwnd: HWND) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{
        GetWindowThreadProcessId, InternalGetWindowText,
    };
    let (mut pid, mut title) = (0, [0u16; 32]);
    // SAFETY: queries. Asked from the scan's thread too: this one never waits for the window's.
    let n = unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid != std::process::id() {
            return false;
        }
        InternalGetWindowText(hwnd, &mut title).max(0) as usize
    };
    String::from_utf16_lossy(&title[..n]) == super::OVERLAY_TITLE
}

/// The windows to be seen over this one, with their programs: not the overlay's, none a click
/// goes through (other overlays).
fn windows_above(hwnd: HWND) -> Vec<(u32, super::Screen)> {
    use windows::Win32::Foundation::RECT;
    use windows::Win32::UI::WindowsAndMessaging::{
        GW_HWNDPREV, GWL_EXSTYLE, GetWindow, GetWindowLongPtrW, GetWindowRect,
        GetWindowThreadProcessId, IsIconic, IsWindowVisible, WS_EX_TRANSPARENT,
    };
    let mut found = Vec::new();
    let mut at = hwnd;
    // The order may change meanwhile: never without an end.
    for _ in 0..2000 {
        // SAFETY: queries; a window that is gone by now ends the walk.
        unsafe {
            let Ok(above) = GetWindow(at, GW_HWNDPREV) else {
                break;
            };
            at = above;
            if !IsWindowVisible(at).as_bool() || IsIconic(at).as_bool() {
                continue;
            }
            let style = GetWindowLongPtrW(at, GWL_EXSTYLE) as u32;
            let (mut pid, mut r) = (0, RECT::default());
            GetWindowThreadProcessId(at, Some(&mut pid));
            if !cloaked(at)
                && style & WS_EX_TRANSPARENT.0 == 0
                && !is_overlay(at)
                && GetWindowRect(at, &mut r).is_ok()
            {
                let area = super::Screen {
                    x: r.left,
                    y: r.top,
                    width: r.right - r.left,
                    height: r.bottom - r.top,
                };
                found.push((pid, area));
            }
        }
    }
    found
}

/// The picture in `area` of the desktop, without what this program itself shows on top there.
pub fn capture(area: super::Screen) -> Option<crate::scan::Picture> {
    use windows::Win32::Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CreateCompatibleDC, CreateDIBSection,
        DIB_RGB_COLORS, DeleteDC, DeleteObject, GdiFlush, GetDC, ReleaseDC, SRCCOPY, SelectObject,
    };
    let (width, height) = (area.width, area.height);
    if width <= 0 || height <= 0 {
        return None;
    }
    let size = width as usize * height as usize;
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            // Negative: the first row is the top one.
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    // SAFETY: everything made here is freed here, in the opposite order; `bits` points to
    // `size` pixels of 4 bytes as long as `bitmap` lives, and GDI is done with them after
    // GdiFlush.
    let bgrx = unsafe {
        let screen = GetDC(None);
        if screen.is_invalid() {
            return None;
        }
        let memory = CreateCompatibleDC(Some(screen));
        let mut bits = std::ptr::null_mut();
        let bitmap = CreateDIBSection(Some(memory), &info, DIB_RGB_COLORS, &mut bits, None, 0);
        let mut pixels = None;
        if let Ok(bitmap) = bitmap {
            let before = SelectObject(memory, bitmap.into());
            let copied = BitBlt(
                memory,
                0,
                0,
                width,
                height,
                Some(screen),
                area.x,
                area.y,
                SRCCOPY,
            );
            let _ = GdiFlush();
            if copied.is_ok() && !bits.is_null() {
                pixels = Some(std::slice::from_raw_parts(bits.cast::<[u8; 4]>(), size).to_vec());
            }
            SelectObject(memory, before);
            let _ = DeleteObject(bitmap.into());
        }
        let _ = DeleteDC(memory);
        ReleaseDC(None, screen);
        pixels
    };
    let mut bgrx = bgrx?;
    for (_, r) in own_overlays() {
        let across = |v: i32| (v - area.x).clamp(0, width) as usize;
        let down = |v: i32| (v - area.y).clamp(0, height) as usize;
        for y in down(r.top)..down(r.bottom) {
            let row = y * width as usize;
            bgrx[row + across(r.left)..row + across(r.right)].fill([0; 4]);
        }
    }
    let channel = |c: usize| bgrx.iter().map(|p| p[c]).collect();
    Some(crate::scan::Picture {
        width: width as usize,
        height: height as usize,
        red: channel(2),
        green: channel(1),
        blue: channel(0),
    })
}

/// The overlay's windows and where they are, whether or not they are on top now.
fn own_overlays() -> Vec<(HWND, windows::Win32::Foundation::RECT)> {
    use windows::Win32::Foundation::{LPARAM, RECT, TRUE};
    use windows::Win32::UI::WindowsAndMessaging::{EnumWindows, GetWindowRect, IsWindowVisible};
    unsafe extern "system" fn look(hwnd: HWND, found: LPARAM) -> windows::core::BOOL {
        // SAFETY: `found` is the vector below, alive during EnumWindows and used by nothing
        // else meanwhile; the rest are queries.
        unsafe {
            let mut r = RECT::default();
            if IsWindowVisible(hwnd).as_bool()
                && is_overlay(hwnd)
                && GetWindowRect(hwnd, &mut r).is_ok()
            {
                (*(found.0 as *mut Vec<(HWND, RECT)>)).push((hwnd, r));
            }
        }
        TRUE
    }
    let mut found: Vec<(HWND, RECT)> = Vec::new();
    // SAFETY: the callback only runs during this call, with the pointer to `found`.
    let _ = unsafe { EnumWindows(Some(look), LPARAM(&raw mut found as isize)) };
    found
}

/// Takes away what Windows draws around the overlay's windows: winit asks for a shadow for every
/// window without a title bar, with which come a thin frame, round corners and a dark line on
/// top. A window cut to a shape of its own gets none of it; without its first row the line is
/// gone too. To be done again when the size changes.
pub fn plain_overlays() {
    use windows::Win32::Graphics::Dwm::{
        DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND,
        DwmSetWindowAttribute,
    };
    use windows::Win32::Graphics::Gdi::{CreateRectRgn, DeleteObject, SetWindowRgn};
    for (hwnd, r) in own_overlays() {
        for (what, value) in [
            (DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND.0 as u32),
            (DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE),
        ] {
            // SAFETY: both attributes are 4 bytes, read during the call. Windows 10 does not
            // know them and refuses.
            let _ = unsafe { DwmSetWindowAttribute(hwnd, what, (&raw const value).cast(), 4) };
        }
        // SAFETY: the region belongs to the window once it is taken, else it is freed here.
        unsafe {
            let shape = CreateRectRgn(0, 1, r.right - r.left, r.bottom - r.top);
            if SetWindowRgn(hwnd, Some(shape), true) == 0 {
                let _ = DeleteObject(shape.into());
            }
        }
    }
}

/// The inside of the process's window (its largest visible one).
pub fn process_picture(pid: u32) -> Option<super::Screen> {
    inside_of(largest_window(pid)?)
}

fn largest_window(pid: u32) -> Option<HWND> {
    use windows::Win32::Foundation::{LPARAM, RECT, TRUE};
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowRect, GetWindowThreadProcessId, IsIconic, IsWindowVisible,
    };
    struct Search {
        pid: u32,
        best: Option<(i64, HWND)>,
    }
    unsafe extern "system" fn look(hwnd: HWND, search: LPARAM) -> windows::core::BOOL {
        // SAFETY: `search` is the `Search` below, alive during EnumWindows and used by nothing
        // else meanwhile; the rest are queries.
        unsafe {
            let search = &mut *(search.0 as *mut Search);
            let (mut pid, mut r) = (0, RECT::default());
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if pid == search.pid
                && IsWindowVisible(hwnd).as_bool()
                && !IsIconic(hwnd).as_bool()
                && GetWindowRect(hwnd, &mut r).is_ok()
            {
                let area = i64::from(r.right - r.left) * i64::from(r.bottom - r.top);
                if search.best.is_none_or(|(a, _)| area > a) {
                    search.best = Some((area, hwnd));
                }
            }
        }
        TRUE
    }
    let mut search = Search { pid, best: None };
    // SAFETY: the callback only runs during this call, with the pointer to `search`.
    let _ = unsafe { EnumWindows(Some(look), LPARAM(&raw mut search as isize)) };
    Some(search.best?.1)
}

pub fn window_screen(window: Window) -> Option<super::Screen> {
    screen_of(window.hwnd())
}

/// A system-wide key combination, on a thread of its own: Windows tells it when the keys are
/// pressed (`RegisterHotKey`), no key is watched.
pub struct HotkeyThread {
    thread: u32,
    refused: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

/// Whether the Windows key is held: egui does not say.
pub fn win_key() -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_LWIN, VK_RWIN};
    // SAFETY: a plain query; the highest bit (a negative value) is "held".
    [VK_LWIN, VK_RWIN]
        .iter()
        .any(|k| unsafe { GetKeyState(i32::from(k.0)) } < 0)
}

/// Another combination: its modifiers in `wParam`, its key in `lParam` (0: none).
const WM_SET_HOTKEY: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 1;

pub fn hotkey(pressed: Box<dyn Fn() + Send>) -> Option<HotkeyThread> {
    use windows::Win32::System::Threading::GetCurrentThreadId;
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        HOT_KEY_MODIFIERS, RegisterHotKey, UnregisterHotKey,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        GetMessageW, MSG, PM_NOREMOVE, PeekMessageW, WM_HOTKEY,
    };
    const ID: i32 = 1;
    let refused = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let (tell, told) = std::sync::mpsc::channel();
    let flag = refused.clone();
    std::thread::Builder::new()
        .name("hotkey".into())
        .spawn(move || {
            let mut msg = MSG::default();
            // SAFETY: the thread's own message queue (PeekMessage makes it before anyone posts
            // to it) and its own hot key.
            unsafe {
                let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
                let _ = tell.send(GetCurrentThreadId());
                while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
                    match msg.message {
                        WM_HOTKEY => pressed(),
                        WM_SET_HOTKEY => {
                            let _ = UnregisterHotKey(None, ID);
                            let key = msg.lParam.0 as u32;
                            let failed = key != 0
                                && RegisterHotKey(
                                    None,
                                    ID,
                                    HOT_KEY_MODIFIERS(msg.wParam.0 as u32),
                                    key,
                                )
                                .inspect_err(|e| log::warn!("the overlay's hot key: {e}"))
                                .is_err();
                            flag.store(failed, std::sync::atomic::Ordering::Relaxed);
                        }
                        _ => {}
                    }
                }
            }
        })
        .inspect_err(|e| log::warn!("the hot key's thread: {e}"))
        .ok()?;
    Some(HotkeyThread {
        thread: told.recv().ok()?,
        refused,
    })
}

impl HotkeyThread {
    pub fn set(&self, key: Option<scmon_model::Hotkey>) {
        use scmon_model::HotkeyKey;
        use windows::Win32::Foundation::{LPARAM, WPARAM};
        use windows::Win32::UI::Input::KeyboardAndMouse::{
            MOD_ALT, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN, VK_F1,
        };
        use windows::Win32::UI::WindowsAndMessaging::PostThreadMessageW;
        let (mut mods, mut vk) = (MOD_NOREPEAT, 0);
        if let Some(k) = key {
            for (on, m) in [(k.win, MOD_WIN), (k.alt, MOD_ALT), (k.shift, MOD_SHIFT)] {
                if on {
                    mods |= m;
                }
            }
            // The virtual key of a letter or a digit is its character.
            vk = match k.key {
                HotkeyKey::Char(c) => c as u32,
                HotkeyKey::F(n) => u32::from(VK_F1.0) + u32::from(n) - 1,
            };
        }
        // SAFETY: only posts numbers to the thread above, which lives as long as the program.
        let _ = unsafe {
            PostThreadMessageW(
                self.thread,
                WM_SET_HOTKEY,
                WPARAM(mods.0 as usize),
                LPARAM(vk as isize),
            )
        };
    }

    /// Another program has the combination.
    pub fn refused(&self) -> bool {
        self.refused.load(std::sync::atomic::Ordering::Relaxed)
    }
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

// ------------------------------------------------------------------ memory

/// Empties the working set: Task Manager's memory column drops to what the tray needs; the
/// rest comes back from the page file when it is used again (as JoystickGobloon does).
pub fn trim_memory() {
    use windows::Win32::System::Threading::{GetCurrentProcess, SetProcessWorkingSetSize};
    // SAFETY: the current process's pseudo handle; (-1, -1) asks to empty the working set.
    unsafe {
        let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
    }
}

/// The working set and the CPU time (kernel + user) of this process.
pub fn usage() -> Option<super::Usage> {
    use windows::Win32::Foundation::FILETIME;
    use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
    let mut counters = PROCESS_MEMORY_COUNTERS {
        cb: size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
        ..Default::default()
    };
    let mut times = [FILETIME::default(); 4];
    // SAFETY: the pseudo handle of this process and buffers of the sizes given.
    unsafe {
        let process = GetCurrentProcess();
        GetProcessMemoryInfo(process, &mut counters, counters.cb).ok()?;
        let [created, exited, kernel, user] = &mut times;
        GetProcessTimes(process, created, exited, kernel, user).ok()?;
    }
    // 100 ns units.
    let ticks = |t: FILETIME| (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime);
    Some(super::Usage {
        memory: counters.WorkingSetSize as u64,
        cpu_time: std::time::Duration::from_nanos((ticks(times[2]) + ticks(times[3])) * 100),
    })
}

// ------------------------------------------------------------------ updates

/// The program file next to which a portable update unpacks the new version.
pub const EXE_NAME: &str = "ScMon.exe";

/// Copies installed by the setup have its uninstaller next to the exe.
pub fn installed_copy(exe_dir: &std::path::Path) -> bool {
    exe_dir.join("unins000.exe").exists()
}

/// The release file this copy updates from: the installer, or the portable zip.
pub fn update_asset(installed: bool) -> Option<&'static str> {
    Some(if installed {
        "-setup.exe"
    } else {
        "-portable.zip"
    })
}

/// Runs the new installer silently; it closes ScMon and ScCoPilot and starts ScMon again
/// (`/UPDATE=1`, see installer/ScMon.iss). ShellExecute "open": the setup asks for
/// administrator rights (UAC).
pub fn run_installer(setup: &std::path::Path) -> Result<(), String> {
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let params = "/SILENT /SUPPRESSMSGBOXES /NORESTART /CLOSEAPPLICATIONS /UPDATE=1";
    let (file, params) = (HSTRING::from(setup.as_os_str()), HSTRING::from(params));
    // SAFETY: the strings outlive the call.
    let h = unsafe { ShellExecuteW(None, w!("open"), &file, &params, None, SW_SHOWNORMAL) };
    // Values above 32 mean success; 5 = access denied (UAC refused).
    if h.0 as isize > 32 {
        Ok(())
    } else {
        Err(format!(
            "could not start the installer (code {})",
            h.0 as isize
        ))
    }
}

/// Waits until process `pid` has exited, at most `timeout`.
pub fn wait_for_process(pid: u32, timeout: std::time::Duration) {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE};
    // SAFETY: the handle is closed after the wait.
    unsafe {
        if let Ok(h) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
            WaitForSingleObject(h, timeout.as_millis().min(u128::from(u32::MAX)) as u32);
            let _ = CloseHandle(h);
        }
    }
}

// ------------------------------------------------------------------ who is calling

/// The program at the other end of a TCP connection to ScMon on this computer: `client` is its
/// address as ScMon saw it, `server_port` ScMon's port. IPv4 only (ScCoPilot uses 127.0.0.1).
pub fn peer_exe(client: std::net::SocketAddr, server_port: u16) -> Option<std::path::PathBuf> {
    use windows::Win32::NetworkManagement::IpHelper::{
        GetExtendedTcpTable, MIB_TCPROW_OWNER_PID, TCP_TABLE_OWNER_PID_CONNECTIONS,
    };
    use windows::Win32::Networking::WinSock::AF_INET;
    let std::net::SocketAddr::V4(client) = client else {
        return None;
    };
    // The table: a count, then the rows (u64 for alignment).
    let mut size = 0u32;
    let mut buf: Vec<u64> = Vec::new();
    for _ in 0..3 {
        buf = vec![0; (size as usize).div_ceil(8) + 1];
        // SAFETY: the buffer holds `size` bytes; the call writes at most that and says how
        // much it needs when it is too small.
        let r = unsafe {
            GetExtendedTcpTable(
                Some(buf.as_mut_ptr().cast()),
                &mut size,
                false,
                u32::from(AF_INET.0),
                TCP_TABLE_OWNER_PID_CONNECTIONS,
                0,
            )
        };
        if r == 0 {
            break;
        }
        if r != windows::Win32::Foundation::ERROR_INSUFFICIENT_BUFFER.0 {
            return None;
        }
    }
    let bytes = buf.len() * 8;
    if bytes < 4 {
        return None;
    }
    // SAFETY: the table starts with its row count (u32), the rows follow at offset 4, aligned
    // by the call; the count is checked against the buffer.
    let rows = unsafe {
        let count = *(buf.as_ptr().cast::<u32>()) as usize;
        let first = buf
            .as_ptr()
            .cast::<u8>()
            .add(4)
            .cast::<MIB_TCPROW_OWNER_PID>();
        if 4 + count * std::mem::size_of::<MIB_TCPROW_OWNER_PID>() > bytes {
            return None;
        }
        std::slice::from_raw_parts(first, count)
    };
    // Ports are in network order in the low 16 bits; addresses in network order.
    let port = |p: u32| u16::from_be(p as u16);
    let pid = rows.iter().find_map(|r| {
        let local = std::net::Ipv4Addr::from(r.dwLocalAddr.to_ne_bytes());
        (local == *client.ip()
            && port(r.dwLocalPort) == client.port()
            && port(r.dwRemotePort) == server_port)
            .then_some(r.dwOwningPid)
    })?;
    exe_of(pid)
}

/// The addresses of this computer's network cards (Ethernet, Wi-Fi) that lead somewhere: with a
/// gateway, so not the virtual switches of Hyper-V or WSL; VPN tunnels are no such cards.
pub fn lan_addresses() -> Vec<std::net::Ipv4Addr> {
    use windows::Win32::Foundation::{ERROR_BUFFER_OVERFLOW, NO_ERROR};
    use windows::Win32::NetworkManagement::IpHelper::{
        GAA_FLAG_INCLUDE_GATEWAYS, GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER,
        GAA_FLAG_SKIP_MULTICAST, GetAdaptersAddresses, IF_TYPE_ETHERNET_CSMACD, IF_TYPE_IEEE80211,
        IP_ADAPTER_ADDRESSES_LH,
    };
    use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
    use windows::Win32::Networking::WinSock::{AF_INET, SOCKADDR_IN};
    let flags = GAA_FLAG_INCLUDE_GATEWAYS
        | GAA_FLAG_SKIP_ANYCAST
        | GAA_FLAG_SKIP_MULTICAST
        | GAA_FLAG_SKIP_DNS_SERVER;
    let mut out = Vec::new();
    let mut size = 16 * 1024u32;
    let mut buf: Vec<u64> = Vec::new();
    let mut done = false;
    for _ in 0..3 {
        buf = vec![0; (size as usize).div_ceil(8)];
        // SAFETY: the buffer holds `size` bytes; the call writes at most that and says how much
        // it needs when it is too small.
        let r = unsafe {
            GetAdaptersAddresses(
                u32::from(AF_INET.0),
                flags,
                None,
                Some(buf.as_mut_ptr().cast()),
                &mut size,
            )
        };
        done = r == NO_ERROR.0;
        if r != ERROR_BUFFER_OVERFLOW.0 {
            break;
        }
    }
    if !done {
        return out;
    }
    // SAFETY: the call filled the buffer with linked lists that point into it; only IPv4 was
    // asked for, whose addresses are SOCKADDR_IN.
    unsafe {
        let mut next: *const IP_ADAPTER_ADDRESSES_LH = buf.as_ptr().cast();
        while let Some(card) = next.as_ref() {
            next = card.Next;
            let real = matches!(card.IfType, IF_TYPE_ETHERNET_CSMACD | IF_TYPE_IEEE80211);
            if !real || card.OperStatus != IfOperStatusUp || card.FirstGatewayAddress.is_null() {
                continue;
            }
            let mut address = card.FirstUnicastAddress.cast_const();
            while let Some(a) = address.as_ref() {
                address = a.Next;
                if let Some(s) = a.Address.lpSockaddr.as_ref()
                    && s.sa_family == AF_INET
                {
                    let v4 = a.Address.lpSockaddr.cast::<SOCKADDR_IN>().read_unaligned();
                    out.push(std::net::Ipv4Addr::from(
                        v4.sin_addr.S_un.S_addr.to_ne_bytes(),
                    ));
                }
            }
        }
    }
    out
}

fn exe_of(pid: u32) -> Option<std::path::PathBuf> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{
        OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
        QueryFullProcessImageNameW,
    };
    use windows::core::PWSTR;
    // SAFETY: the handle is closed below; the name buffer is as long as `len` says.
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut name = [0u16; 1024];
        let mut len = name.len() as u32;
        let ok =
            QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(name.as_mut_ptr()), &mut len);
        let _ = CloseHandle(h);
        ok.ok()?;
        Some(std::path::PathBuf::from(String::from_utf16_lossy(
            &name[..len as usize],
        )))
    }
}

// ------------------------------------------------------------------ sticks

/// The axis limits and the identity of stick `id`, when the system knows one.
fn stick_caps(id: u32) -> Option<windows::Win32::Media::Multimedia::JOYCAPSW> {
    use windows::Win32::Media::Multimedia::{JOYCAPSW, joyGetDevCapsW};
    let mut caps = JOYCAPSW::default();
    // SAFETY: fills the structure of the size given.
    let r = unsafe { joyGetDevCapsW(id as usize, &mut caps, size_of::<JOYCAPSW>() as u32) };
    (r == 0).then_some(caps)
}

fn stick_position(id: u32) -> Option<windows::Win32::Media::Multimedia::JOYINFOEX> {
    use windows::Win32::Media::Multimedia::{JOYINFOEX, joyGetPosEx};
    let mut info = JOYINFOEX {
        dwSize: size_of::<JOYINFOEX>() as u32,
        // JOY_RETURNALL.
        dwFlags: 0xFF,
        ..Default::default()
    };
    // SAFETY: fills the structure, whose size is in it.
    let r = unsafe { joyGetPosEx(id, &mut info) };
    (r == 0).then_some(info)
}

/// The connected sticks, in the system's order.
pub fn sticks() -> Vec<crate::sticks::Stick> {
    (0..16)
        .filter_map(|id| {
            let caps = stick_caps(id)?;
            stick_position(id)?;
            Some(crate::sticks::Stick {
                id,
                vendor: caps.wMid,
                product: caps.wPid,
            })
        })
        .collect()
}

/// Where an axis of stick `id` is, -1..1; `None` when the stick is gone.
pub fn stick_axis(id: u32, axis: crate::sticks::Axis) -> Option<f32> {
    use crate::sticks::Axis;
    let (caps, pos) = (stick_caps(id)?, stick_position(id)?);
    let (v, min, max) = match axis {
        Axis::X => (pos.dwXpos, caps.wXmin, caps.wXmax),
        Axis::Y => (pos.dwYpos, caps.wYmin, caps.wYmax),
        Axis::Z => (pos.dwZpos, caps.wZmin, caps.wZmax),
        Axis::RotZ => (pos.dwRpos, caps.wRmin, caps.wRmax),
    };
    let span = max.checked_sub(min).filter(|s| *s > 0)?;
    Some((v as f32 - min as f32) / span as f32 * 2.0 - 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, GWL_EXSTYLE, GetWindowLongPtrW, HWND_NOTOPMOST,
        SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetWindowPos, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
        WS_EX_TOPMOST, WS_POPUP, WS_VISIBLE,
    };
    use windows::core::{HSTRING, w};

    #[test]
    fn an_overlay_window_comes_back_on_top() {
        let title = HSTRING::from(super::super::OVERLAY_TITLE);
        // SAFETY: a small window of a system class far outside the screens, gone at the end.
        unsafe {
            let hwnd = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                w!("STATIC"),
                &title,
                WS_POPUP | WS_VISIBLE,
                -30000,
                -30000,
                8,
                8,
                None,
                None,
                None,
                None,
            )
            .unwrap();
            let on_top = || GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0;
            assert!(on_top() && !raise_overlays(0), "nothing to do");
            let keep = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
            SetWindowPos(hwnd, Some(HWND_NOTOPMOST), 0, 0, 0, 0, keep).unwrap();
            assert!(!on_top());
            assert!(raise_overlays(0) && on_top(), "back on top");
            DestroyWindow(hwnd).unwrap();
        }
    }
}
