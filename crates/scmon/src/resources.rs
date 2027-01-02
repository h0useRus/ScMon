//! Every readable resource as an [`Envelope`], from one consistent view of the hub. The API
//! handlers, the streams, the forwarder and OSC all read resources through [`View::get`].

use scmon_model::*;
use serde::Serialize;

use crate::hub::{Hub, Section, Snapshot};
use crate::map;

/// One consistent copy of what the resources are built from.
pub struct View {
    /// Where the dashboards were told the player is.
    place: Option<Travel>,
    pub snap: Snapshot,
    pub writable: bool,
    pub status: SystemStatus,
    pub client: ClientInfo,
    pub forwarding: ForwardingStatus,
    pub heading_marker: Option<(HeadingMarker, i64)>,
    pub controls: Option<Controls>,
    pub messages: Messages,
    pub screens: ScreensNow,
    /// The shard by Game.log, and the friendly name of the one the player is on.
    pub shard: (Option<String>, Option<String>),
    pub log: crate::gamelog::Now,
}

impl View {
    pub fn new(hub: &Hub) -> Self {
        let snap = hub.snapshot();
        let logged = hub.shards.logged();
        let debug = snap.game.as_ref().and_then(|g| g.value.debug.as_ref());
        let id = debug
            .and_then(|d| d.shard_id.as_deref())
            .filter(|id| !id.is_empty())
            .or(logged.as_deref());
        let name = id.and_then(|id| hub.shards.name(id));
        Self {
            snap,
            place: hub.place(),
            shard: (logged, name),
            log: hub.gamelog.now(),
            writable: hub.writable(),
            status: hub.status.borrow().clone(),
            client: hub.client(),
            forwarding: hub
                .forwarding
                .read()
                .unwrap_or_else(|e| e.into_inner())
                .clone(),
            heading_marker: hub
                .heading_marker
                .read()
                .unwrap_or_else(|e| e.into_inner())
                .clone(),
            controls: *hub.controls.read().unwrap_or_else(|e| e.into_inner()),
            messages: hub.messages.now(),
            screens: hub.stage.now(),
        }
    }

    fn sec<S, T>(&self, sec: &Option<Section<S>>, f: impl FnOnce(&S) -> Option<T>) -> Envelope<T> {
        match sec {
            Some(s) => {
                let fresh = s.fresh();
                let data = if fresh { f(&s.value) } else { None };
                Envelope {
                    meta: Meta {
                        available: data.is_some(),
                        stale: !fresh,
                        age_ms: Some(s.age().as_millis() as u64),
                        updated_at_ms: Some(s.at_ms),
                        writable: self.writable,
                    },
                    data,
                }
            }
            None => Envelope::unavailable(self.writable),
        }
    }

    fn always<T>(&self, data: T) -> Envelope<T> {
        Envelope {
            data: Some(data),
            meta: Meta {
                available: true,
                stale: false,
                age_ms: Some(0),
                updated_at_ms: Some(crate::now_ms()),
                writable: false,
            },
        }
    }

    // ---------------------------------------------------------------- system, session

    pub fn system_status(&self) -> Envelope<SystemStatus> {
        self.always(self.status.clone())
    }
    pub fn system_client(&self) -> Envelope<ClientInfo> {
        self.always(self.client.clone())
    }
    pub fn system_forwarding(&self) -> Envelope<ForwardingStatus> {
        self.always(self.forwarding.clone())
    }
    pub fn system_screens(&self) -> Envelope<ScreensNow> {
        self.always(self.screens.clone())
    }
    pub fn session(&self) -> Envelope<Session> {
        let header = self.snap.header.as_ref().map(|h| &h.value);
        self.sec(&self.snap.game, |g| {
            let mut s = map::session(Some(g), header);
            // The game sends the id only with its Debug Info, the name only while joining.
            let (id, name) = &self.shard;
            if s.state != GameState::FrontEnd {
                s.shard_id = s.shard_id.or_else(|| id.clone());
            }
            if s.shard_id.is_some() {
                s.shard_name = s.shard_name.or_else(|| name.clone());
            }
            Some(s)
        })
    }
    pub fn session_performance(&self) -> Envelope<Performance> {
        self.sec(&self.snap.game, |g| g.debug.as_ref().map(map::performance))
    }
    pub fn session_network(&self) -> Envelope<Network> {
        self.sec(&self.snap.game, |g| g.debug.as_ref().and_then(map::network))
    }

    // ---------------------------------------------------------------- player

    pub fn player(&self) -> Envelope<Player> {
        self.sec(&self.snap.actor, |a| {
            let mut p = map::player(a)?;
            p.travel = self.place_now().and(self.place.clone());
            Some(p)
        })
    }
    /// Where the player is in this very frame ([`Hub::place`]: once it stays so).
    pub fn place_now(&self) -> Option<Travel> {
        let actor = &self.snap.actor.as_ref()?.value;
        let player = map::player(actor)?;
        // Of some vehicles the game sends nothing (RSI Ursa Medivac, 5.0): the seat's name tells.
        let kind = self.vehicle().data.map(|v| v.kind);
        let kind = kind.or_else(|| crate::ships::kind_by_seat(&actor.state.as_ref()?.seat_name));
        map::travel(&player, kind)
    }
    pub fn player_vitals(&self) -> Envelope<Vitals> {
        self.sec(&self.snap.actor, |a| {
            let mut v = map::vitals(a)?;
            v.injuries = self.log.injuries(v.health);
            Some(v)
        })
    }
    pub fn player_environment(&self) -> Envelope<Environment> {
        self.sec(&self.snap.actor, map::environment)
    }
    pub fn player_location(&self) -> Envelope<Location> {
        self.sec(&self.snap.actor, |a| {
            let mut l = map::location(a)?;
            l.monitored_space = self.log.monitored;
            if l.jurisdiction.as_ref().is_none_or(|j| j.name.is_empty()) {
                l.jurisdiction = self.log.jurisdiction.clone().map(|name| Place {
                    id: String::new(),
                    name,
                });
            }
            Some(l)
        })
    }
    pub fn wallet(&self) -> Envelope<Wallet> {
        self.sec(&self.snap.actor, map::wallet)
    }
    pub fn contract(&self) -> Envelope<Contract> {
        self.sec(&self.snap.actor, map::contract)
    }

    // ---------------------------------------------------------------- vehicle

    pub fn vehicle(&self) -> Envelope<Vehicle> {
        self.sec(&self.snap.vehicle, map::vehicle)
    }
    pub fn ship(&self) -> Envelope<Vehicle> {
        self.vehicle()
            .map(|v| (v.kind == VehicleKind::Spaceship).then_some(v))
    }
    pub fn flight(&self) -> Envelope<Flight> {
        self.sec(&self.snap.vehicle, |v| {
            let f = map::flight(v)?;
            Some(Flight {
                controls: self.controls.filter(|_| map::no_rotation(&f)),
                ..f
            })
        })
    }
    pub fn assists(&self) -> Envelope<Assists> {
        self.sec(&self.snap.vehicle, map::assists)
    }
    pub fn boost(&self) -> Envelope<Boost> {
        self.sec(&self.snap.vehicle, map::boost)
    }
    pub fn fuel(&self) -> Envelope<Fuel> {
        self.sec(&self.snap.vehicle, map::fuel)
    }
    pub fn landing_gear(&self) -> Envelope<LandingGear> {
        self.sec(&self.snap.vehicle, map::landing_gear)
    }
    pub fn lights(&self) -> Envelope<Lights> {
        self.sec(&self.snap.vehicle, map::lights)
    }
    pub fn power(&self) -> Envelope<Power> {
        self.sec(&self.snap.vehicle, map::power)
    }
    pub fn shields(&self) -> Envelope<Shields> {
        self.sec(&self.snap.vehicle, map::shields)
    }
    pub fn doors(&self) -> Envelope<Doors> {
        self.sec(&self.snap.vehicle, map::doors)
    }
    pub fn master_mode(&self) -> Envelope<MasterMode> {
        self.sec(&self.snap.vehicle, map::master_mode)
    }
    pub fn quantum(&self) -> Envelope<Quantum> {
        self.sec(&self.snap.vehicle, |v| {
            let mut q = map::quantum(v)?;
            let class = map::vehicle(v).map(|v| v.class_name).unwrap_or_default();
            if let Some(target) = self.log.target(&class).filter(|_| q.destination.is_none()) {
                q.destination = target;
                q.target_selected = true;
            }
            Some(q)
        })
    }
    pub fn warnings(&self) -> Envelope<Warnings> {
        self.sec(&self.snap.vehicle, map::warnings)
    }
    /// ScMon's own; also there on foot: contracts, and one tried out.
    pub fn messages(&self) -> Envelope<Messages> {
        self.always(self.messages.clone())
    }
    pub fn hud(&self) -> Envelope<Hud> {
        self.sec(&self.snap.vehicle, map::hud)
    }
    pub fn weapons(&self) -> Envelope<Weapons> {
        self.sec(&self.snap.weapons, |w| Some(map::weapons(w)))
    }
    pub fn countermeasures(&self) -> Envelope<Countermeasures> {
        self.sec(&self.snap.weapons, |w| Some(map::countermeasures(w)))
    }
    pub fn turret(&self) -> Envelope<Turret> {
        self.sec(&self.snap.turret, |t| Some(map::turret(t)))
    }
    /// ScMon's own, always writable; `updated_at_ms` is when it was set (streams send it once).
    pub fn heading_marker(&self) -> Envelope<HeadingMarker> {
        match &self.heading_marker {
            Some((m, at)) => Envelope {
                data: Some(m.clone()),
                meta: Meta {
                    available: true,
                    stale: false,
                    age_ms: Some((crate::now_ms() - at).max(0) as u64),
                    updated_at_ms: Some(*at),
                    writable: true,
                },
            },
            None => Envelope::unavailable(true),
        }
    }
    pub fn haptics(&self) -> Envelope<Haptics> {
        self.sec(&self.snap.force_feedback, |f| Some(map::haptics(f)))
    }

    /// The resource called `name` (see [`RESOURCES`]) as JSON.
    pub fn get(&self, name: &str) -> Option<serde_json::Value> {
        fn j<T: Serialize>(e: Envelope<T>) -> Option<serde_json::Value> {
            serde_json::to_value(e).ok()
        }
        match name.trim_matches('/') {
            "system/status" => j(self.system_status()),
            "system/client" => j(self.system_client()),
            "system/forwarding" => j(self.system_forwarding()),
            "system/screens" => j(self.system_screens()),
            "session" => j(self.session()),
            "session/performance" => j(self.session_performance()),
            "session/network" => j(self.session_network()),
            "player" => j(self.player()),
            "player/vitals" => j(self.player_vitals()),
            "player/environment" => j(self.player_environment()),
            "player/location" => j(self.player_location()),
            "wallet" => j(self.wallet()),
            "contracts/tracked" => j(self.contract()),
            "vehicle" => j(self.vehicle()),
            "ship" => j(self.ship()),
            "vehicle/flight" => j(self.flight()),
            "vehicle/flight/assists" => j(self.assists()),
            "vehicle/flight/boost" => j(self.boost()),
            "vehicle/fuel" => j(self.fuel()),
            "vehicle/landing-gear" => j(self.landing_gear()),
            "vehicle/lights" => j(self.lights()),
            "vehicle/power" => j(self.power()),
            "vehicle/shields" => j(self.shields()),
            "vehicle/doors" => j(self.doors()),
            "vehicle/master-mode" => j(self.master_mode()),
            "vehicle/quantum" => j(self.quantum()),
            "vehicle/warnings" => j(self.warnings()),
            "vehicle/messages" => j(self.messages()),
            "vehicle/hud" => j(self.hud()),
            "vehicle/weapons" => j(self.weapons()),
            "vehicle/countermeasures" => j(self.countermeasures()),
            "vehicle/turret" => j(self.turret()),
            "vehicle/haptics" => j(self.haptics()),
            "navigation/heading-marker" => j(self.heading_marker()),
            _ => None,
        }
    }

    /// A single value by path `resource/field[/sub...]` (or with dots after the resource):
    /// `vehicle/shields/level_ratio`, `player/vitals/health.ratio`.
    pub fn value(&self, path: &str) -> Option<serde_json::Value> {
        let (resource, field) = split_path(path)?;
        let env = self.get(resource)?;
        if field.is_empty() {
            return Some(env);
        }
        let mut v = env.get("data")?;
        for part in field.split(['/', '.']).filter(|p| !p.is_empty()) {
            v = match v {
                serde_json::Value::Array(a) => a.get(part.parse::<usize>().ok()?)?,
                other => other.get(part)?,
            };
        }
        Some(v.clone())
    }
}

/// Splits `vehicle/shields/level_ratio` into the longest known resource and the rest.
pub fn split_path(path: &str) -> Option<(&'static str, &str)> {
    let path = path.trim_matches('/');
    RESOURCES
        .iter()
        .filter(|r| {
            path == **r
                || path
                    .strip_prefix(**r)
                    .is_some_and(|rest| rest.starts_with('/') || rest.starts_with('.'))
        })
        .max_by_key(|r| r.len())
        .map(|r| (*r, path[r.len()..].trim_start_matches(['/', '.'])))
}

/// Only what scripts care about when asking for changes: data, availability and staleness (the
/// game stopped sending it), not the age.
pub fn change_key(env: &serde_json::Value) -> String {
    let data = env.get("data").cloned().unwrap_or_default();
    let meta = env.get("meta");
    let flag = |k: &str| meta.and_then(|m| m.get(k)).and_then(|v| v.as_bool());
    format!(
        "{data}|{:?}|{:?}|{:?}",
        flag("available"),
        flag("writable"),
        flag("stale")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_split_on_the_longest_resource() {
        assert_eq!(
            split_path("vehicle/flight/assists/g_safe/active"),
            Some(("vehicle/flight/assists", "g_safe/active"))
        );
        assert_eq!(
            split_path("player/vitals.health.ratio"),
            Some(("player/vitals", "health.ratio"))
        );
        assert_eq!(split_path("wallet"), Some(("wallet", "")));
        assert_eq!(split_path("vehicles"), None);
    }

    #[test]
    fn a_vehicle_the_game_sends_nothing_of_has_a_place() {
        let hub = Hub::new(Settings::default());
        let seated = |seat: &str| crate::pb::TelemetryStreamResponse {
            actor: Some(crate::pb::ActorFrame {
                state: Some(crate::pb::ActorState {
                    player_name: "Pilot".into(),
                    locomotion: crate::pb::ActorLocomotionState::Seated as i32,
                    crew_role: crate::pb::ActorCrewRole::Pilot as i32,
                    seat_name: seat.into(),
                    ..Default::default()
                }),
                ..Default::default()
            }),
            ..Default::default()
        };
        hub.push_frame(seated("Seat_Bar_Stool_1072280396234"));
        assert_eq!(View::new(&hub).player().data.unwrap().travel, None);
        hub.push_frame(seated("RSI_Ursa_Rover_SCItem_Seat_Pilot_1072280396234"));
        let player = View::new(&hub).player().data.unwrap();
        assert_eq!(player.travel, Some(Travel::VEHICLE_DRIVER));
    }

    #[test]
    fn empty_snapshot_is_unavailable() {
        let hub = Hub::new(Settings::default());
        let view = View::new(&hub);
        for r in RESOURCES {
            let env = view.get(r).expect(r);
            // ScMon's own are always there.
            if !r.starts_with("system/") && *r != "vehicle/messages" {
                assert_eq!(env["meta"]["available"], false, "{r}");
                assert!(env["data"].is_null(), "{r}");
            }
        }
    }
}
