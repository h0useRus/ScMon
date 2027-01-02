//! Finds the running game: `StarCitizen.exe`, its channel (the install folder: LIVE, PTU,
//! EPTU, TECH-PREVIEW...), and from `<channel>\Game.log` its version, build and the gRPC
//! port of the telemetry service. On Linux the game runs in Wine or Proton: its Windows path
//! is mapped into the Wine prefix ([`wine_path`]).

use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use regex::Regex;
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

use crate::gamelog::{self, Told};
use crate::hub::Hub;
use crate::shards::{Mark, mark};

const EXE: &str = "StarCitizen.exe";

/// The game's program file. Windows: the process's exe. Linux: the process is Wine's loader,
/// so the Windows path of its command line, mapped into its prefix (`WINEPREFIX` in its
/// environment, else `~/.wine`); a bare name is taken from its working folder.
fn game_exe(p: &sysinfo::Process) -> Option<PathBuf> {
    #[cfg(target_os = "linux")]
    {
        let first = p.cmd().first()?.to_string_lossy().into_owned();
        let prefix = p
            .environ()
            .iter()
            .filter_map(|v| v.to_str()?.strip_prefix("WINEPREFIX="))
            .find(|v| !v.is_empty())
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".wine")))?;
        match wine_path(&first, &prefix) {
            Some(path) => Some(path),
            None => Some(p.cwd()?.join(EXE)),
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        Some(p.exe()?.to_path_buf())
    }
}

/// A Windows path in Wine prefix `prefix` as a path of this system: `C:\a\b` is
/// `<prefix>/dosdevices/c:/a/b` (Wine's link for each drive; without it `drive_c`, and `Z:` is
/// `/`). A Unix path stays as it is; `None` for anything else (a bare name).
#[cfg(target_os = "linux")]
pub fn wine_path(path: &str, prefix: &Path) -> Option<PathBuf> {
    if path.starts_with('/') {
        return Some(PathBuf::from(path));
    }
    let mut chars = path.chars();
    let drive = chars.next()?.to_ascii_lowercase();
    if !drive.is_ascii_alphabetic() || chars.next()? != ':' {
        return None;
    }
    let rest = chars.as_str();
    let dos = prefix.join("dosdevices").join(format!("{drive}:"));
    let mut out = if dos.exists() {
        dos
    } else if drive == 'c' {
        prefix.join("drive_c")
    } else if drive == 'z' {
        PathBuf::from("/")
    } else {
        return None;
    };
    out.extend(rest.split(['\\', '/']).filter(|p| !p.is_empty()));
    Some(out)
}

/// What Game.log told so far.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LogInfo {
    pub version: Option<String>,
    pub build: Option<String>,
    pub port: Option<u16>,
    pub telemetry_enabled: Option<bool>,
    /// The shard the player is on, and since when (Unix ms).
    pub shard: Option<(String, i64)>,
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
            // 5.0: "[sc.game.telemetry.v1.GameTelemetryService]: 127.0.0.1:2942 [Insecure]"
            // (0.0.0.0 with grpc.client.server.external=1); older wording kept as well.
            r"(?:(?:server is running|listening) on\s*|GameTelemetryService\]:\s*)(?:127\.0\.0\.1|0\.0\.0\.0):(\d{2,5})",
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
            match mark(line) {
                Some(Mark::Off(_)) => self.shard = None,
                // Said twice while joining: the first time counts.
                Some(Mark::On(id, at))
                    if self
                        .shard
                        .as_ref()
                        .is_none_or(|(on, _)| on != id || line.contains("<Join PU>")) =>
                {
                    self.shard = Some((id.into(), at));
                }
                _ => {}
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

/// The value of console variable `key` in user.cfg text (`name = value`, the last one wins;
/// `;` and `--` start comments).
pub fn cfg_value(text: &str, key: &str) -> Option<String> {
    text.lines().rev().find_map(|l| {
        let l = l.trim();
        if l.starts_with(';') || l.starts_with("--") {
            return None;
        }
        let (name, value) = l.split_once('=')?;
        name.trim()
            .eq_ignore_ascii_case(key)
            .then(|| value.trim().to_string())
    })
}

/// The value of console variable `key` in the channel's user.cfg.
pub fn user_cfg_value(channel_dir: &Path, key: &str) -> Option<String> {
    let text = std::fs::read_to_string(channel_dir.join("user.cfg")).ok()?;
    cfg_value(&text, key)
}

/// `server.game.telemetry.enabled=1` is in the channel's user.cfg.
pub fn user_cfg_enabled(channel_dir: &Path) -> bool {
    user_cfg_value(channel_dir, "server.game.telemetry.enabled")
        .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"))
}

/// The passphrase set in the channel's user.cfg (`server.game.telemetry.passphrase`); none when
/// the game generated it (it is then only in the player's profile and the game's options).
pub fn user_cfg_passphrase(channel_dir: &Path) -> Option<String> {
    user_cfg_value(channel_dir, "server.game.telemetry.passphrase").filter(|p| !p.is_empty())
}

/// The service port set in the channel's user.cfg (`grpc.client.server.port`, 1024..65535).
pub fn user_cfg_port(channel_dir: &Path) -> Option<u16> {
    user_cfg_value(channel_dir, "grpc.client.server.port")?
        .parse()
        .ok()
        .filter(|p| *p >= 1024)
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

/// Hint code for the UI when telemetry does not flow (see the API docs for `hint`).
pub fn hint(
    channel_dir: Option<&Path>,
    log: &LogInfo,
    connected: bool,
    actions: Option<bool>,
    auth_rejected: bool,
) -> Option<String> {
    if auth_rejected {
        return Some("enter_passphrase".into());
    }
    if connected {
        return (actions == Some(false)).then(|| "enable_actions".into());
    }
    if log.telemetry_enabled != Some(true) && !channel_dir.is_some_and(user_cfg_enabled) {
        return Some("enable_user_cfg".into());
    }
    Some("spawn_character".into())
}

/// What [`game_exe`] reads of each process.
fn refresh_kind() -> ProcessRefreshKind {
    let kind = ProcessRefreshKind::nothing().with_exe(UpdateKind::OnlyIfNotSet);
    if cfg!(target_os = "linux") {
        kind.with_cmd(UpdateKind::OnlyIfNotSet)
            .with_environ(UpdateKind::OnlyIfNotSet)
            .with_cwd(UpdateKind::OnlyIfNotSet)
    } else {
        kind
    }
}

/// Polls every 2 s for the life of the app, and faster for a while when the link breaks: the
/// player may be leaving the game.
pub async fn run(hub: Arc<Hub>) {
    let mut sys = System::new();
    let mut tail: Option<Tail> = None;
    let mut last_pid = None;
    let mut linked = false;
    let mut broke: Option<Instant> = None;
    hub.gamelog.open();
    loop {
        sys.refresh_processes_specifics(ProcessesToUpdate::All, true, refresh_kind());
        let game = hub.settings().game;
        let choice = game.channel;
        // The simulation (scmon-mock) leaves a game that really runs alone: no wrong passphrase
        // for it, no second reader. Only while its switch can be seen: one left on must not hide
        // the game from a player.
        let simulation = game.assume_running && hub.settings().general.developer;
        let alive = !simulation
            && sys
                .processes_by_exact_name(EXE.as_ref())
                .any(|p| game_exe(p).is_some());
        hub.game_alive.store(alive, Ordering::Relaxed);
        let found = sys
            .processes_by_exact_name(EXE.as_ref())
            .filter(|_| !simulation)
            .filter_map(|p| {
                let exe = game_exe(p)?;
                let ch = channel_of(&exe);
                choice
                    .accepts(ch.as_ref().map(|c| c.0.as_str()))
                    .then(|| (p.pid().as_u32(), exe, ch))
            })
            .next();
        // One that runs all the same, when it is not the one to follow.
        let other = sys
            .processes_by_exact_name(EXE.as_ref())
            .filter(|_| !simulation && found.is_none())
            .find_map(|p| channel_of(&game_exe(p)?).map(|c| c.0));
        match found {
            Some((pid, exe, ch)) => {
                if last_pid != Some(pid) {
                    log::info!("game found: pid {pid}, {}", exe.display());
                    last_pid = Some(pid);
                    let since = sys.process(sysinfo::Pid::from_u32(pid));
                    let since = since.map_or(0, |p| p.start_time());
                    tail = ch
                        .as_ref()
                        .map(|(name, dir)| Tail::new(name, dir.join("Game.log"), since));
                }
                let info = tail.as_mut().map(|t| t.follow(&hub)).unwrap_or_default();
                let link = hub.link();
                let actions = hub.client().capabilities.actions;
                let (channel, dir) = match &ch {
                    Some((c, d)) => (Some(c.clone()), Some(d.clone())),
                    None => (None, None),
                };
                let hint = hint(
                    dir.as_deref(),
                    &info,
                    link.connected,
                    actions,
                    link.auth_rejected,
                );
                hub.update_client(|c| {
                    c.running = true;
                    c.pid = Some(pid);
                    c.exe_path = Some(exe.display().to_string());
                    c.channel = channel;
                    c.follows = Some(choice);
                    c.other_channel = None;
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
                let told = simulation.then(simulated_log).flatten();
                if told.as_ref() != tail.as_ref().map(|t| &t.path) {
                    tail = told.map(|path| Tail::new("SIMULATION", path, 0));
                }
                match &mut tail {
                    Some(tail) => _ = tail.follow(&hub),
                    None => {
                        hub.shards.set_log(None, false);
                        hub.gamelog.end();
                    }
                }
                let assume = hub.settings().game.assume_running;
                let connected = hub.link().connected;
                hub.update_client(|c| {
                    let caps = c.capabilities;
                    *c = scmon_model::ClientInfo {
                        running: false,
                        follows: Some(choice),
                        hint: other.as_ref().map(|_| "other_channel".into()),
                        other_channel: other,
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
        let hurry = broke.is_some_and(|t| t.elapsed() < Duration::from_secs(15));
        for _ in 0..if hurry && last_pid.is_some() { 1 } else { 5 } {
            tokio::time::sleep(Duration::from_millis(400)).await;
            // Sooner than the processes: some of it is urgent.
            if let Some(tail) = &mut tail {
                tail.follow(&hub);
            }
            let now = hub.link().connected;
            if std::mem::replace(&mut linked, now) && !now {
                broke = Some(Instant::now());
                break;
            }
        }
    }
}

/// A Game.log to go with the simulated game, for tests (debug builds: `SCMON_GAME_LOG`).
fn simulated_log() -> Option<PathBuf> {
    cfg!(debug_assertions)
        .then(|| std::env::var_os("SCMON_GAME_LOG").map(PathBuf::from))
        .flatten()
}

/// Follows Game.log as it grows; starts over when it is replaced (new session).
struct Tail {
    channel: String,
    path: PathBuf,
    /// When the game started, Unix s: a log last written before is of the session before (the
    /// game moves it away only a moment after its start).
    since: u64,
    /// There is more to read: what `info` says may be long over.
    behind: bool,
    offset: u64,
    info: LogInfo,
    rest: String,
    /// What was read for gamelog.rs and not given to it yet.
    told: Vec<(i64, Told)>,
    /// Read from the beginning, and gamelog.rs does not know it yet.
    begun: bool,
}

impl Tail {
    fn new(channel: &str, path: PathBuf, since: u64) -> Self {
        Self {
            channel: channel.into(),
            path,
            since,
            behind: false,
            offset: 0,
            info: LogInfo::default(),
            rest: String::new(),
            told: Vec::new(),
            begun: true,
        }
    }

    /// Reads on and gives the hub what is new.
    fn follow(&mut self, hub: &Hub) -> LogInfo {
        let info = self.poll();
        hub.shards.set_log(info.shard.clone(), self.behind);
        if std::mem::take(&mut self.begun) {
            hub.gamelog.begin(&self.channel);
        }
        gamelog::follow(hub, std::mem::take(&mut self.told), self.behind);
        info
    }

    fn poll(&mut self) -> LogInfo {
        let Ok(mut f) = std::fs::File::open(&self.path) else {
            return self.info.clone();
        };
        let meta = f.metadata().ok();
        let len = meta.as_ref().map_or(0, |m| m.len());
        let written = meta
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs());
        // The two clocks may differ a little.
        if written.is_some_and(|w| w + 2 < self.since) {
            return self.info.clone();
        }
        if len < self.offset {
            *self = Self::new(&self.channel, self.path.clone(), self.since);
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
                        self.told
                            .extend(chunk[..i].lines().filter_map(gamelog::read));
                    }
                    None => self.rest = chunk,
                }
            }
        }
        self.behind = self.offset < len;
        self.info.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_log_of_the_session_before_is_not_read() {
        let path = std::env::temp_dir().join(format!("scmon-tail-{}.log", std::process::id()));
        let line = "<2026-12-20T10:25:21.210Z> <Join PU> shard[pub_apse2a_13459838_040] x\n";
        std::fs::write(&path, line).unwrap();
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();
        assert!(
            Tail::new("LIVE", path.clone(), now + 60)
                .poll()
                .shard
                .is_none()
        );
        let mut tail = Tail::new("LIVE", path.clone(), now);
        assert!(tail.poll().shard.is_some() && !tail.behind);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn a_long_log_is_read_in_parts() {
        let path = std::env::temp_dir().join(format!("scmon-long-{}.log", std::process::id()));
        std::fs::write(&path, "0123456789abcde\n".repeat((8 << 16) + 1)).unwrap();
        let mut tail = Tail::new("LIVE", path.clone(), 0);
        tail.poll();
        assert!(tail.behind);
        tail.poll();
        assert!(!tail.behind);
        let _ = std::fs::remove_file(&path);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn maps_wine_paths_into_the_prefix() {
        let prefix = std::env::temp_dir().join(format!("scmon-wine-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&prefix);
        let exe =
            r"C:\Program Files\Roberts Space Industries\StarCitizen\LIVE\Bin64\StarCitizen.exe";
        // No dosdevices: C: is drive_c.
        let path = wine_path(exe, &prefix).unwrap();
        assert_eq!(
            path,
            prefix.join("drive_c/Program Files/Roberts Space Industries/StarCitizen/LIVE/Bin64/StarCitizen.exe")
        );
        let (channel, dir) = channel_of(&path).unwrap();
        assert_eq!(channel, "LIVE");
        assert!(dir.ends_with("StarCitizen/LIVE"));
        // A drive Wine links in dosdevices (a game on another disk).
        std::fs::create_dir_all(prefix.join("dosdevices/d:")).unwrap();
        assert_eq!(
            wine_path(r"d:\Games\StarCitizen\PTU\Bin64\StarCitizen.exe", &prefix).unwrap(),
            prefix.join("dosdevices/d:/Games/StarCitizen/PTU/Bin64/StarCitizen.exe")
        );
        assert_eq!(
            wine_path("Z:/home/u/sc/LIVE/Bin64/StarCitizen.exe", &prefix).unwrap(),
            PathBuf::from("/home/u/sc/LIVE/Bin64/StarCitizen.exe")
        );
        assert_eq!(
            wine_path("/home/u/sc/LIVE/Bin64/StarCitizen.exe", &prefix).unwrap(),
            PathBuf::from("/home/u/sc/LIVE/Bin64/StarCitizen.exe")
        );
        assert_eq!(wine_path("StarCitizen.exe", &prefix), None);
        assert_eq!(wine_path(r"Q:\x.exe", &prefix), None);
        let _ = std::fs::remove_dir_all(&prefix);
    }

    #[test]
    fn parses_game_log() {
        let mut info = LogInfo::default();
        info.feed(
            "<2026-11-26T10:00:00.000Z> Log started on Thu Nov 26\n\
             <2026-11-26T10:00:00.001Z> FileVersion: 5.0.205.13468618\n\
             <2026-11-26T10:00:01.000Z> [User CFG ] server.game.telemetry.enabled=true\n\
             <2026-11-26T10:01:00.000Z> <GameTelemetry> Local services server is running on 127.0.0.1:2942\n",
        );
        assert_eq!(info.version.as_deref(), Some("5.0.205"));
        assert_eq!(info.build.as_deref(), Some("13468618"));
        assert_eq!(info.port, Some(2942));
        assert_eq!(info.telemetry_enabled, Some(true));
    }

    #[test]
    fn the_shard_from_the_log() {
        let mut info = LogInfo::default();
        info.feed(
            "<2026-12-20T10:26:23.207Z> [Notice] <Join PU> address[1.2.3.4] port[64322] shard[pub_apse2a_13459838_040] locationId[1]\n\
             <2026-12-20T10:26:23.433Z> [Notice] <Update Shard Id> New Shard Id: pub_apse2a_13459838_040. Old Shard Id [Team_OnlineTech]\n",
        );
        let (id, at) = info.shard.clone().unwrap();
        assert_eq!(id, "pub_apse2a_13459838_040");
        assert_eq!(at % 60_000, 23_207);
        info.feed("<2026-12-20T11:53:39.871Z> [CSessionManager::RequestFrontEnd] Started - RequestFrontEndReason=\"OnLobbyPostGameUnload\"!\n");
        assert_eq!(info.shard, None);
    }

    #[test]
    fn port_from_live_5_0_log() {
        let mut info = LogInfo::default();
        info.feed(
            "<2026-12-19T06:09:00.541Z> [Notice] <Register Service> Service 'sc.game.telemetry.v1.GameTelemetryService' registered [Team_OnlineTech][gRPC]\n\
             <2026-12-19T06:09:00.541Z>    Endpoint '127.0.0.1:2943' Secured: False\n\
             <2026-12-19T06:09:00.545Z>    [sc.game.telemetry.v1.GameTelemetryService]: 127.0.0.1:2943 [Insecure]\n\
             <2026-12-19T06:09:00.545Z>    127.0.0.1/8 Loopback\n",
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
        // Built from parts: the same test on Windows and Linux (Wine's path mapped).
        let exe: PathBuf = ["Games", "RSI", "StarCitizen", "TECH-PREVIEW", "Bin64", EXE]
            .iter()
            .collect();
        let (name, dir) = channel_of(&exe).unwrap();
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
    fn user_cfg_values() {
        let text = "; server.game.telemetry.passphrase = commented\r\n\
                    Server.Game.Telemetry.Passphrase =  pilot-vanguard \r\n\
                    grpc.client.server.port=2950\r\n\
                    server.game.telemetry.enabled = 1\r\n";
        assert_eq!(
            cfg_value(text, "server.game.telemetry.passphrase").as_deref(),
            Some("pilot-vanguard")
        );
        assert_eq!(
            cfg_value(text, "grpc.client.server.port").as_deref(),
            Some("2950")
        );
        assert_eq!(
            cfg_value(text, "server.game.telemetry.debug.displayinfo"),
            None
        );
        assert_eq!(cfg_value("a = 1\na = 2", "a").as_deref(), Some("2"));
    }

    #[test]
    fn passphrase_hint_first() {
        let log = LogInfo {
            version: Some("5.0.4".into()),
            ..LogInfo::default()
        };
        let h = |connected, auth| hint(None, &log, connected, None, auth);
        assert_eq!(h(false, true).as_deref(), Some("enter_passphrase"));
        assert_eq!(h(true, false), None);
        assert_eq!(h(false, false).as_deref(), Some("enable_user_cfg"));
    }
}
