//! Windows bits: one running copy, local time, the UI language, sound and speech.

#[cfg(windows)]
pub fn claim_instance() -> bool {
    use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError};
    use windows::Win32::System::Threading::CreateMutexW;
    use windows::core::HSTRING;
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

#[cfg(not(windows))]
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

#[cfg(not(windows))]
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

#[cfg(not(windows))]
pub fn system_language() -> &'static str {
    match std::env::var("LANG") {
        Ok(l) if l.starts_with("ru") => "ru",
        _ => "en",
    }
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

#[cfg(windows)]
pub fn play_wav(path: &std::path::Path) -> bool {
    use windows::Win32::Media::Audio::{PlaySoundW, SND_FILENAME, SND_NODEFAULT, SND_SYNC};
    use windows::core::HSTRING;
    let p = HSTRING::from(path.as_os_str());
    // SAFETY: the path string lives through the (synchronous) call.
    unsafe { PlaySoundW(&p, None, SND_FILENAME | SND_NODEFAULT | SND_SYNC).as_bool() }
}

#[cfg(not(windows))]
pub fn play_wav(_path: &std::path::Path) -> bool {
    false
}

/// A Windows text-to-speech voice, made and used on one thread.
#[cfg(windows)]
pub struct Voice(windows::Win32::Media::Speech::ISpVoice);

#[cfg(windows)]
impl Voice {
    /// The user's default voice; `None` without speech support.
    pub fn new() -> Option<Self> {
        use windows::Win32::Media::Speech::SpVoice;
        use windows::Win32::System::Com::{
            CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
        };
        // SAFETY: COM set up on this thread before the voice is made; the voice stays on it.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            CoCreateInstance(&SpVoice, None, CLSCTX_ALL).ok().map(Self)
        }
    }

    /// Says `text` and returns when done.
    pub fn say(&self, text: &str) {
        use windows::Win32::Media::Speech::SPF_DEFAULT;
        use windows::core::HSTRING;
        let t = HSTRING::from(text);
        // SAFETY: synchronous call on the thread that made the voice.
        unsafe {
            let _ = self.0.SetRate(2);
            let _ = self.0.Speak(&t, SPF_DEFAULT.0 as u32, None);
        }
    }
}

#[cfg(not(windows))]
pub struct Voice;

#[cfg(not(windows))]
impl Voice {
    pub fn new() -> Option<Self> {
        None
    }

    pub fn say(&self, _text: &str) {}
}

/// ScMon next to ScCoPilot, if installed.
pub fn scmon_exe() -> Option<std::path::PathBuf> {
    let dir = std::env::current_exe().ok()?.parent()?.to_path_buf();
    let exe = dir.join(if cfg!(windows) { "ScMon.exe" } else { "ScMon" });
    exe.is_file().then_some(exe)
}
