//! Finds the running game: `StarCitizen.exe`, its channel (the install folder: LIVE, PTU,
//! EPTU, TECH-PREVIEW...), and from `<channel>\Game.log` its version, build and the gRPC
//! port of the telemetry service.

use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use regex::Regex;
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

use crate::hub::Hub;

const EXE: &str = "StarCitizen.exe";

/// What Game.log told so far.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LogInfo {
    pub version: Option<String>,
    pub build: Option<String>,
    pub port: Option<u16>,
    pub telemetry_enabled: Option<bool>,
}

fn re(pattern: &'static str, cell: &'static OnceLock<Regex>) -> &'static Regex {
    cell.get_or_init(|| Regex::new(pattern).expect("valid regex"))
}

impl LogInfo {
    /// Takes what a chunk of Game.log says; later lines win.
    pub fn feed(&mut self, text: &str) {
        static PORT: OnceLock<Regex> = OnceLock::new();
        static ENABLED: OnceLock<Regex> = OnceLock::new();
        static FILE_VERSION: OnceLock<Regex> = OnceLock::new();
        static BRANCH: OnceLock<Regex> = OnceLock::new();
        static BUILD: OnceLock<Regex> = OnceLock::new();
        let port = re(
            // "Local services server is running on 127.0.0.1:2942" (5.x), and 4.10 LIVE's
            // "<GRPC Server> Services configured" list: "[sc.game.telemetry.v1.GameTelemetryService]:
            // 127.0.0.1:2942 [Insecure]".
            r"(?:(?:server is running|listening) on|GameTelemetryService\]:)\s*127\.0\.0\.1:(\d{2,5})",
            &PORT,
        );
        let enabled = re(r"server\.game\.telemetry\.enabled\s*=\s*(\w+)", &ENABLED);
        let file_version = re(r"FileVersion:?\s*([0-9]+(?:\.[0-9]+){2,3})", &FILE_VERSION);
        let branch = re(r"Branch:\s*\S*?([0-9]+\.[0-9]+(?:\.[0-9]+)?)", &BRANCH);
        let build = re(r"(?:Changelist:\s*|Build\()([0-9]{5,})", &BUILD);

        for line in text.lines() {
            if let Some(c) = port.captures(line) {
                self.port = c[1].parse().ok();
            }
            if let Some(c) = enabled.captures(line) {
                let v = c[1].to_ascii_lowercase();
                self.telemetry_enabled = Some(v == "true" || v == "1");
            }
            if let Some(c) = file_version.captures(line) {
                let parts: Vec<&str> = c[1].split('.').collect();
                self.version = Some(parts[..3.min(parts.len())].join("."));
                if parts.len() == 4 && parts[3].len() >= 5 {
                    self.build = Some(parts[3].to_string());
                }
            } else if self.version.is_none()
                && let Some(c) = branch.captures(line)
            {
                self.version = Some(c[1].to_string());
            }
            if let Some(c) = build.captures(line) {
                self.build = Some(c[1].to_string());
            }
        }
    }
}

/// `...\StarCitizen\PTU\Bin64\StarCitizen.exe` → (`PTU`, `...\StarCitizen\PTU`).
pub fn channel_of(exe: &Path) -> Option<(String, PathBuf)> {
    let bin = exe.parent()?;
    let root = if bin
        .file_name()
        .is_some_and(|n| n.eq_ignore_ascii_case("Bin64"))
    {
        bin.parent()?
    } else {
        bin
    };
    let name = root.file_name()?.to_string_lossy().to_uppercase();
    Some((name, root.to_path_buf()))
}

/// `server.game.telemetry.enabled=1` is in the channel's user.cfg.
pub fn user_cfg_enabled(channel_dir: &Path) -> bool {
    std::fs::read_to_string(channel_dir.join("user.cfg")).is_ok_and(|t| {
        t.lines().any(|l| {
            let l = l.trim().replace(' ', "");
            !l.starts_with(';')
                && (l.eq_ignore_ascii_case("server.game.telemetry.enabled=1")
                    || l.eq_ignore_ascii_case("server.game.telemetry.enabled=true"))
        })
    })
}

/// Adds the 5.x telemetry and action switches to the channel's user.cfg.
pub fn enable_user_cfg(channel_dir: &Path) -> Result<(), String> {
    let path = channel_dir.join("user.cfg");
    let mut text = std::fs::read_to_string(&path).unwrap_or_default();
    for line in [
        "server.game.telemetry.enabled=1",
        "server.game.telemetry.trigger.actions.enabled=1",
    ] {
        let key = line.split('=').next().unwrap_or(line);
        let is_key = |l: &str| {
            l.trim()
                .replace(' ', "")
                .to_ascii_lowercase()
                .starts_with(&format!("{key}="))
        };
        if text.lines().any(is_key) {
            // Present with another value (`=0`): set it, or "enable" would change nothing.
            let ending = if text.contains("\r\n") { "\r\n" } else { "\n" };
            let trailing = text.ends_with('\n');
            let mut out: Vec<String> = text
                .lines()
                .map(|l| {
                    if is_key(l) {
                        line.to_string()
                    } else {
                        l.to_string()
                    }
                })
                .collect();
            if trailing {
                out.push(String::new());
            }
            text = out.join(ending);
        } else {
            if !text.is_empty() && !text.ends_with('\n') {
                text.push_str("\r\n");
            }
            text.push_str(line);
            text.push_str("\r\n");
        }
    }
    std::fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))
}

/// Major version 5 or later (or not LIVE when the version is unknown).
fn is_v5(channel: Option<&str>, version: Option<&str>) -> bool {
    match version.and_then(|v| v.split('.').next()?.parse::<u32>().ok()) {
        Some(major) => major >= 5,
        None => channel.is_some_and(|c| c != "LIVE"),
    }
}

/// Hint code for the UI when telemetry does not flow (see the API docs for `hint`).
pub fn hint(
    channel: Option<&str>,
    channel_dir: Option<&Path>,
    log: &LogInfo,
    connected: bool,
    actions: Option<bool>,
) -> Option<String> {
    let v5 = is_v5(channel, log.version.as_deref());
    if connected {
        return (v5 && actions == Some(false)).then(|| "enable_actions".into());
    }
    if !v5 {
        if !crate::platform::telemetry_env_set() {
            return Some("set_env_var".into());
        }
    } else if log.telemetry_enabled != Some(true) && !channel_dir.is_some_and(user_cfg_enabled) {
        return Some("enable_user_cfg".into());
    }
    Some("spawn_character".into())
}

/// Polls every 2 s for the life of the app.
pub async fn run(hub: Arc<Hub>) {
    let mut sys = System::new();
    let mut tail: Option<Tail> = None;
    let mut last_pid = None;
    loop {
        sys.refresh_processes_specifics(
            ProcessesToUpdate::All,
            true,
            ProcessRefreshKind::nothing().with_exe(UpdateKind::OnlyIfNotSet),
        );
        let choice = hub.settings().game.channel;
        let found = sys
            .processes_by_exact_name(EXE.as_ref())
            .filter_map(|p| {
                let exe = p.exe()?.to_path_buf();
                let ch = channel_of(&exe);
                choice
                    .accepts(ch.as_ref().map(|c| c.0.as_str()))
                    .then(|| (p.pid().as_u32(), exe, ch))
            })
            .next();
        match found {
            Some((pid, exe, ch)) => {
                if last_pid != Some(pid) {
                    log::info!("game found: pid {pid}, {}", exe.display());
                    last_pid = Some(pid);
                    tail = ch.as_ref().map(|(_, dir)| Tail::new(dir.join("Game.log")));
                }
                let info = tail.as_mut().map(Tail::poll).unwrap_or_default();
                let link = hub.link();
                let actions = hub.client().capabilities.actions;
                let (channel, dir) = match &ch {
                    Some((c, d)) => (Some(c.clone()), Some(d.clone())),
                    None => (None, None),
                };
                let hint = hint(
                    channel.as_deref(),
                    dir.as_deref(),
                    &info,
                    link.connected,
                    actions,
                );
                hub.update_client(|c| {
                    c.running = true;
                    c.pid = Some(pid);
                    c.exe_path = Some(exe.display().to_string());
                    c.channel = channel;
                    c.version = info.version.clone();
                    c.build = info.build.clone();
                    if !link.connected || c.grpc_port.is_none() {
                        c.grpc_port = info.port;
                    }
                    c.telemetry_enabled = info.telemetry_enabled;
                    c.hint = hint;
                });
            }
            None => {
                if last_pid.take().is_some() {
                    log::info!("game process gone");
                }
                tail = None;
                let assume = hub.settings().game.assume_running;
                let connected = hub.link().connected;
                hub.update_client(|c| {
                    let caps = c.capabilities;
                    *c = scmon_model::ClientInfo {
                        running: false,
                        capabilities: if assume { caps } else { Default::default() },
                        grpc_port: if assume && connected {
                            c.grpc_port
                        } else {
                            None
                        },
                        ..Default::default()
                    };
                });
            }
        }
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
}

/// Follows Game.log as it grows; starts over when it is replaced (new session).
struct Tail {
    path: PathBuf,
    offset: u64,
    info: LogInfo,
    rest: String,
}

impl Tail {
    fn new(path: PathBuf) -> Self {
        Self {
            path,
            offset: 0,
            info: LogInfo::default(),
            rest: String::new(),
        }
    }

    fn poll(&mut self) -> LogInfo {
        let Ok(mut f) = std::fs::File::open(&self.path) else {
            return self.info.clone();
        };
        let len = f.metadata().map(|m| m.len()).unwrap_or(0);
        if len < self.offset {
            *self = Self::new(self.path.clone());
        }
        if len > self.offset && f.seek(SeekFrom::Start(self.offset)).is_ok() {
            let mut buf = Vec::new();
            // At most 8 MB per poll; the rest comes next time.
            if let Ok(n) = f.by_ref().take(8 << 20).read_to_end(&mut buf) {
                self.offset += n as u64;
                let text = String::from_utf8_lossy(&buf);
                let mut chunk = std::mem::take(&mut self.rest);
                chunk.push_str(&text);
                // Keep a trailing half line for the next poll.
                match chunk.rfind('\n') {
                    Some(i) => {
                        self.rest = chunk[i + 1..].to_string();
                        self.info.feed(&chunk[..i]);
                    }
                    None => self.rest = chunk,
                }
            }
        }
        self.info.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_game_log() {
        let mut info = LogInfo::default();
        info.feed(
            "<2026-11-26T10:00:00.000Z> Log started on Thu Nov 26\n\
             <2026-11-26T10:00:00.001Z> FileVersion: 4.10.3.13220821\n\
             <2026-11-26T10:00:01.000Z> [User CFG ] server.game.telemetry.enabled=true\n\
             <2026-11-26T10:01:00.000Z> <GameTelemetry> Local services server is running on 127.0.0.1:2942\n",
        );
        assert_eq!(info.version.as_deref(), Some("4.10.3"));
        assert_eq!(info.build.as_deref(), Some("13220821"));
        assert_eq!(info.port, Some(2942));
        assert_eq!(info.telemetry_enabled, Some(true));
    }

    #[test]
    fn grpc_server_list_410() {
        // 4.10.201 LIVE.
        let mut info = LogInfo::default();
        info.feed(
            "<2026-12-01T09:19:55.628Z>    Endpoint '127.0.0.1:2942' Secured: False\n\
             <2026-12-01T09:19:55.631Z> [Notice] <GRPC Server> Services configured: 1 [Team_OnlineTech][gRPC]\n\
             <2026-12-01T09:19:55.631Z>    [sc.game.telemetry.v1.GameTelemetryService]: 127.0.0.1:2943 [Insecure]\n",
        );
        assert_eq!(info.port, Some(2943));
    }

    #[test]
    fn branch_and_changelist() {
        let mut info = LogInfo::default();
        info.feed("Branch: sc-alpha-5.0.202\nChangelist: 13284307\n");
        assert_eq!(info.version.as_deref(), Some("5.0.202"));
        assert_eq!(info.build.as_deref(), Some("13284307"));
    }

    #[test]
    fn channels() {
        let exe = Path::new(r"C:\Games\RSI\StarCitizen\TECH-PREVIEW\Bin64\StarCitizen.exe");
        let (name, dir) = channel_of(exe).unwrap();
        assert_eq!(name, "TECH-PREVIEW");
        assert!(dir.ends_with("TECH-PREVIEW"));
    }

    #[test]
    fn user_cfg_editing() {
        let dir = std::env::temp_dir().join(format!("scmon-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("user.cfg"), "r_displayinfo = 0").unwrap();
        assert!(!user_cfg_enabled(&dir));
        enable_user_cfg(&dir).unwrap();
        enable_user_cfg(&dir).unwrap();
        let text = std::fs::read_to_string(dir.join("user.cfg")).unwrap();
        assert!(user_cfg_enabled(&dir));
        assert_eq!(text.matches("telemetry.enabled").count(), 1);
        assert!(text.starts_with("r_displayinfo = 0\r\n"));
        // An existing "off" is turned on, not left alone.
        std::fs::write(
            dir.join("user.cfg"),
            "server.game.telemetry.enabled = 0\r\nr_displayinfo = 0\r\n",
        )
        .unwrap();
        enable_user_cfg(&dir).unwrap();
        assert!(user_cfg_enabled(&dir));
        let text = std::fs::read_to_string(dir.join("user.cfg")).unwrap();
        assert_eq!(text.matches("telemetry.enabled").count(), 1);
        assert!(text.contains("r_displayinfo = 0\r\n"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn version_split() {
        assert!(is_v5(Some("LIVE"), Some("5.0.202")));
        assert!(!is_v5(Some("PTU"), Some("4.10.3")));
        assert!(is_v5(Some("PTU"), None));
    }
}
