//! The shards the player was on (`/session/shards`): when, how long, and how the server and the
//! connection were, measured on a thread of its own and kept in `shards.json` next to the
//! settings. Written when a shard is joined or left, and every minute between. The shard is
//! known from the game's telemetry and from its log, which also has the visits from before ScMon.
//! The game sends a shard's friendly name only for a moment while joining: it is remembered.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, UNIX_EPOCH};

use scmon_model::{GameState, Network, ShardVisit, Stat, days_from_civil};
use serde::{Deserialize, Serialize};

use crate::hub::Hub;

const FILE: &str = "shards.json";
/// How often the telemetry is looked at (the name is there for about a second).
const EVERY: Duration = Duration::from_millis(250);
const SAVE: Duration = Duration::from_secs(60);
/// The shard unknown for this long, ms: the visit is over.
const GONE: i64 = 10_000;
/// Back on the same shard within this, ms, with no log to tell: the same visit (ScMon restarted).
const BACK: i64 = 5 * 60_000;
/// Two times of joining closer than this, ms, are the same one.
const SAME: i64 = 60_000;
/// The game's own shard while the player is in its menus: no server, never a visit.
const MENUS: &str = "local_shard";
/// Visits kept.
const KEEP: usize = 1000;
/// The game moves its last log to the backups as it starts: they are read this much later.
const LOGS_AFTER: Duration = Duration::from_secs(60);

#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    /// Names the game sent, by shard id.
    names: BTreeMap<String, String>,
    /// Oldest first, each with the time it was last seen as `left_unix_ms`.
    visits: Vec<ShardVisit>,
    /// Game folders whose old logs were read, up to the last one's time (Unix ms).
    logs: BTreeMap<String, i64>,
}

#[derive(Default)]
struct Inner {
    saved: Saved,
    /// The player is on the shard of the last visit.
    on: bool,
    /// The server's hitch counter at the last look.
    hitches: Option<u32>,
    /// What Game.log says: the shard and when it was joined.
    log: Option<(String, i64)>,
    /// Game.log is still being read: what it says so far may be long over.
    behind: bool,
}

#[derive(Default)]
pub struct State(Mutex<Inner>);

/// What there is to know at one moment.
#[derive(Debug, Default)]
struct Look<'a> {
    shard: Option<&'a str>,
    /// When it was joined, from the log.
    joined: Option<i64>,
    /// On the loading screen too: the connection to the server is up by then.
    net: Option<&'a Network>,
}

impl<'a> Look<'a> {
    /// `sent`: the shard the telemetry has the player on. While one is joined or left (`loading`)
    /// it may be another than the log's, or none; what is measured then is not surely of the
    /// log's shard.
    fn new(
        log: Option<&'a (String, i64)>,
        sent: Option<&'a str>,
        net: Option<&'a Network>,
        loading: bool,
    ) -> Self {
        let shard = log
            .map(|(id, _)| id.as_str())
            .or(sent.filter(|id| *id != MENUS));
        Look {
            shard,
            joined: log.map(|(_, at)| *at),
            net: net.filter(|_| sent == shard || sent.is_none() && !loading),
        }
    }
}

impl State {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What Game.log says now (none: no game, or in its menu); `behind`: not read to its end.
    pub fn set_log(&self, shard: Option<(String, i64)>, behind: bool) {
        let mut s = self.lock();
        s.log = shard.filter(|_| !behind);
        s.behind = behind;
    }

    /// The shard Game.log has the player on.
    pub fn logged(&self) -> Option<String> {
        self.lock().log.as_ref().map(|(id, _)| id.clone())
    }

    /// The friendly name of a shard, from the game or the players' list.
    pub fn name(&self, id: &str) -> Option<String> {
        self.lock().name(id)
    }

    /// The last `limit` visits, the newest first.
    pub fn visits(&self, limit: usize) -> Vec<ShardVisit> {
        let s = self.lock();
        let newest = s.saved.visits.iter().rev().take(limit).enumerate();
        newest
            .map(|(i, v)| ShardVisit {
                name: s.name(&v.shard_id),
                left_unix_ms: v.left_unix_ms.filter(|_| !(i == 0 && s.on)),
                ..v.clone()
            })
            .collect()
    }

    /// Writes the file; before ScMon ends.
    pub fn save(&self) {
        // The lock is held while writing: no older state over a newer one.
        let s = self.lock();
        if s.saved != Saved::default()
            && let Err(e) = write(&s.saved)
        {
            log::warn!("{FILE}: {e}");
        }
    }
}

impl Inner {
    fn name(&self, id: &str) -> Option<String> {
        if id == MENUS {
            return Some("Menus".into());
        }
        let own = self.saved.names.get(id).map(String::as_str);
        own.or_else(|| listed(id)).map(str::to_string)
    }

    /// Takes in one look; true: the file is to be written now.
    fn step(&mut self, look: &Look, now: i64) -> bool {
        let Some(id) = look.shard else {
            let seen = self.saved.visits.last().and_then(|v| v.left_unix_ms);
            if self.on && seen.is_none_or(|t| now - t > GONE) {
                self.on = false;
                return true;
            }
            return false;
        };
        let started = !(self.on && self.goes_on(id, look.joined, i64::MAX, now));
        if started {
            self.hitches = None;
            // Taken up again after a restart of ScMon.
            if !self.goes_on(id, look.joined, BACK, now) {
                let visits = &mut self.saved.visits;
                visits.push(ShardVisit {
                    shard_id: id.into(),
                    joined_unix_ms: look.joined.unwrap_or(now),
                    ..Default::default()
                });
                let over = visits.len().saturating_sub(KEEP);
                visits.drain(..over);
            }
            self.on = true;
        }
        let Some(visit) = self.saved.visits.last_mut() else {
            return false;
        };
        visit.left_unix_ms = Some(now);
        // Noticed only after it was joined.
        if let Some(j) = look.joined {
            visit.joined_unix_ms = visit.joined_unix_ms.min(j);
        }
        if let Some(net) = look.net {
            measure(visit, net, &mut self.hitches);
        }
        started
    }

    /// Whether being on shard `id` belongs to the last visit, seen within `within` ms.
    fn goes_on(&self, id: &str, joined: Option<i64>, within: i64, now: i64) -> bool {
        self.saved.visits.last().is_some_and(|v| {
            v.shard_id == id
                && match joined {
                    // Joined again since then?
                    Some(j) => j <= v.joined_unix_ms + SAME && self.reaches(v, j),
                    None => now - v.left_unix_ms.unwrap_or(v.joined_unix_ms) <= within,
                }
        })
    }

    /// The visit that began at `j` was seen by the one recorded: not an earlier one of a shard
    /// left since.
    fn reaches(&self, v: &ShardVisit, j: i64) -> bool {
        v.left_unix_ms.is_none_or(|left| j <= left)
    }

    fn learn(&mut self, id: &str, name: &str) -> bool {
        let name = name.trim();
        if id.is_empty() || id == MENUS || name.is_empty() || name.len() > 80 {
            return false;
        }
        if self.name(id).as_deref() == Some(name) {
            return false;
        }
        self.saved.names.insert(id.into(), name.into());
        true
    }

    /// Adds the visits of old logs that are not known yet; one ScMon saw only a part of gets its
    /// whole length.
    fn add_old(&mut self, folder: &str, old: Vec<ShardVisit>, read_to: i64) {
        let mut known = std::mem::take(&mut self.saved.visits);
        // The visit going on is the log's of now.
        let over = known.len() - usize::from(self.on && !known.is_empty());
        for o in &old {
            let same = |k: &ShardVisit| {
                k.shard_id == o.shard_id && (k.joined_unix_ms - o.joined_unix_ms).abs() <= SAME
            };
            let Some(i) = known[..over].iter().position(same) else {
                continue;
            };
            let next = known.get(i + 1).map_or(i64::MAX, |n| n.joined_unix_ms);
            let k = &mut known[i];
            k.joined_unix_ms = k.joined_unix_ms.min(o.joined_unix_ms);
            k.left_unix_ms = k.left_unix_ms.max(o.left_unix_ms.map(|l| l.min(next)));
        }
        let end = |v: &ShardVisit| v.left_unix_ms.unwrap_or(v.joined_unix_ms);
        let fresh = old.into_iter().filter(|o| {
            !known
                .iter()
                .any(|k| o.joined_unix_ms <= end(k) && k.joined_unix_ms <= end(o))
                // The visit going on stays the last one.
                && known.last().is_none_or(|k| !self.on || o.joined_unix_ms < k.joined_unix_ms)
        });
        let mut all: Vec<ShardVisit> = fresh.collect();
        all.extend(known);
        all.sort_by_key(|v| v.joined_unix_ms);
        let over = all.len().saturating_sub(KEEP);
        all.drain(..over);
        self.saved.visits = all;
        self.saved.logs.insert(folder.into(), read_to);
    }
}

/// Adds one measurement. A server that does not answer yet (0) is none.
fn measure(v: &mut ShardVisit, n: &Network, last: &mut Option<u32>) {
    // Floats without a value come as the largest one.
    let some = |x: Option<f32>| x.filter(|x| (0.0..1e6).contains(x)).map(f64::from);
    if let Some(fps) = some(n.server_fps).filter(|f| *f > 0.0) {
        Stat::add(&mut v.server_fps, fps);
        let frame = 1000.0 / fps;
        Stat::add_range(
            &mut v.server_frame_ms,
            some(n.server_min_frame_time_ms)
                .filter(|m| *m > 0.0)
                .unwrap_or(frame),
            frame,
            some(n.server_max_frame_time_ms).unwrap_or(frame),
        );
        if let Some(now) = n.server_hitch_count {
            // How the game counts is not documented: whether it goes on or starts over, each step
            // up is new ones.
            let more = last.map_or(0, |l| now.saturating_sub(l));
            v.server_hitches = Some(v.server_hitches.unwrap_or(0).saturating_add(more));
            *last = Some(now);
        }
    }
    if let Some(ping) = some(n.ping_ms).filter(|p| *p > 0.0) {
        Stat::add(&mut v.ping_ms, ping);
        if let Some(loss) = some(n.packet_loss_ratio) {
            Stat::add(&mut v.packet_loss_ratio, loss);
        }
    }
    // Nothing at all: not connected yet.
    if let Some(b) = n.bits_per_second_in.filter(|b| *b > 0) {
        Stat::add(&mut v.bits_per_second_in, f64::from(b));
    }
    if let Some(b) = n.bits_per_second_out.filter(|b| *b > 0) {
        Stat::add(&mut v.bits_per_second_out, f64::from(b));
    }
}

/// The name in the players' list (shards/names.txt).
fn listed(id: &str) -> Option<&'static str> {
    include_str!("shards/names.txt")
        .lines()
        .filter(|l| !l.starts_with('#'))
        .find_map(|l| l.split_once(' ').filter(|(i, _)| *i == id))
        .map(|(_, name)| name.trim())
}

fn path() -> Option<PathBuf> {
    crate::settings::data_dir().map(|d| d.join(FILE))
}

/// The file; nothing if there is none yet. An error: it is there and cannot be read now.
fn read(path: &Path) -> std::io::Result<Saved> {
    let text = match std::fs::read(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Saved::default()),
        text => text?,
    };
    Ok(serde_json::from_slice(&text).unwrap_or_else(|e| {
        log::warn!("{FILE} is invalid, kept as shards.bad.json: {e}");
        let _ = std::fs::copy(path, path.with_extension("bad.json"));
        Saved::default()
    }))
}

/// Loads the file. One that is locked is waited for: a history begun without it would be
/// written over it.
fn load(hub: &Hub) {
    let Some(path) = path() else {
        return;
    };
    let mut told = false;
    loop {
        match read(&path) {
            Ok(mut saved) => {
                // 0.5.0 recorded them.
                saved.visits.retain(|v| v.shard_id != MENUS);
                hub.shards.lock().saved = saved;
                return;
            }
            Err(e) if !told => {
                log::warn!("{FILE} cannot be read, nothing is recorded until it can: {e}");
                told = true;
            }
            Err(_) => {}
        }
        std::thread::sleep(Duration::from_secs(2));
    }
}

/// The whole file at once (temp file + rename), so a crash never leaves half of it.
fn write(saved: &Saved) -> Result<(), String> {
    let path = path().ok_or("no settings folder")?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let text = serde_json::to_string(saved).map_err(|e| e.to_string())?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &path).map_err(|e| e.to_string())
}

/// Starts the thread, which loads the file first.
pub fn start(hub: Arc<Hub>) {
    let spawned = std::thread::Builder::new()
        .name("shards".into())
        .spawn(move || watch(&hub));
    if let Err(e) = spawned {
        log::error!("the shards' thread: {e}");
    }
}

fn watch(hub: &Arc<Hub>) {
    load(hub);
    let mut written = Instant::now();
    // The running game's folder, since when, and whether its old logs were read.
    let mut game: Option<(PathBuf, Instant, bool)> = None;
    loop {
        std::thread::sleep(EVERY);
        let now = crate::now_ms();
        let write = {
            let snap = hub.snapshot.read().unwrap_or_else(PoisonError::into_inner);
            let frame = snap.game.as_ref().filter(|g| g.fresh()).map(|g| &g.value);
            let session = crate::map::session(frame, None);
            let net = frame
                .and_then(|g| g.debug.as_ref())
                .and_then(crate::map::network);
            drop(snap);
            let mut s = hub.shards.lock();
            let sent = session.shard_id.as_deref().filter(|id| !id.is_empty());
            let learned = match (sent, &session.shard_name) {
                (Some(id), Some(name)) => s.learn(id, name),
                _ => false,
            };
            let log = s.log.clone();
            let look = match (session.state, &log) {
                (GameState::FrontEnd, _) => Look::default(),
                (state, log) => {
                    Look::new(log.as_ref(), sent, net.as_ref(), state != GameState::InGame)
                }
            };
            let changed = !s.behind && s.step(&look, now);
            changed || learned || (s.on && written.elapsed() >= SAVE)
        };
        if write {
            hub.shards.save();
            written = Instant::now();
        }
        old_logs(hub, &mut game);
    }
}

/// Reads the running game's old logs, once per start of it and not during that start.
fn old_logs(hub: &Arc<Hub>, game: &mut Option<(PathBuf, Instant, bool)>) {
    let exe = {
        let client = hub.client.read().unwrap_or_else(PoisonError::into_inner);
        client.exe_path.clone().filter(|_| client.running)
    };
    let dir = exe.and_then(|e| crate::detect::channel_of(Path::new(&e)));
    let Some((_, dir)) = dir else {
        *game = None;
        return;
    };
    match game {
        Some((d, since, read)) if *d == dir => {
            if *read || since.elapsed() < LOGS_AFTER {
                return;
            }
            *read = true;
            let hub = hub.clone();
            // Hundreds of megabytes the first time: beside the measuring.
            let spawned = std::thread::Builder::new()
                .name("old-logs".into())
                .spawn(move || {
                    let folder = dir.display().to_string();
                    let from = hub.shards.lock().saved.logs.get(&folder).copied();
                    let (old, to) = read_logs(&dir.join("logbackups"), from.unwrap_or(0));
                    hub.shards.lock().add_old(&folder, old, to);
                    hub.shards.save();
                });
            if let Err(e) = spawned {
                log::warn!("the old logs' thread: {e}");
            }
        }
        _ => *game = Some((dir, Instant::now(), false)),
    }
}

/// The visits in the logs of `dir` changed after `from` (Unix ms), and the last one's time.
fn read_logs(dir: &Path, from: i64) -> (Vec<ShardVisit>, i64) {
    let mut out = Vec::new();
    let mut to = from;
    let Ok(entries) = std::fs::read_dir(dir) else {
        return (out, to);
    };
    for e in entries.flatten() {
        let changed = e
            .metadata()
            .ok()
            .filter(|m| m.is_file())
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as i64);
        let Some(changed) = changed.filter(|t| *t > from) else {
            continue;
        };
        if let Ok(f) = std::fs::File::open(e.path()) {
            to = to.max(changed);
            out.extend(visits_in(BufReader::new(f)));
        }
    }
    (out, to)
}

/// The visits in one log; one the log ends in lasts until its last line.
fn visits_in(mut log: impl BufRead) -> Vec<ShardVisit> {
    let mut out: Vec<ShardVisit> = Vec::new();
    let mut open = false;
    let mut last = None;
    let mut line = Vec::new();
    let close = |out: &mut Vec<ShardVisit>, at: i64| {
        if let Some(v) = out.last_mut() {
            v.left_unix_ms = Some(at.max(v.joined_unix_ms));
        }
    };
    while log.read_until(b'\n', &mut line).is_ok_and(|n| n > 0) {
        let text = String::from_utf8_lossy(&line);
        last = line_time(&text).or(last);
        match mark(&text) {
            Some(Mark::On(id, at)) if !open || out.last().is_none_or(|v| v.shard_id != id) => {
                if open {
                    close(&mut out, at);
                }
                out.push(ShardVisit {
                    shard_id: id.into(),
                    joined_unix_ms: at,
                    ..Default::default()
                });
                open = true;
            }
            Some(Mark::Off(at)) if open => {
                close(&mut out, at);
                open = false;
            }
            _ => {}
        }
        line.clear();
    }
    if open && let Some(at) = last {
        close(&mut out, at);
    }
    out
}

/// What a line of Game.log says about the shard.
#[derive(Debug, PartialEq)]
pub enum Mark<'a> {
    /// On this shard, since (Unix ms).
    On(&'a str, i64),
    /// Back in the menu, or the game closes.
    Off(i64),
}

pub fn mark(line: &str) -> Option<Mark<'_>> {
    let between = |from: &str, to: &[char]| {
        let rest = &line[line.find(from)? + from.len()..];
        let id = rest[..rest.find(to).unwrap_or(rest.len())].trim_end_matches('.');
        (!id.is_empty()).then_some(id)
    };
    let id = if line.contains("<Join PU>") {
        between("shard[", &[']'])
    } else if line.contains("<Update Shard Id>") {
        between("New Shard Id: ", &[' ', '\r', '\n'])
    } else if line.contains("RequestFrontEnd] Started") || line.contains("<SystemQuit>") {
        return line_time(line).map(Mark::Off);
    } else {
        None
    };
    let (id, at) = (id?, line_time(line)?);
    Some(if id == MENUS {
        Mark::Off(at)
    } else {
        Mark::On(id, at)
    })
}

/// The time a line begins with: `<2026-12-29T11:50:17.946Z>`, Unix ms.
pub fn line_time(line: &str) -> Option<i64> {
    let t = line.strip_prefix('<')?.get(..24)?;
    let b = t.as_bytes();
    if b[10] != b'T' || b[23] != b'Z' {
        return None;
    }
    let n = |r: std::ops::Range<usize>| t.get(r)?.parse::<i64>().ok();
    let days = days_from_civil(n(0..4)?, n(5..7)? as u32, n(8..10)? as u32);
    let secs = days * 86_400 + n(11..13)? * 3600 + n(14..16)? * 60 + n(17..19)?;
    Some(secs * 1000 + n(20..23)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "pub_apse2a_13459838_020";
    const B: &str = "pub_euw1b_13459838_090";

    fn on(id: &str) -> Look<'_> {
        Look {
            shard: Some(id),
            ..Default::default()
        }
    }

    #[test]
    fn a_visit_ends_when_the_shard_changes() {
        let mut s = Inner::default();
        assert!(s.step(&on(A), 1_000), "written when joined");
        let net = Network {
            server_fps: Some(10.0),
            server_min_frame_time_ms: Some(80.0),
            server_max_frame_time_ms: Some(150.0),
            server_hitch_count: Some(4),
            ping_ms: Some(20.0),
            packet_loss_ratio: Some(0.01),
            ..Default::default()
        };
        let mut look = on(A);
        look.net = Some(&net);
        assert!(!s.step(&look, 2_000));
        let later = Network {
            server_fps: Some(20.0),
            server_hitch_count: Some(6),
            ping_ms: Some(f32::MAX),
            ..net.clone()
        };
        look.net = Some(&later);
        s.step(&look, 3_000);
        assert!(s.step(&on(B), 4_000));
        let v = &s.saved.visits[0];
        assert_eq!((v.joined_unix_ms, v.left_unix_ms), (1_000, Some(3_000)));
        let fps = v.server_fps.unwrap();
        assert_eq!((fps.min, fps.avg, fps.max), (10.0, 15.0, 20.0));
        let frame = v.server_frame_ms.unwrap();
        assert_eq!((frame.min, frame.max), (50.0, 150.0));
        assert_eq!(v.server_hitches, Some(2));
        assert_eq!(v.ping_ms.unwrap().samples, 1, "no value is not counted");
        assert_eq!(s.saved.visits.len(), 2);
        // Unknown for a moment: still there. For longer: over, at the time it was last seen.
        assert!(!s.step(&Look::default(), 10_000) && s.on);
        assert!(s.step(&Look::default(), 15_000) && !s.on);
        assert_eq!(s.saved.visits[1].left_unix_ms, Some(4_000));
    }

    #[test]
    fn the_menus_are_no_visit() {
        let net = Network {
            ping_ms: Some(20.0),
            ..Default::default()
        };
        let mut s = Inner::default();
        assert!(!s.step(&Look::new(None, Some(MENUS), Some(&net), true), 1_000));
        assert!(s.saved.visits.is_empty());
        // Joined, still loading.
        s.step(&Look::new(None, Some(A), Some(&net), true), 2_000);
        assert_eq!(s.saved.visits[0].ping_ms.unwrap().avg, 20.0);
        // Back in the menus: over.
        s.step(
            &Look::new(None, Some(MENUS), Some(&net), true),
            2_000 + GONE + 1,
        );
        assert!(!s.on && s.saved.visits.len() == 1);
        assert_eq!(s.saved.visits[0].left_unix_ms, Some(2_000));
        assert!(!s.learn(MENUS, "x"), "it has its name");
    }

    #[test]
    fn a_shard_gets_only_its_own_measurements() {
        let net = Network::default();
        let log = (A.to_string(), 5);
        let measured = |sent, loading| {
            let look = Look::new(Some(&log), sent, Some(&net), loading);
            assert_eq!((look.shard, look.joined), (Some(A), Some(5)));
            look.net.is_some()
        };
        assert!(measured(Some(A), true) && measured(None, false));
        assert!(!measured(None, true) && !measured(Some(MENUS), true));
        assert!(!measured(Some(B), false));
        assert_eq!(Look::new(None, Some(B), None, true).shard, Some(B));
        let left = "<2026-12-20T10:26:23.433Z> <Update Shard Id> New Shard Id: local_shard. Old";
        assert!(matches!(mark(left), Some(Mark::Off(_))));
        // Not connected yet.
        let mut v = ShardVisit::default();
        let silent = Network {
            ping_ms: Some(0.0),
            bits_per_second_in: Some(0),
            bits_per_second_out: Some(0),
            ..Default::default()
        };
        measure(&mut v, &silent, &mut None);
        assert_eq!(v, ShardVisit::default());
    }

    #[test]
    fn a_restart_goes_on_with_the_visit() {
        let mut s = Inner::default();
        s.step(&on(A), 1_000);
        s.on = false;
        s.step(&on(A), 60_000);
        assert_eq!(s.saved.visits.len(), 1);
        s.on = false;
        s.step(&on(A), 60_000 + BACK + 1);
        assert_eq!(s.saved.visits.len(), 2, "much later: another one");

        // The log knows when it was joined, however long ScMon was away.
        let logged = |at| Look {
            joined: Some(at),
            ..on(A)
        };
        let mut s = Inner::default();
        s.step(&on(A), 100_000);
        s.step(&logged(40_000), 101_000);
        assert_eq!(s.saved.visits.len(), 1);
        assert_eq!(s.saved.visits[0].joined_unix_ms, 40_000);
        s.on = false;
        s.step(&logged(40_000), 9_000_000);
        assert_eq!(s.saved.visits.len(), 1);
        // Joined again.
        s.step(&logged(9_500_000), 9_501_000);
        assert_eq!(s.saved.visits.len(), 2);
    }

    #[test]
    fn names_are_remembered() {
        let mut s = Inner::default();
        assert_eq!(s.name(A).as_deref(), Some("organized_geocentric"), "listed");
        assert!(!s.learn(A, "organized_geocentric"), "nothing new");
        assert!(s.learn(A, "punctual_landing") && !s.learn(A, "punctual_landing"));
        assert_eq!(s.name(A).as_deref(), Some("punctual_landing"));
        assert!(!s.learn(B, " "));
        assert_eq!(s.name("pub_apse2a_1_010"), None);
        assert_eq!(s.name("local_shard").as_deref(), Some("Menus"));
    }

    #[test]
    fn the_players_list_is_well_formed() {
        let lines = include_str!("shards/names.txt")
            .lines()
            .filter(|l| !l.starts_with('#'));
        let mut n = 0;
        for l in lines {
            let (id, name) = l.split_once(' ').expect(l);
            assert!(scmon_model::ShardId::parse(id).is_some(), "{l}");
            assert!(!name.is_empty() && !name.contains(' '), "{l}");
            n += 1;
        }
        assert_eq!(n, 62);
    }

    const LOG: &str = "<2026-12-20T10:24:46.475Z> [CSessionManager::RequestFrontEnd] Started - RequestFrontEndReason=\"ProcessBootRequest\"!\r\n\
        <2026-12-20T10:25:21.210Z> [Notice] <Join PU> address[1.2.3.4] port[64374] shard[pub_apse2a_13459838_040] locationId[1] [Matchmaking]\r\n\
        <2026-12-20T10:25:51.267Z> [CSessionManager::RequestFrontEnd] Started - RequestFrontEndReason=\"OnLobbyPostGameUnload\"!\r\n\
        <2026-12-20T10:26:23.207Z> [Notice] <Join PU> address[1.2.3.4] port[64322] shard[pub_apse2a_13459838_040] locationId[1] [Matchmaking]\r\n\
        <2026-12-20T10:26:23.433Z> [Notice] <Update Shard Id> New Shard Id: pub_apse2a_13459838_040. Old Shard Id [Team_OnlineTech]\r\n\
        no time here\r\n\
        <2026-12-20T11:26:23.207Z> the last line\r\n";

    #[test]
    fn old_logs_have_the_visits() {
        let v = visits_in(LOG.as_bytes());
        assert_eq!(v.len(), 2);
        let long: Vec<i64> = v
            .iter()
            .map(|v| v.left_unix_ms.unwrap() - v.joined_unix_ms)
            .collect();
        assert_eq!(long, [30_057, 3_600_000]);
        assert_eq!(v[1].shard_id, "pub_apse2a_13459838_040");
        let days = days_from_civil(2026, 12, 20);
        assert_eq!(
            line_time("<2026-12-20T00:00:01.005Z> x"),
            Some(days * 86_400_000 + 1_005)
        );
        assert_eq!(line_time("<2026-12-20>"), None);
        assert_eq!(line_time("<ééééééééééééééééééé"), None);
    }

    /// The logs of a real game: `SCMON_LOGS=<channel>/logbackups`.
    #[test]
    #[ignore]
    fn real_logs() {
        let dir = std::env::var("SCMON_LOGS").expect("SCMON_LOGS");
        let start = Instant::now();
        let (mut visits, to) = read_logs(Path::new(&dir), 0);
        visits.sort_by_key(|v| v.joined_unix_ms);
        println!("{} visits, {:?}", visits.len(), start.elapsed());
        for v in visits.iter().rev().take(8) {
            let min = (v.left_unix_ms.unwrap() - v.joined_unix_ms) / 60_000;
            println!("{} {} {min} min", v.joined_unix_ms, v.shard_id);
        }
        assert!(
            visits
                .iter()
                .all(|v| v.left_unix_ms >= Some(v.joined_unix_ms))
        );
        assert!(read_logs(Path::new(&dir), to).0.is_empty(), "read once");
    }

    #[test]
    fn old_visits_come_once_and_before_the_present_one() {
        let old = visits_in(LOG.as_bytes());
        let (first, second) = (old[0].joined_unix_ms, old[1].joined_unix_ms);
        let mut s = Inner::default();
        // Recorded by ScMon itself, a little after it was joined.
        s.step(&on("pub_apse2a_13459838_040"), second + 500);
        s.add_old("LIVE", old.clone(), 7);
        let at: Vec<i64> = s.saved.visits.iter().map(|v| v.joined_unix_ms).collect();
        assert_eq!(at, [first, second + 500], "the one going on is left alone");
        // ScMon ended before the player left: the log knows how long it was.
        s.on = false;
        s.add_old("LIVE", old.clone(), 8);
        let v = &s.saved.visits[1];
        assert_eq!(v.joined_unix_ms, second);
        assert_eq!(v.left_unix_ms, old[1].left_unix_ms);
        s.add_old("LIVE", old, 8);
        assert_eq!(s.saved.visits.len(), 2);
        assert_eq!(s.saved.logs["LIVE"], 8);
    }

    #[test]
    fn a_locked_file_is_no_empty_one() {
        let dir = std::env::temp_dir().join(format!("scmon-shards-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(read(&dir.join("none.json")).unwrap(), Saved::default());
        assert!(read(&dir).is_err(), "there, but not readable");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_log_not_read_to_its_end_says_nothing() {
        let s = State::default();
        s.set_log(Some((A.into(), 5)), true);
        assert!(s.logged().is_none() && s.lock().behind);
        s.set_log(Some((A.into(), 5)), false);
        assert_eq!(s.logged().as_deref(), Some(A));
    }

    #[test]
    fn the_file_round_trips() {
        let mut s = Inner::default();
        s.step(&on(A), 5);
        s.learn(A, "x_y");
        let text = serde_json::to_string(&s.saved).unwrap();
        assert_eq!(serde_json::from_str::<Saved>(&text).unwrap(), s.saved);
        // One of a later or earlier version, with other fields.
        assert!(
            serde_json::from_str::<Saved>("{\"new\":1,\"visits\":[{\"shard_id\":\"a\"}]}").is_ok()
        );
    }
}
