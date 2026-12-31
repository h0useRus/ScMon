//! Linux (the game runs in Wine or Proton; ScMon runs natively next to it): single instance
//! (an abstract Unix socket), the window in the tray through egui's viewport commands,
//! autostart (an XDG autostart entry), memory from /proc, updates of the AppImage.

use std::io;
use std::os::linux::net::SocketAddrExt;
use std::os::unix::net::{SocketAddr, UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;

fn config_home() -> Option<PathBuf> {
    std::env::var_os("XDG_CONFIG_HOME")
        .filter(|d| !d.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
}

/// Where the settings and the log go: `$XDG_CONFIG_HOME/ScMon` (`~/.config/ScMon`).
pub fn config_dir() -> Option<PathBuf> {
    Some(config_home()?.join("ScMon"))
}

// ------------------------------------------------------------------ single instance

/// Debug builds get their own name, so a development build runs next to an installed one.
const BASE: &str = if cfg!(debug_assertions) {
    "ScMon.debug"
} else {
    "ScMon"
};

/// The listening socket; `None` when it could not be made (the copy then starts without it).
pub struct InstanceEvent(Option<UnixListener>);

/// This user's socket name (abstract names are shared by all users of the system).
fn instance_name() -> String {
    // SAFETY: getuid cannot fail.
    let uid = unsafe { libc::getuid() };
    format!("{BASE}.{uid}")
}

/// `Some` for the first running copy; `None` when another copy runs (it was woken).
pub fn claim_instance() -> Option<InstanceEvent> {
    claim_named(&instance_name())
}

fn claim_named(name: &str) -> Option<InstanceEvent> {
    let addr = match SocketAddr::from_abstract_name(name.as_bytes()) {
        Ok(addr) => addr,
        Err(e) => {
            log::warn!("single instance: {e}");
            return Some(InstanceEvent(None));
        }
    };
    match UnixListener::bind_addr(&addr) {
        Ok(listener) => Some(InstanceEvent(Some(listener))),
        // Taken: another copy runs. Connecting is its wake-up.
        Err(e) if e.kind() == io::ErrorKind::AddrInUse => match UnixStream::connect_addr(&addr) {
            Ok(_) => None,
            Err(e) => {
                log::warn!("single instance: the running copy does not answer: {e}");
                Some(InstanceEvent(None))
            }
        },
        Err(e) => {
            log::warn!("single instance: {e}");
            Some(InstanceEvent(None))
        }
    }
}

/// Calls `show` whenever another start connects.
pub fn listen_instance(event: InstanceEvent, show: Box<dyn Fn() + Send>) {
    let Some(listener) = event.0 else {
        return;
    };
    let spawned = std::thread::Builder::new()
        .name("scmon-instance".into())
        .spawn(move || {
            for stream in listener.incoming() {
                match stream {
                    Ok(_) => show(),
                    Err(e) => {
                        log::error!("single instance listener: {e}");
                        return;
                    }
                }
            }
        });
    if let Err(e) = spawned {
        log::error!("single instance listener: {e}");
    }
}

// ------------------------------------------------------------------ window

/// The main window: its egui context is kept here, the handle carries nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Window;

static CONTEXT: OnceLock<egui::Context> = OnceLock::new();
/// Hidden to the tray (X11).
static HIDDEN: AtomicBool = AtomicBool::new(false);

pub fn main_window(cc: &eframe::CreationContext<'_>) -> Option<Window> {
    let _ = CONTEXT.set(cc.egui_ctx.clone());
    Some(Window)
}

fn command(cmd: egui::ViewportCommand) {
    if let Some(ctx) = CONTEXT.get() {
        ctx.send_viewport_cmd(cmd);
        ctx.request_repaint();
    }
}

/// Wayland: windows cannot hide themselves.
fn wayland() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some_and(|d| !d.is_empty())
}

/// To the tray: hidden on X11; on Wayland, where a window cannot hide itself, minimized.
pub fn hide_to_tray(_: Window) {
    // Without a tray icon (no AppIndicator library) a hidden window could never come back:
    // minimized then too.
    if wayland() || tray_supported().is_err() {
        command(egui::ViewportCommand::Minimized(true));
    } else {
        HIDDEN.store(true, Ordering::Relaxed);
        command(egui::ViewportCommand::Visible(false));
    }
    trim_while_hidden();
}

pub fn show_window(_: Window) {
    HIDDEN.store(false, Ordering::Relaxed);
    command(egui::ViewportCommand::Visible(true));
    command(egui::ViewportCommand::Minimized(false));
    command(egui::ViewportCommand::Focus);
}

pub fn in_tray(_: Window) -> bool {
    HIDDEN.load(Ordering::Relaxed)
}

/// A hidden window runs no frames, so the window's own trimming (usage.rs) never comes: a
/// thread gives memory back 3 s after hiding and every 30 s while hidden.
fn trim_while_hidden() {
    static HIDDEN_AT: OnceLock<std::sync::Mutex<Option<Instant>>> = OnceLock::new();
    let at = HIDDEN_AT.get_or_init(|| {
        let spawned = std::thread::Builder::new()
            .name("scmon-trim".into())
            .spawn(|| {
                let mut last: Option<Instant> = None;
                loop {
                    std::thread::sleep(Duration::from_secs(1));
                    let since = HIDDEN_AT
                        .get()
                        .and_then(|m| *m.lock().unwrap_or_else(|e| e.into_inner()));
                    let hidden = HIDDEN.load(Ordering::Relaxed) || wayland_minimized();
                    let Some(since) = since.filter(|_| hidden) else {
                        last = None;
                        continue;
                    };
                    let due = match last {
                        None => since.elapsed() >= Duration::from_secs(3),
                        Some(t) => t.elapsed() >= Duration::from_secs(30),
                    };
                    if due {
                        trim_memory();
                        last = Some(Instant::now());
                    }
                }
            });
        if let Err(e) = spawned {
            log::warn!("trim thread: {e}");
        }
        std::sync::Mutex::new(None)
    });
    *at.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
}

fn wayland_minimized() -> bool {
    wayland()
        && CONTEXT
            .get()
            .is_some_and(|ctx| ctx.input(|i| i.viewport().minimized.unwrap_or(false)))
}

/// The AppIndicator libraries tray-icon loads at run time (libappindicator-sys), in its order.
const APPINDICATOR: [&str; 2] = ["libayatana-appindicator3.so.1", "libappindicator3.so.1"];

/// tray-icon panics on its thread when no AppIndicator library loads: check first.
pub fn tray_supported() -> Result<(), String> {
    let loads = |name: &str| {
        let Ok(name) = std::ffi::CString::new(name) else {
            return false;
        };
        // SAFETY: dlopen with a valid C string; the handle is closed right away.
        unsafe {
            let handle = libc::dlopen(name.as_ptr(), libc::RTLD_LAZY | libc::RTLD_LOCAL);
            if handle.is_null() {
                return false;
            }
            libc::dlclose(handle);
        }
        true
    };
    if APPINDICATOR.iter().any(|lib| loads(lib)) {
        Ok(())
    } else {
        Err(
            "no AppIndicator library: install libayatana-appindicator3 (or libappindicator3) \
             for the tray icon"
                .into(),
        )
    }
}

/// AppIndicator scales the image itself.
pub fn tray_icon_size() -> u32 {
    32
}

// ------------------------------------------------------------------ autostart

const AUTOSTART_FILE: &str = "scmon.desktop";

/// The program to start: the AppImage file itself when running from one (the running exe is
/// inside its temporary mount), otherwise the exe.
fn program() -> Result<PathBuf, String> {
    if let Some(appimage) = appimage() {
        return Ok(appimage);
    }
    std::env::current_exe().map_err(|e| e.to_string())
}

/// One argument of an `Exec` line, quoted as the desktop entry spec wants: `"`, `` ` ``, `$`
/// and `\` get a backslash inside the quotes, then backslashes are doubled once more (string
/// escaping comes first) and `%` becomes `%%` (field codes).
fn exec_arg(arg: &str) -> String {
    let mut quoted = String::from("\"");
    for c in arg.chars() {
        match c {
            '"' | '`' | '$' => {
                quoted.push_str("\\\\");
                quoted.push(c);
            }
            '\\' => quoted.push_str("\\\\\\\\"),
            '%' => quoted.push_str("%%"),
            _ => quoted.push(c),
        }
    }
    quoted.push('"');
    quoted
}

fn autostart_entry(program: &Path, arg: &str) -> String {
    format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name={}\n\
         Exec={} {arg}\n\
         Terminal=false\n\
         X-GNOME-Autostart-enabled=true\n",
        crate::APP_NAME,
        exec_arg(&program.to_string_lossy()),
    )
}

/// Start at logon: a desktop entry in `$XDG_CONFIG_HOME/autostart` (the XDG autostart spec;
/// GNOME, KDE, Xfce and the Steam Deck's desktop mode read it).
pub fn set_autostart(enabled: bool, arg: &str) -> Result<(), String> {
    let dir = config_home().ok_or("no home folder")?.join("autostart");
    let path = dir.join(AUTOSTART_FILE);
    if !enabled {
        return match std::fs::remove_file(&path) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e.to_string()),
            _ => Ok(()),
        };
    }
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    std::fs::write(&path, autostart_entry(&program()?, arg))
        .map_err(|e| format!("{}: {e}", path.display()))
}

// ------------------------------------------------------------------ desktop

/// Opens a file or URL with its default program.
pub fn open(target: &str) {
    if let Err(e) = std::process::Command::new("xdg-open").arg(target).spawn() {
        log::warn!("xdg-open: {e}");
    }
}

/// The UI language of the session as a code ScMon has (`ru`, else `en`).
pub fn system_language() -> &'static str {
    let lang = ["LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .filter_map(|k| std::env::var(k).ok())
        .find(|v| !v.is_empty())
        .unwrap_or_default();
    if lang.starts_with("ru") { "ru" } else { "en" }
}

// ------------------------------------------------------------------ memory

/// Gives the heap's free pages back to the system (glibc).
pub fn trim_memory() {
    #[cfg(target_env = "gnu")]
    // SAFETY: takes no pointers; glibc locks its arenas itself.
    unsafe {
        libc::malloc_trim(0);
    }
}

/// VmRSS of /proc/self/status (kB) and utime + stime of /proc/self/stat (clock ticks, 100 per
/// second on every Linux the program runs on).
pub fn usage() -> Option<super::Usage> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let kb: u64 = status
        .lines()
        .find_map(|l| l.strip_prefix("VmRSS:"))?
        .split_whitespace()
        .next()?
        .parse()
        .ok()?;
    let stat = std::fs::read_to_string("/proc/self/stat").ok()?;
    // After the command name in parentheses (which may hold spaces) come the state (field 3),
    // ..., utime (14) and stime (15).
    let fields: Vec<&str> = stat.rsplit_once(')')?.1.split_whitespace().collect();
    let ticks = |n: usize| fields.get(n)?.parse::<u64>().ok();
    let cpu = ticks(11)? + ticks(12)?;
    Some(super::Usage {
        memory: kb * 1024,
        cpu_time: Duration::from_millis(cpu * 10),
    })
}

// ------------------------------------------------------------------ updates

pub const EXE_NAME: &str = "ScMon";

/// The AppImage file this copy runs from (set by the AppImage runtime).
fn appimage() -> Option<PathBuf> {
    std::env::var_os("APPIMAGE")
        .filter(|a| !a.is_empty())
        .map(PathBuf::from)
}

/// "Installed" here means: started from an AppImage, which updates as a whole file.
pub fn installed_copy(_exe_dir: &Path) -> bool {
    appimage().is_some()
}

/// Only AppImages update; other copies (a build, a distribution's package) do not.
pub fn update_asset(installed: bool) -> Option<&'static str> {
    installed.then_some("-x86_64.AppImage")
}

/// Puts `new` in place of the running AppImage and starts it; it waits for this copy to exit.
/// The running file can be replaced: the kernel keeps the old one until it is closed.
pub fn run_installer(new: &Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    let target = appimage().ok_or("not running from an AppImage")?;
    // Copied next to the target first, so the rename stays on one file system.
    let next = target.with_file_name(format!(
        ".{}.new",
        target.file_name().unwrap_or_default().to_string_lossy()
    ));
    let failed = |e: io::Error| format!("{}: {e}", next.display());
    std::fs::copy(new, &next).map_err(failed)?;
    std::fs::set_permissions(&next, std::fs::Permissions::from_mode(0o755)).map_err(failed)?;
    std::fs::rename(&next, &target).map_err(|e| format!("{}: {e}", target.display()))?;
    log::info!("update: {} replaced, restarting", target.display());
    std::process::Command::new(&target)
        .arg(crate::update::WAIT_PID)
        .arg(std::process::id().to_string())
        .spawn()
        .map(drop)
        .map_err(|e| e.to_string())
}

/// Waits until process `pid` is gone (no `/proc/<pid>`), at most `timeout`.
pub fn wait_for_process(pid: u32, timeout: Duration) {
    let proc = PathBuf::from(format!("/proc/{pid}"));
    let end = Instant::now() + timeout;
    while proc.exists() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(100));
    }
}

// ------------------------------------------------------------------ who is calling

/// The program at the other end of a TCP connection to ScMon on this computer: `client` is its
/// address as ScMon saw it, `server_port` ScMon's port. IPv4 only (ScCoPilot uses 127.0.0.1);
/// only this user's processes can be looked into.
pub fn peer_exe(client: std::net::SocketAddr, server_port: u16) -> Option<std::path::PathBuf> {
    let std::net::SocketAddr::V4(client) = client else {
        return None;
    };
    // /proc/net/tcp prints the address as the kernel holds it (network order read natively).
    let local = format!(
        "{:08X}:{:04X}",
        u32::from_ne_bytes(client.ip().octets()),
        client.port()
    );
    let remote_port = format!(":{server_port:04X}");
    let table = std::fs::read_to_string("/proc/net/tcp").ok()?;
    let inode = table.lines().skip(1).find_map(|line| {
        let cols: Vec<&str> = line.split_whitespace().collect();
        (cols.get(1) == Some(&local.as_str())
            && cols.get(2).is_some_and(|r| r.ends_with(&remote_port)))
        .then(|| cols.get(9).map(|s| s.to_string()))
        .flatten()
    })?;
    let socket = format!("socket:[{inode}]");
    for proc in std::fs::read_dir("/proc").ok()?.flatten() {
        let Ok(fds) = std::fs::read_dir(proc.path().join("fd")) else {
            continue;
        };
        for fd in fds.flatten() {
            if std::fs::read_link(fd.path()).is_ok_and(|t| t.as_os_str() == socket.as_str()) {
                return std::fs::read_link(proc.path().join("exe")).ok();
            }
        }
    }
    None
}

/// The addresses of this computer's network cards (Ethernet, Wi-Fi): the interfaces with a
/// device behind them, so no VPN tunnels, bridges or containers.
pub fn lan_addresses() -> Vec<std::net::Ipv4Addr> {
    let mut out = Vec::new();
    let mut list: *mut libc::ifaddrs = std::ptr::null_mut();
    // SAFETY: getifaddrs makes the list, read only until freeifaddrs; an address of family
    // AF_INET is a sockaddr_in.
    unsafe {
        if libc::getifaddrs(&mut list) != 0 {
            return out;
        }
        let mut next = list;
        while let Some(i) = next.as_ref() {
            next = i.ifa_next;
            if i.ifa_flags & libc::IFF_UP as libc::c_uint == 0 || i.ifa_addr.is_null() {
                continue;
            }
            let name = std::ffi::CStr::from_ptr(i.ifa_name).to_string_lossy();
            let device = Path::new("/sys/class/net").join(&*name).join("device");
            if libc::c_int::from((*i.ifa_addr).sa_family) == libc::AF_INET && device.exists() {
                let a = i.ifa_addr.cast::<libc::sockaddr_in>().read_unaligned();
                out.push(std::net::Ipv4Addr::from(u32::from_be(a.sin_addr.s_addr)));
            }
        }
        libc::freeifaddrs(list);
    }
    out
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn second_start_wakes_the_first() {
        let name = format!("ScMon.test.{}", std::process::id());
        let first = claim_named(&name).expect("first copy");
        assert!(first.0.is_some(), "listening");
        let (tx, rx) = std::sync::mpsc::channel();
        listen_instance(first, Box::new(move || tx.send(()).unwrap()));
        assert!(claim_named(&name).is_none(), "second copy exits");
        rx.recv_timeout(Duration::from_secs(2))
            .expect("first copy woken");
    }

    #[test]
    fn exec_line_quoting() {
        assert_eq!(exec_arg("/opt/Sc Mon/x"), "\"/opt/Sc Mon/x\"");
        assert_eq!(exec_arg("a$b"), "\"a\\\\$b\"");
        assert_eq!(exec_arg("a\\b"), "\"a\\\\\\\\b\"");
        assert_eq!(exec_arg("100%"), "\"100%%\"");
        let text = autostart_entry(Path::new("/home/u/ScMon.AppImage"), "--minimized");
        assert!(text.starts_with("[Desktop Entry]\n"));
        assert!(text.contains("Exec=\"/home/u/ScMon.AppImage\" --minimized\n"));
    }

    #[test]
    fn reads_its_own_usage() {
        let u = usage().expect("/proc/self");
        assert!(u.memory > 0);
    }

    #[test]
    fn waits_for_a_process_to_exit() {
        let mut child = std::process::Command::new("sleep")
            .arg("0.3")
            .spawn()
            .unwrap();
        let started = Instant::now();
        let pid = child.id();
        std::thread::spawn(move || child.wait());
        wait_for_process(pid, Duration::from_secs(5));
        let waited = started.elapsed();
        assert!(waited >= Duration::from_millis(250), "{waited:?}");
        assert!(waited < Duration::from_secs(4), "{waited:?}");
    }
}
