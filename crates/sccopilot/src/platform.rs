//! System bits: one running copy, local time, the UI language, sound and speech (Windows;
//! Linux has the first three, sound and speech stay off).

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

/// Plays a WAV file to the end; false when it could not be played.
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

/// Plays the spoken warnings: at once, over the one before, without waiting for the end.
#[cfg(windows)]
pub struct Player;

#[cfg(windows)]
impl Player {
    pub fn new() -> Self {
        Self
    }

    /// A wav file; `false` when it cannot be played.
    pub fn file(&mut self, path: &std::path::Path) -> bool {
        use windows::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_FILENAME, SND_NODEFAULT};
        use windows::core::HSTRING;
        let p = HSTRING::from(path.as_os_str());
        // SAFETY: a null-terminated path that lives through the call, which loads the file.
        unsafe { PlaySoundW(&p, None, SND_FILENAME | SND_NODEFAULT | SND_ASYNC).as_bool() }
    }

    /// One of the built-in clips.
    pub fn clip(&mut self, wav: &'static [u8]) -> bool {
        use windows::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};
        use windows::core::PCWSTR;
        // SAFETY: a whole wav file (tested) that lives as long as the program, as SND_ASYNC needs.
        unsafe {
            PlaySoundW(
                PCWSTR(wav.as_ptr().cast()),
                None,
                SND_MEMORY | SND_NODEFAULT | SND_ASYNC,
            )
            .as_bool()
        }
    }
}

#[cfg(target_os = "android")]
pub use crate::android::Player;

/// Linux: no sound yet.
#[cfg(not(any(windows, target_os = "android")))]
pub struct Player;

#[cfg(not(any(windows, target_os = "android")))]
impl Player {
    pub fn new() -> Self {
        Self
    }

    pub fn file(&mut self, _path: &std::path::Path) -> bool {
        false
    }

    pub fn clip(&mut self, _wav: &'static [u8]) -> bool {
        false
    }
}

/// Whether [Player] makes sound here.
pub const SOUND: bool = cfg!(any(windows, target_os = "android"));

/// ScMon next to ScCoPilot, if installed.
pub fn scmon_exe() -> Option<std::path::PathBuf> {
    let dir = std::env::current_exe().ok()?.parent()?.to_path_buf();
    let exe = dir.join(if cfg!(windows) { "ScMon.exe" } else { "ScMon" });
    exe.is_file().then_some(exe)
}
