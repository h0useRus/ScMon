//! Who may read and change what: the scopes of access tokens, the three permission levels
//! that bundle them, and which scope each resource, command and game action needs.
//!
//! A scope is `<group>.<area>.<read|write>` (`player.vitals.read`, `vehicle.power.write`);
//! a group scope (`vehicle.read`) covers every area of its group in that direction, except
//! the ones that are always granted on their own (emergency actions, ScMon's settings).

use serde::{Deserialize, Serialize};

/// A bundle of scopes, from the least to the most access.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum Level {
    /// Everything that can be read.
    #[default]
    Read,
    /// Read, and the ordinary changes (lights, gear, power, assists, weapons, quantum, emotes).
    Control,
    /// Control, emergency actions (eject, self-destruct) and SC Monitor's settings.
    Full,
}

impl Level {
    pub const ALL: [Level; 3] = [Level::Read, Level::Control, Level::Full];

    /// The scopes this level grants.
    pub fn scopes(self) -> Vec<&'static str> {
        SCOPES
            .iter()
            .filter(|s| s.level <= self)
            .map(|s| s.id)
            .collect()
    }

    /// The smallest level that holds every one of `scopes`.
    pub fn covering<S: AsRef<str>>(scopes: &[S]) -> Level {
        scopes
            .iter()
            .filter_map(|s| scope(s.as_ref()))
            .map(|s| s.level)
            .max()
            .unwrap_or(Level::Read)
    }

    /// The level whose scopes are exactly `scopes`, if one is.
    pub fn exactly<S: AsRef<str>>(scopes: &[S]) -> Option<Level> {
        Level::ALL.into_iter().find(|l| {
            let want = l.scopes();
            want.len() == scopes.len()
                && want.iter().all(|w| scopes.iter().any(|s| s.as_ref() == *w))
        })
    }
}

/// Programs on this computer that send no token.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum LocalAccess {
    /// Everything, as before tokens existed.
    #[default]
    Full,
    /// Reading only; changes need a token.
    Read,
    /// Nothing without a token.
    None,
}

/// Where a scope is listed (settings window, consent screen).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScopeGroup {
    Player,
    Vehicle,
    Game,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScopeDef {
    pub id: &'static str,
    pub group: ScopeGroup,
    /// The smallest level that grants it.
    pub level: Level,
}

impl ScopeDef {
    pub fn write(&self) -> bool {
        self.id.ends_with(".write")
    }

    /// Never covered by a group scope: granted only by name.
    pub fn alone(&self) -> bool {
        self.level == Level::Full
    }
}

const fn def(id: &'static str, group: ScopeGroup, level: Level) -> ScopeDef {
    ScopeDef { id, group, level }
}

use Level::{Control, Full, Read};
use ScopeGroup::{Game, Player, Vehicle};

pub const EMERGENCY: &str = "vehicle.emergency.write";
pub const CONFIG: &str = "system.config.write";

/// Every scope, in the order they are shown.
pub const SCOPES: &[ScopeDef] = &[
    def("player.profile.read", Player, Read),
    def("player.vitals.read", Player, Read),
    def("player.environment.read", Player, Read),
    def("player.location.read", Player, Read),
    def("wallet.read", Player, Read),
    def("contracts.read", Player, Read),
    def("player.actions.write", Player, Control),
    def("vehicle.status.read", Vehicle, Read),
    def("vehicle.flight.read", Vehicle, Read),
    def("vehicle.power.read", Vehicle, Read),
    def("vehicle.shields.read", Vehicle, Read),
    def("vehicle.systems.read", Vehicle, Read),
    def("vehicle.combat.read", Vehicle, Read),
    def("vehicle.quantum.read", Vehicle, Read),
    def("vehicle.haptics.read", Vehicle, Read),
    def("vehicle.flight.write", Vehicle, Control),
    def("vehicle.power.write", Vehicle, Control),
    def("vehicle.systems.write", Vehicle, Control),
    def("vehicle.combat.write", Vehicle, Control),
    def("vehicle.quantum.write", Vehicle, Control),
    def(EMERGENCY, Vehicle, Full),
    def("session.read", Game, Read),
    def("events.read", Game, Read),
    def("navigation.read", Game, Read),
    def("system.read", Game, Read),
    def("telemetry.raw.read", Game, Read),
    def("navigation.write", Game, Control),
    def(CONFIG, Game, Full),
];

pub fn scope(id: &str) -> Option<&'static ScopeDef> {
    SCOPES.iter().find(|s| s.id == id)
}

/// Whether the scope or group scope `granted` covers `wanted`.
pub fn covers(granted: &str, wanted: &str) -> bool {
    if granted == wanted {
        return true;
    }
    let Some(def) = scope(wanted) else {
        return false;
    };
    if def.alone() {
        return false;
    }
    // `vehicle.read` covers `vehicle.<area>.read`.
    let (group, rest) = wanted.split_once('.').unwrap_or((wanted, ""));
    let dir = rest.rsplit('.').next().unwrap_or("");
    rest.contains('.') && granted == format!("{group}.{dir}")
}

/// A space-separated list (OAuth `scope`): known scopes and group scopes, in order, once
/// each; the unknown ones in the error.
pub fn parse_scopes(text: &str) -> Result<Vec<String>, Vec<String>> {
    let mut ok: Vec<String> = Vec::new();
    let mut bad = Vec::new();
    for s in text
        .split([' ', ','])
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        if scope(s).is_some() || is_group_scope(s) {
            if !ok.iter().any(|o| o == s) {
                ok.push(s.to_string());
            }
        } else {
            bad.push(s.to_string());
        }
    }
    if bad.is_empty() { Ok(ok) } else { Err(bad) }
}

fn is_group_scope(s: &str) -> bool {
    let Some((group, dir)) = s.split_once('.') else {
        return false;
    };
    (dir == "read" || dir == "write")
        && SCOPES
            .iter()
            .any(|d| !d.alone() && d.id.starts_with(&format!("{group}.")) && d.id.ends_with(dir))
}

/// The named scopes `granted` holds, its group scopes spelled out.
pub fn expand<S: AsRef<str>>(granted: &[S]) -> Vec<&'static str> {
    SCOPES
        .iter()
        .filter(|d| granted.iter().any(|g| covers(g.as_ref(), d.id)))
        .map(|d| d.id)
        .collect()
}

/// The scope needed to read a resource (`player/vitals`).
pub fn read_scope(resource: &str) -> &'static str {
    let r = resource.trim_matches('/');
    match r {
        "player" => "player.profile.read",
        "player/vitals" => "player.vitals.read",
        "player/environment" => "player.environment.read",
        "player/location" => "player.location.read",
        "wallet" => "wallet.read",
        "contracts/tracked" => "contracts.read",
        "vehicle" | "ship" | "vehicle/warnings" | "vehicle/messages" => "vehicle.status.read",
        "vehicle/power" => "vehicle.power.read",
        "vehicle/shields" => "vehicle.shields.read",
        "vehicle/quantum" => "vehicle.quantum.read",
        "vehicle/haptics" => "vehicle.haptics.read",
        "vehicle/lights"
        | "vehicle/doors"
        | "vehicle/landing-gear"
        | "vehicle/fuel"
        | "vehicle/hud" => "vehicle.systems.read",
        "vehicle/master-mode"
        | "vehicle/weapons"
        | "vehicle/countermeasures"
        | "vehicle/turret" => "vehicle.combat.read",
        "navigation/heading-marker" => "navigation.read",
        _ if r.starts_with("vehicle/flight") => "vehicle.flight.read",
        _ if r == "session" || r.starts_with("session/") => "session.read",
        _ if r.starts_with("system/") => "system.read",
        // Anything new reads only with every right, until it gets its own scope.
        _ => CONFIG,
    }
}

/// The scope needed to change a resource (PATCH/PUT) or run a command (POST), by its path;
/// `None`: not a change SC Monitor knows.
pub fn write_scope(path: &str) -> Option<&'static str> {
    Some(match path.trim_matches('/') {
        "vehicle/lights"
        | "vehicle/landing-gear"
        | "vehicle/doors"
        | "vehicle/hud"
        | "vehicle/radar/ping" => "vehicle.systems.write",
        "vehicle/flight/assists" => "vehicle.flight.write",
        "vehicle/power" => "vehicle.power.write",
        "vehicle/master-mode" => "vehicle.combat.write",
        "vehicle/quantum/engage" => "vehicle.quantum.write",
        "player/flashlight/toggle" => "player.actions.write",
        "vehicle/emergency/eject" | "vehicle/emergency/exit" => EMERGENCY,
        "navigation/heading-marker" => "navigation.write",
        "system/config" | "system/forwarding" => CONFIG,
        _ => return None,
    })
}

/// The scope needed to trigger a game action, by its name and catalog category (`None`
/// when the catalog does not list it).
pub fn action_scope(name: &str, category: Option<&str>) -> &'static str {
    if matches!(name, "v_eject" | "v_emergency_exit" | "v_self_destruct") {
        return EMERGENCY;
    }
    match category.unwrap_or("") {
        c if c.starts_with("player") => "player.actions.write",
        "spaceship_movement" => "vehicle.flight.write",
        "spaceship_power" => "vehicle.power.write",
        "spaceship_quantum" => "vehicle.quantum.write",
        "spaceship_weapons" => "vehicle.combat.write",
        "seat_general" | "lights_controller" => "vehicle.systems.write",
        c if c.starts_with("spaceship") => "vehicle.systems.write",
        // Unknown: only with every right.
        _ => EMERGENCY,
    }
}

/// One access token SC Monitor issued. The token itself is shown once; SC Monitor keeps only this.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct TokenRecord {
    /// The token id (`jti`).
    pub id: String,
    /// What the player called it.
    pub name: String,
    /// The program it was issued to (`aud`, the OAuth client id), or `manual`.
    pub client: String,
    pub scopes: Vec<String>,
    pub created_unix: i64,
    /// None: never expires.
    pub expires_unix: Option<i64>,
    /// The signing key it was made with; another one (a new game passphrase) voids it.
    pub key_id: String,
    /// SC Co-Pilot next to SC Monitor took it by itself (and renews it); the player did not approve it.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub companion: bool,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct AccessSettings {
    /// What programs on this computer get without a token.
    pub local: LocalAccess,
    /// Random per install, mixed into the signing key (made on the first token).
    pub salt: String,
    pub tokens: Vec<TokenRecord>,
    /// SC Co-Pilot next to SC Monitor may not take its token by itself (the player turned it off, or
    /// revoked the token it took).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub companion_off: bool,
}

/// The program id SC Co-Pilot asks with.
pub const COPILOT: &str = "sccopilot";

/// What SC Co-Pilot asks for: everything its panels read and its buttons send, and the channel
/// switch (SC Monitor's settings).
pub fn copilot_scopes() -> Vec<&'static str> {
    let mut scopes = Level::Control.scopes();
    scopes.push(CONFIG);
    scopes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_resource_has_a_read_scope() {
        for r in crate::RESOURCES {
            let s = read_scope(r);
            assert!(scope(s).is_some(), "{r}");
            assert_ne!(s, CONFIG, "{r} has no scope of its own");
        }
    }

    #[test]
    fn levels_grow() {
        let (r, c, f) = (
            Level::Read.scopes(),
            Level::Control.scopes(),
            Level::Full.scopes(),
        );
        assert!(r.iter().all(|s| s.ends_with(".read")));
        assert!(r.iter().all(|s| c.contains(s)) && c.iter().all(|s| f.contains(s)));
        assert!(!c.contains(&EMERGENCY) && f.contains(&EMERGENCY) && f.contains(&CONFIG));
        assert_eq!(f.len(), SCOPES.len());
        assert_eq!(Level::exactly(&c), Some(Level::Control));
        assert_eq!(
            Level::covering(&["wallet.read", "vehicle.power.write"]),
            Level::Control
        );
    }

    #[test]
    fn group_scopes() {
        assert!(covers("vehicle.read", "vehicle.power.read"));
        assert!(covers("vehicle.write", "vehicle.power.write"));
        assert!(!covers("vehicle.read", "vehicle.power.write"));
        assert!(!covers("vehicle.write", EMERGENCY));
        assert!(!covers("system.write", CONFIG));
        assert!(!covers("player.read", "wallet.read"));
        assert!(covers(EMERGENCY, EMERGENCY));
        assert_eq!(
            parse_scopes("vehicle.read player.vitals.read vehicle.read").unwrap(),
            ["vehicle.read", "player.vitals.read"]
        );
        assert_eq!(
            parse_scopes("nope.read wallet.read").unwrap_err(),
            ["nope.read"]
        );
        assert!(parse_scopes("system.write").is_err());
        assert!(expand(&["vehicle.write"]).contains(&"vehicle.quantum.write"));
    }

    #[test]
    fn changes_and_actions() {
        assert_eq!(
            write_scope("/vehicle/lights"),
            Some("vehicle.systems.write")
        );
        assert_eq!(write_scope("vehicle/emergency/eject"), Some(EMERGENCY));
        assert_eq!(write_scope("vehicle/shields"), None);
        assert_eq!(action_scope("v_eject", Some("seat_general")), EMERGENCY);
        assert_eq!(
            action_scope("emote_wave", Some("player_emotes")),
            "player.actions.write"
        );
        assert_eq!(
            action_scope("v_power_toggle", Some("spaceship_power")),
            "vehicle.power.write"
        );
        assert_eq!(action_scope("v_whatever", None), EMERGENCY);
    }
}
