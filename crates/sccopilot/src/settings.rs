//! ScCoPilot's settings: `%APPDATA%\ScCoPilot\settings.toml` (Linux:
//! `~/.config/ScCoPilot/settings.toml`; Android: its private folder), or next to the exe.

#[cfg(not(target_os = "android"))]
use std::path::Path;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::profiles;

/// A ScMon used before.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Known {
    pub url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
    pub token: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub identity_key: String,
}

/// How many of them are kept.
const KNOWN: usize = 8;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// ScMon's address.
    pub url: String,
    /// The computer that address belongs to, when it was found on the local network.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
    /// Bearer token, for a ScMon on another computer.
    pub token: String,
    /// Given with the token: ScMon proves with it that it is the one, before the token is sent.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub identity_key: String,
    /// UI language code; empty: the system's.
    pub language: String,
    pub always_on_top: bool,
    /// No screen saver and no display switched off while it runs.
    pub keep_screen_on: bool,
    /// The switch of the terrain messages before each had its own; only read.
    #[serde(skip_serializing)]
    pub terrain_warning: Option<bool>,
    /// The voice before ScMon had it: kept for ScMon, as `messages`.
    pub sound: bool,
    pub voice: scmon_model::Voice,
    /// The skin: `auto` (by the vehicle's manufacturer) or a skin's id (`default`, `drake`...).
    pub skin: String,
    /// UI zoom (1.0 = 100 %).
    pub zoom: f32,
    pub window: Option<[f32; 4]>,
    /// The last screen shown (its id).
    pub page: String,
    /// Tells this phone or tablet from others of its model at ScMon; made once.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub device_id: String,
    /// The ScMons used before this one, latest first, each with the token it gave.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub known: Vec<Known>,
    /// The types of journal entries not shown ([crate::character::JournalType::id]).
    pub journal_hidden: std::collections::BTreeSet<String>,
    /// Which messages were shown and spoken before ScMon found them: kept for ScMon, which takes
    /// them over.
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub messages: scmon_model::MessageChoice,
    /// The profile in use ([crate::profiles]).
    pub profile: String,
    /// The last profile that is no layout for a phone or tablet: those are only designed here.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub own_profile: String,
    /// On a phone or tablet: which layout sent to it is shown ([scmon_model::Dashboard::revision]).
    #[serde(skip_serializing_if = "is_zero")]
    pub device_layout: u64,
    /// The profiles that another SC Co-Pilot sent to this computer: the name there, and the one
    /// here.
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub received: std::collections::BTreeMap<String, String>,
    /// Only the screens in their own windows, no main window.
    pub without_main: bool,
    /// The screens and their blocks: the profile's file has them. Read from here only what
    /// is from before there were profiles.
    #[serde(skip_serializing)]
    pub layout: crate::layout::Layout,
}

fn is_zero(n: &u64) -> bool {
    *n == 0
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            url: scmon_client::DEFAULT_URL.into(),
            host: None,
            token: String::new(),
            identity_key: String::new(),
            language: String::new(),
            always_on_top: false,
            keep_screen_on: false,
            terrain_warning: None,
            sound: false,
            voice: Default::default(),
            skin: crate::skin::AUTO.into(),
            zoom: 1.0,
            window: None,
            page: "mfds".into(),
            device_id: String::new(),
            known: Vec::new(),
            messages: Default::default(),
            journal_hidden: Default::default(),
            profile: String::new(),
            own_profile: String::new(),
            device_layout: 0,
            received: Default::default(),
            without_main: false,
            layout: crate::layout::Layout::default(),
        }
    }
}

impl Settings {
    /// The profile `from` is called `to` now, or gone. What came as `to` before is not that one.
    pub fn received_renamed(&mut self, from: &str, to: Option<&str>) {
        self.received
            .retain(|_, own| own == from || Some(own.as_str()) != to);
        match to {
            Some(to) => {
                for own in self.received.values_mut().filter(|own| *own == from) {
                    *own = to.to_string();
                }
            }
            None => self.received.retain(|_, own| own != from),
        }
    }

    /// Whether a ScMon was chosen before (a phone starts with this computer's own address,
    /// where there never is one).
    pub fn connected_once(&self) -> bool {
        self.url != scmon_client::DEFAULT_URL
    }

    /// Changes to the ScMon at `url` (`host`: its computer's name, when it told it). A token goes
    /// only to the address that gave it: a computer's name proves nothing, any device on the
    /// network can claim it. The token of the ScMon left is kept for coming back.
    pub fn use_scmon(&mut self, url: String, host: Option<String>) {
        let left = Known {
            url: std::mem::take(&mut self.url),
            host: self.host.take(),
            token: std::mem::take(&mut self.token),
            identity_key: std::mem::take(&mut self.identity_key),
        };
        self.known.retain(|k| k.url != left.url);
        if !left.token.is_empty() {
            self.known.insert(0, left);
        }
        let back = self.known.iter().position(|k| k.url == url);
        let back = back.map(|i| self.known.remove(i));
        self.known.truncate(KNOWN);
        // The address belongs to another computer now: its token is not for this one.
        let back = back
            .filter(|k| k.host.is_none() || host.is_none() || k.host == host)
            .unwrap_or_default();
        self.url = url;
        self.host = host.or(back.host);
        self.token = back.token;
        self.identity_key = back.identity_key;
    }

    /// A phone or tablet moves between networks: a token whose ScMon cannot prove itself (from
    /// before identity keys) is dropped, and asked for again.
    pub fn drop_unprovable(&mut self) {
        if self.identity_key.is_empty() {
            self.token.clear();
        }
        self.known.retain(|k| !k.identity_key.is_empty());
    }
}

/// Android: the app's private folder.
#[cfg(target_os = "android")]
pub fn dir() -> Option<PathBuf> {
    crate::android::data_dir()
}

#[cfg(not(target_os = "android"))]
pub fn dir() -> Option<PathBuf> {
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf));
    if let Some(d) = &exe_dir
        && d.join("sccopilot.toml").is_file()
    {
        return exe_dir;
    }
    let root = if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from)
    } else {
        std::env::var_os("XDG_CONFIG_HOME")
            .filter(|d| !d.is_empty())
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
    };
    root.map(|r| r.join("ScCoPilot"))
}

/// Folders searched for the warning clips (`pull_up.wav`, ...): the settings folder's and the exe's `sounds`.
pub fn sound_dirs() -> Vec<PathBuf> {
    let exe = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()));
    [dir(), exe]
        .into_iter()
        .flatten()
        .map(|d| d.join("sounds"))
        .collect()
}

fn path() -> Option<PathBuf> {
    let d = dir()?;
    let portable = d.join("sccopilot.toml");
    Some(if portable.is_file() {
        portable
    } else {
        d.join("settings.toml")
    })
}

pub fn load() -> Settings {
    let mut s = path()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|t| parse(&t))
        .unwrap_or_default();
    if let Some(dir) = profiles::folder() {
        let old = std::mem::take(&mut s.layout);
        (s.profile, s.layout) = profiles::open(&dir, &s.profile, old);
        // Closed while a layout for a phone was open: back to this computer's own.
        if !crate::MOBILE && s.layout.device.is_some() {
            (s.profile, s.layout) = profiles::own(&dir, &s.own_profile, "");
        }
    }
    s
}

fn parse(text: &str) -> Option<Settings> {
    let mut s: Settings = toml::from_str(text).ok()?;
    if s.terrain_warning.take() == Some(false) {
        for m in scmon_model::Message::ALL {
            if m.is_terrain() {
                s.messages.entry(m.id().into()).or_default().show = false;
            }
        }
    }
    Some(s)
}

pub fn save(s: &Settings) {
    // A test must never touch the settings of whoever runs it.
    if cfg!(test) {
        return;
    }
    // First, and only with it the settings: they may still have a layout from before there were
    // profiles, which nothing else has then.
    if let Some(dir) = profiles::folder()
        && profiles::write(&dir, &s.profile, &s.layout).is_err()
    {
        return;
    }
    let Some(p) = path() else { return };
    if let Some(d) = p.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    if let Ok(text) = toml::to_string_pretty(s) {
        let tmp = p.with_extension("toml.tmp");
        if std::fs::write(&tmp, text).is_ok() {
            let _ = std::fs::rename(&tmp, &p);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paired() -> Settings {
        Settings {
            url: "http://192.168.1.21:8740".into(),
            host: Some("GAMING-PC".into()),
            token: "secret".into(),
            identity_key: "key".into(),
            ..Default::default()
        }
    }

    #[test]
    fn a_received_profile_is_followed_by_its_name_here() {
        let mut s = Settings::default();
        s.received.insert("Desk".into(), "Desk 2".into());
        s.received_renamed("Desk 2", Some("Mine"));
        assert_eq!(s.received["Desk"], "Mine");
        // Another one gets that name: what is sent next is a new profile.
        s.received_renamed("Other", Some("Mine"));
        assert!(s.received.is_empty());
        s.received.insert("Desk".into(), "Desk".into());
        s.received_renamed("Desk", None);
        assert!(s.received.is_empty());
    }

    #[test]
    fn a_token_stays_with_its_address() {
        // The same name at another address may be anyone.
        let mut s = paired();
        s.use_scmon("http://192.168.1.66:8740".into(), Some("GAMING-PC".into()));
        assert_eq!(s.token, "");

        // Another computer at the known address.
        let mut s = paired();
        s.use_scmon("http://192.168.1.21:8740".into(), Some("LAPTOP".into()));
        assert_eq!(s.token, "");
        assert!(s.known.is_empty());

        // The same one, found or typed.
        for host in [Some("GAMING-PC".to_string()), None] {
            let mut s = paired();
            s.use_scmon("http://192.168.1.21:8740".into(), host);
            assert_eq!(s, paired());
        }
    }

    #[test]
    fn the_old_terrain_switch_is_kept() {
        let s = parse("terrain_warning = false\nsound = true\n").unwrap();
        assert!(!s.messages["pull_up"].show && !s.messages["terrain"].show);
        assert!(!s.messages.contains_key("hull_low"));
        let text = toml::to_string_pretty(&s).unwrap();
        assert!(!text.contains("terrain_warning"));
        assert_eq!(parse(&text), Some(s));
        assert!(parse("terrain_warning = true").unwrap().messages.is_empty());
    }

    #[test]
    fn a_mistyped_address_loses_nothing() {
        let mut s = paired();
        s.use_scmon("http://192.168.1.12:8740".into(), None);
        assert_eq!((s.token.as_str(), &s.host), ("", &None));
        // Also after a restart.
        let text = toml::to_string_pretty(&s).unwrap();
        let mut s: Settings = toml::from_str(&text).unwrap();
        s.use_scmon("http://192.168.1.21:8740".into(), None);
        assert_eq!(s, paired());
    }

    #[test]
    fn tokens_without_a_key_are_dropped() {
        let mut s = paired();
        s.drop_unprovable();
        assert_eq!(s, paired());
        s.identity_key.clear();
        s.known.push(Known {
            token: "old".into(),
            ..Default::default()
        });
        s.drop_unprovable();
        assert_eq!((s.token.as_str(), s.known.len()), ("", 0));
    }

    #[test]
    fn only_a_few_are_kept() {
        let mut s = paired();
        for n in 0..20 {
            s.use_scmon(format!("http://10.0.0.{n}:8740"), None);
            s.token = "t".into();
        }
        assert_eq!(s.known.len(), KNOWN);
    }
}
