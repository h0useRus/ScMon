//! A fake Star Citizen telemetry service for development and tests (no game needed).
//!
//! ```text
//! scmon-mock [--port 2942] [--rate 18] [--walk SECONDS] [--quantum-loop SECONDS]
//!            [--vehicle ship|ground|gravlev|boat] [--passphrase WORDS] [--scenario area18|onfoot]
//!            [--from SECONDS] [--loading SECONDS] [--space] [--hull RATIO] [--shields RATIO] [--fuel RATIO] [--fault] [--g-max G] [--role pilot|gunner|crew]
//!            [--shards SECONDS] [--log FILE]
//! scmon-mock --sink 9000      # prints what ScMon forwards (HTTP POST / and WebSocket /ws)
//! ```
//! It answers the action RPCs and applies actions to its state. `--walk N` leaves the ship
//! every N seconds. `--quantum-loop N` flies (gear up) and starts a quantum jump every N seconds
//! (at least 35), every second one interrupted halfway, for looking at the quantum displays. `--passphrase` wants `authorization: Bearer <passphrase>` on every call, like 5.0:
//! UNAUTHENTICATED without it, RESOURCE_EXHAUSTED for a second after three wrong ones.
//! `--scenario area18` plays a scripted 220 s trip, in a loop: Everus Harbor to Area 18 by ship,
//! then a ride in a ground vehicle to the warehouse and a walk; `--from N` starts it N seconds in.
//! `--scenario onfoot` stays on foot in Area 18 with the vitals rising and falling (health,
//! hydration, nutrition, body temperature, oxygen, radiation and intoxication each through low and critical), for the biometrics
//! display. `--loading N` is the loading screen for the first N seconds: no player yet, no vehicle.
//! `--space` flies in open space: like 5.0 no altitude, a frozen heading and a climb of 0 (try it with
//! ScMon's `game.joystick`; `SCMON_FAKE_STICK=1` moves a stick by itself in its debug builds).
//! `--shards 30` joins another shard every 30 seconds.
//! `--log FILE` writes a Game.log too ([`GAME_LOG`]; a debug build of ScMon reads it with
//! `SCMON_GAME_LOG=FILE`): injuries, bleeding, zones, a quantum target without a word of it in
//! the telemetry, a lost ship.
//! `--hull 0.2` is a damaged ship; `--hull cycle` loses its hull in 60 s and is whole again, in a loop;
//! `--shields` and `--fuel` the same; `--fault` lights the lamp of the cooler (minor), and
//! every 20 s for 3 s the one of a hit and for 4 s the one of the radar (a lock). `--g-max 628.8` is the G limit the game sends for the Drake Golem OX.

use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use futures_util::Stream;
use tonic::{Request, Response, Status};

#[allow(clippy::all, clippy::pedantic)]
mod pb {
    tonic::include_proto!("sc.game.telemetry.v1");
}

use pb::game_telemetry_service_server::{GameTelemetryService, GameTelemetryServiceServer};

/// The ship's switchable state, changed by actions.
#[derive(Debug, Clone)]
struct ShipState {
    lights: bool,
    gear_down: bool,
    vtol: bool,
    coupled: bool,
    g_safe: bool,
    esp: bool,
    proximity: bool,
    power: bool,
    engines: bool,
    weapons: bool,
    shields: bool,
    nav: bool,
    night_vision: bool,
    doors_open: bool,
    doors_locked: bool,
    quantum_since: Option<Instant>,
    /// Weapon settings.
    gimbals: bool,
    stagger: bool,
    lag_pips: bool,
    single_pips: bool,
    fade_pips: bool,
    prec_lines: bool,
    mag_ui: bool,
}

impl Default for ShipState {
    fn default() -> Self {
        Self {
            lights: false,
            gear_down: true,
            vtol: false,
            coupled: true,
            g_safe: true,
            esp: true,
            proximity: false,
            power: true,
            engines: true,
            weapons: false,
            shields: true,
            nav: false,
            night_vision: false,
            doors_open: false,
            doors_locked: true,
            quantum_since: None,
            gimbals: true,
            stagger: false,
            lag_pips: false,
            single_pips: false,
            fade_pips: true,
            prec_lines: true,
            mag_ui: false,
        }
    }
}

/// Quantum jump phases, seconds after the start: spool, align, travel, cooldown.
const QT_SPOOL_END: f32 = 4.0;
const QT_ALIGN_END: f32 = 7.0;
const QT_TRAVEL_END: f32 = 27.0;
const QT_COOLDOWN_END: f32 = 32.0;

#[derive(Clone, Copy)]
enum Level {
    Fixed(f32),
    Cycle,
}

impl Level {
    fn parse(text: &str) -> Option<Self> {
        match text {
            "cycle" => Some(Self::Cycle),
            n => n.parse().ok().map(Self::Fixed),
        }
    }

    /// The level `t` seconds in.
    fn at(level: Option<Self>, t: f32) -> Option<f32> {
        level.map(|l| match l {
            Self::Fixed(r) => r,
            Self::Cycle => 1.0 - (t / 60.0).fract(),
        })
    }
}

/// The shards the fake game is on, and their names. The last one's is in no list.
const SHARDS: [(&str, &str); 3] = [
    ("pub_apse2a_13459838_020", "organized_geocentric"),
    ("pub_euw1b_13459838_090", "kind_signal"),
    ("pub_use1b_99999999_010", "made_up_mock"),
];

/// What the fake Game.log says, and how many seconds after the start.
const GAME_LOG: &[(u64, &str)] = &[
    (
        0,
        "<AccountLoginCharacterStatus_Character> Character: createdAt 1 - updatedAt 2 - geid 1001 - accountId 7 - name MockPilot - state STATE_CURRENT [Team_GameServices][Login]",
    ),
    (
        0,
        "<Join PU> address[127.0.0.1] port[64000] shard[pub_apse2a_13459838_020] locationId[1]",
    ),
    (1, "+Entered UEE Jurisdiction: "),
    (1, "+Entered Monitored Space: "),
    (
        6,
        "<Player Selected Quantum Target - Local> [ItemNavigation][CL][1] | NOT AUTH | DRAK_Cutlass_Black_1000000001[1000000001]|CSCItemNavigation::OnPlayerSelectedQuantumTarget|Player has selected point 900000000001 as their destination, routing locally [Team_CGP4][QuantumTravel]",
    ),
    (
        INJURED,
        "+Moderate Injury Detected - Left arm - Tier 2 Treatment Required: ",
    ),
    (
        INJURED,
        "+Severe Injury Detected - Right leg - Tier 1 Treatment Required: ",
    ),
    (
        INJURED,
        "+Minor Injury Detected - Torso - Tier 3 Treatment Required: ",
    ),
    (
        INJURED + 1,
        "+Bleeding: You are bleeding and will continue to lose health over time. Use a coagulant like Hemozal to reduce the effects.",
    ),
    (
        20,
        "<Found Obstruction while Routing> [ItemNavigation][CL][1] | NOT AUTH | DRAK_Cutlass_Black_1000000001[1000000001]|CSCItemNavigation::ProcessNextNodeForRouteRecursive|Found obsruction while routing from Hurston to Everus Harbor Obstructing Entity 1 [Team_CGP4][QuantumTravel]",
    ),
    (30, "+Monitored Space Down: "),
    (
        35,
        "<MED BED HEAL> Actor: MockPilot (Non-Authoritative CLIENT: MockPilot) | [CEntityComponentMedBed::HandleComponentEvent:1101] | -> Perform surgery event Success, med bed name: Bed, vehicle name: none, head: false torso: false leftArm: true rightArm: false leftLeg: false rightLeg: false [Team_ActorFeatures][Actor]",
    ),
    (
        45,
        "<Vehicle Destroyed> Vehicle 'DRAK_Cutlass_Black_1000000001' [1000000001] class 'DRAK_Cutlass_Black' (owner MockPilot [1001], driver [0]) destroyed: reason [Collision] level [0] -> [2] flags [0] killer 'unknown' [0] authority [0] [Team_CGP4][Vehicle]",
    ),
    (
        45,
        "<CMapDisplayStarMap::CancelQuantumRoute> We are requesting a cancellation of the quantum route [Team_CGP5][UI]",
    ),
    (HEALED, "+Exited Monitored Space: "),
];
/// The injuries of the fake Game.log lower the most health there can be from here ..
const INJURED: u64 = 10;
/// .. to here, when the player is well again.
const HEALED: u64 = 60;

/// Writes [`GAME_LOG`] line by line.
fn write_log(path: &str) -> std::io::Result<()> {
    use std::io::Write as _;
    let mut file = std::fs::File::create(path)?;
    let start = Instant::now();
    for (at, text) in GAME_LOG {
        std::thread::sleep(Duration::from_secs(*at).saturating_sub(start.elapsed()));
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default();
        let secs = now.as_secs() as i64;
        let (y, m, d) = scmon_model::civil_from_days(secs / 86_400);
        let s = secs % 86_400;
        let text = match text.strip_prefix('+') {
            Some(notice) => format!(
                "<SHUDEvent_OnNotification> Added notification \"{notice}\" [1] to queue. New queue size: 1"
            ),
            None => text.to_string(),
        };
        writeln!(
            file,
            "<{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.{:03}Z> [Notice] {text}",
            s / 3600,
            s % 3600 / 60,
            s % 60,
            now.subsec_millis()
        )?;
    }
    Ok(())
}

struct Mock {
    /// `--log`: a Game.log is written too.
    game_log: bool,
    /// Another shard every N seconds.
    shards: Option<u64>,
    rate: f32,
    walk: Option<u64>,
    /// Start a quantum jump every N seconds by itself.
    quantum_loop: Option<u64>,
    /// `--scenario`: the scripted flight (or walk) instead of the loops.
    scenario: Option<Scenario>,
    /// `--from`: seconds into the scenario at the start.
    from: f32,
    /// `--space`: open space, where the game sends no rotation.
    space: bool,
    /// `--g-max`: the ship's G limit.
    g_max: f32,
    /// `--hull`: the hull instead of a nearly whole one.
    hull: Option<Level>,
    /// `--shields`, likewise.
    shields: Option<Level>,
    /// `--fuel`: the hydrogen, likewise.
    fuel: Option<Level>,
    /// `--fault`: lamps of broken systems.
    fault: bool,
    /// `--role`: the player's in the seat.
    role: pb::ActorCrewRole,
    /// `--loading`: seconds of the loading screen at the start.
    loading: f32,
    /// The vehicle the player sits in (`--vehicle`, a spaceship by default).
    vehicle: pb::VehicleType,
    /// `--maker CODES`: the ship is one of these manufacturers (`DRAK`, or `DRAK,ORIG` in turn,
    /// 10 s each), known only by its class name.
    makers: Vec<String>,
    started: Instant,
    ship: Arc<Mutex<ShipState>>,
    /// `--passphrase`: required on every call (5.0).
    passphrase: Option<String>,
    /// Wrong passphrases in a row and when the last came (the game's throttle).
    wrong: Mutex<(u32, Option<Instant>)>,
}

impl Mock {
    /// Checks `authorization: Bearer <passphrase>` like 5.0 does.
    fn authorize<T>(&self, req: &Request<T>) -> Result<(), Status> {
        let Some(want) = &self.passphrase else {
            return Ok(());
        };
        let mut wrong = self.wrong.lock().unwrap();
        if wrong.0 >= 3
            && wrong
                .1
                .is_some_and(|t| t.elapsed() < Duration::from_secs(1))
        {
            return Err(Status::resource_exhausted("too many wrong passphrases"));
        }
        let given = req
            .metadata()
            .get("authorization")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "));
        if given == Some(want.as_str()) {
            *wrong = (0, None);
            return Ok(());
        }
        let recent = wrong
            .1
            .is_some_and(|t| t.elapsed() < Duration::from_secs(1));
        *wrong = (if recent { wrong.0 + 1 } else { 1 }, Some(Instant::now()));
        println!("refused: wrong or missing passphrase");
        Err(Status::unauthenticated("wrong or missing passphrase"))
    }
}

const ACTIONS: &[(&str, &str, bool)] = &[
    ("v_lights", "lights_controller", false),
    ("v_lights_on", "lights_controller", false),
    ("v_lights_off", "lights_controller", false),
    ("v_deploy_landing_system", "spaceship_movement", false),
    ("v_retract_landing_system", "spaceship_movement", false),
    ("v_toggle_landing_system", "spaceship_movement", false),
    ("v_vtol_on", "spaceship_movement", false),
    ("v_vtol_off", "spaceship_movement", false),
    ("v_ifcs_vector_decoupling_on", "spaceship_movement", false),
    ("v_ifcs_vector_decoupling_off", "spaceship_movement", false),
    ("v_ifcs_gsafe_on", "spaceship_movement", false),
    ("v_ifcs_gsafe_off", "spaceship_movement", false),
    ("v_ifcs_toggle_esp", "spaceship_movement", false),
    ("v_ifcs_proximity_assist_on", "spaceship_movement", false),
    ("v_ifcs_proximity_assist_off", "spaceship_movement", false),
    ("v_power_set_on", "spaceship_power", false),
    ("v_power_set_off", "spaceship_power", false),
    ("v_power_set_thrusters_on", "spaceship_power", false),
    ("v_power_set_thrusters_off", "spaceship_power", false),
    ("v_power_set_weapons_on", "spaceship_power", false),
    ("v_power_set_weapons_off", "spaceship_power", false),
    ("v_power_set_shields_on", "spaceship_power", false),
    ("v_power_set_shields_off", "spaceship_power", false),
    ("v_master_mode_set_nav", "spaceship_general", false),
    ("v_master_mode_set_scm", "spaceship_general", false),
    ("v_light_amplification_on", "spaceship_general", false),
    ("v_light_amplification_off", "spaceship_general", false),
    ("v_open_all_doors", "seat_general", false),
    ("v_close_all_doors", "seat_general", false),
    ("v_lock_all_doors", "seat_general", false),
    ("v_unlock_all_doors", "seat_general", false),
    ("v_toggle_qdrive_engagement", "spaceship_quantum", false),
    ("v_invoke_ping", "spaceship_radar", true),
    ("v_eject", "seat_general", false),
    ("v_emergency_exit", "seat_general", false),
    ("v_self_destruct", "spaceship_general", false),
    ("v_atc_loading_area_request", "spaceship_movement", false),
    ("toggle_flashlight", "player", false),
    ("mobiglas", "player", false),
    ("toggleEquipHelmet", "player", false),
    ("v_starmap", "player", false),
    ("visor_wipe", "player", false),
    ("pc_pit_inventory", "player_choice", false),
    ("emote_agree", "player_emotes", false),
    ("emote_angry", "player_emotes", false),
    ("emote_atease", "player_emotes", false),
    ("emote_attention", "player_emotes", false),
    ("emote_blah", "player_emotes", false),
    ("emote_bored", "player_emotes", false),
    ("emote_bow", "player_emotes", false),
    ("emote_burp", "player_emotes", false),
    ("emote_cheer", "player_emotes", false),
    ("emote_chicken", "player_emotes", false),
    ("emote_clap", "player_emotes", false),
    ("emote_come", "player_emotes", false),
    ("emote_cry", "player_emotes", false),
    ("emote_dance", "player_emotes", false),
    ("emote_disagree", "player_emotes", false),
    ("emote_failure", "player_emotes", false),
    ("emote_flex", "player_emotes", false),
    ("emote_flirt", "player_emotes", false),
    ("emote_gasp", "player_emotes", false),
    ("emote_gloat", "player_emotes", false),
    ("emote_greet", "player_emotes", false),
    ("emote_laugh", "player_emotes", false),
    ("emote_launch", "player_emotes", false),
    ("emote_point", "player_emotes", false),
    ("emote_rude", "player_emotes", false),
    ("emote_salute", "player_emotes", false),
    ("emote_sit", "player_emotes", false),
    ("emote_sleep", "player_emotes", false),
    ("emote_smell", "player_emotes", false),
    ("emote_taunt", "player_emotes", false),
    ("emote_threaten", "player_emotes", false),
    ("emote_wait", "player_emotes", false),
    ("emote_wave", "player_emotes", false),
    ("emote_whistle", "player_emotes", false),
    ("v_flightready", "spaceship_general", false),
    ("v_atc_request", "spaceship_movement", false),
    ("v_toggle_docking_request", "spaceship_docking", false),
    (
        "v_weapon_gimbals_state_set_locked",
        "spaceship_weapons",
        false,
    ),
    (
        "v_weapon_gimbals_state_set_unlocked",
        "spaceship_weapons",
        false,
    ),
    ("v_weapon_staggered_fire_on", "spaceship_weapons", false),
    ("v_weapon_staggered_fire_off", "spaceship_weapons", false),
    ("v_weapon_pip_set_lag", "spaceship_weapons", false),
    ("v_weapon_pip_set_lead", "spaceship_weapons", false),
    (
        "v_weapon_pip_combination_type_set_single",
        "spaceship_weapons",
        false,
    ),
    (
        "v_weapon_pip_combination_type_set_combined_weapon_group",
        "spaceship_weapons",
        false,
    ),
    ("v_weapon_pip_fade_on", "spaceship_weapons", false),
    ("v_weapon_pip_fade_off", "spaceship_weapons", false),
    ("v_weapon_pip_prec_line_on", "spaceship_weapons", false),
    ("v_weapon_pip_prec_line_off", "spaceship_weapons", false),
    ("v_weapon_ui_scale_on", "spaceship_weapons", false),
    ("v_weapon_ui_scale_off", "spaceship_weapons", false),
    ("emote_wave", "player_emotes", false),
];

fn apply(s: &mut ShipState, action: &str) -> bool {
    match action {
        "v_lights" => s.lights = !s.lights,
        "v_lights_on" => s.lights = true,
        "v_lights_off" => s.lights = false,
        "v_deploy_landing_system" => s.gear_down = true,
        "v_retract_landing_system" => s.gear_down = false,
        "v_toggle_landing_system" => s.gear_down = !s.gear_down,
        "v_vtol_on" => s.vtol = true,
        "v_vtol_off" => s.vtol = false,
        "v_ifcs_vector_decoupling_on" => s.coupled = false,
        "v_ifcs_vector_decoupling_off" => s.coupled = true,
        "v_ifcs_gsafe_on" => s.g_safe = true,
        "v_ifcs_gsafe_off" => s.g_safe = false,
        "v_ifcs_toggle_esp" => s.esp = !s.esp,
        "v_ifcs_proximity_assist_on" => s.proximity = true,
        "v_ifcs_proximity_assist_off" => s.proximity = false,
        "v_flightready" => {
            s.power = true;
            s.engines = true;
        }
        "v_power_set_on" => s.power = true,
        "v_power_set_off" => s.power = false,
        "v_power_set_thrusters_on" => s.engines = true,
        "v_power_set_thrusters_off" => s.engines = false,
        "v_power_set_weapons_on" => s.weapons = true,
        "v_power_set_weapons_off" => s.weapons = false,
        "v_power_set_shields_on" => s.shields = true,
        "v_power_set_shields_off" => s.shields = false,
        "v_master_mode_set_nav" => s.nav = true,
        "v_master_mode_set_scm" => s.nav = false,
        "v_light_amplification_on" => s.night_vision = true,
        "v_light_amplification_off" => s.night_vision = false,
        "v_open_all_doors" => s.doors_open = true,
        "v_close_all_doors" => s.doors_open = false,
        "v_weapon_gimbals_state_set_locked" => s.gimbals = true,
        "v_weapon_gimbals_state_set_unlocked" => s.gimbals = false,
        "v_weapon_staggered_fire_on" => s.stagger = true,
        "v_weapon_staggered_fire_off" => s.stagger = false,
        "v_weapon_pip_set_lag" => s.lag_pips = true,
        "v_weapon_pip_set_lead" => s.lag_pips = false,
        "v_weapon_pip_combination_type_set_single" => s.single_pips = true,
        "v_weapon_pip_combination_type_set_combined_weapon_group" => s.single_pips = false,
        "v_weapon_pip_fade_on" => s.fade_pips = true,
        "v_weapon_pip_fade_off" => s.fade_pips = false,
        "v_weapon_pip_prec_line_on" => s.prec_lines = true,
        "v_weapon_pip_prec_line_off" => s.prec_lines = false,
        "v_weapon_ui_scale_on" => s.mag_ui = true,
        "v_weapon_ui_scale_off" => s.mag_ui = false,
        "v_lock_all_doors" => s.doors_locked = true,
        "v_unlock_all_doors" => s.doors_locked = false,
        "v_toggle_qdrive_engagement" => {
            // Aborts a jump in progress, else starts a new one.
            s.quantum_since = match s.quantum_since {
                Some(q) if q.elapsed() < Duration::from_secs_f32(QT_TRAVEL_END) => None,
                _ => Some(Instant::now()),
            }
        }
        a if ACTIONS.iter().any(|(n, ..)| *n == a) => {}
        _ => return false,
    }
    true
}

fn avail(on: bool) -> Option<pb::Availability> {
    Some(pb::Availability {
        enabled: true,
        active: on,
    })
}

fn gauge(current: f32, max: f32) -> Option<pb::Gauge> {
    Some(pb::Gauge { current, max })
}

fn deploy(out: bool) -> Option<i32> {
    use pb::VehicleComponentDeploymentState as D;
    Some(if out { D::Deployed } else { D::Retracted } as i32)
}

fn ann(bad: bool, flashing: bool) -> i32 {
    use pb::AnnunciatorState as A;
    (match (bad, flashing) {
        (false, _) => A::Nominal,
        (true, true) => A::MajorFlashing,
        (true, false) => A::MinorOn,
    }) as i32
}

impl Mock {
    fn frame(&self, seq: u64) -> pb::TelemetryStreamResponse {
        let t = self.started.elapsed().as_secs_f32();
        let s = self.ship.lock().unwrap().clone();
        let seated = match self.walk {
            Some(n) => (self.started.elapsed().as_secs() / n.max(1)).is_multiple_of(2),
            None => true,
        };
        let wave =
            |period: f32, lo: f32, hi: f32| lo + (hi - lo) * (0.5 + 0.5 * (t / period).sin());
        let every = self.shards.unwrap_or(u64::MAX).max(5) as f32;
        let shard = SHARDS[(t / every) as usize % SHARDS.len()];
        let shard_t = t % every;
        // After the engage action (or every --quantum-loop seconds, 3 s into the period): the
        // drive spools while idle, aligns (calibration), travels, cools down, then idle.
        // In the loop every second jump is interrupted 12 s into the travel: the speed falls for
        // 1.5 s, then the drive drops out (cooldown) with distance still to go.
        let (q_t, cut) = match self.quantum_loop {
            Some(n) => {
                let n = n.max(35) as f32;
                let e = self.started.elapsed().as_secs_f32();
                let cut = ((e / n) as u64 % 2 == 1).then_some(QT_ALIGN_END + 12.0);
                ((e % n >= 3.0).then_some(e % n - 3.0), cut)
            }
            None => (s.quantum_since.map(|q| q.elapsed().as_secs_f32()), None),
        };
        let travel_end = cut.map_or(QT_TRAVEL_END, |c| c + 1.5);
        let spooling = q_t.is_some_and(|q| q < QT_SPOOL_END);
        let aligning = q_t.is_some_and(|q| (QT_SPOOL_END..QT_ALIGN_END).contains(&q));
        let traveling = q_t.is_some_and(|q| (QT_ALIGN_END..travel_end).contains(&q));
        let cooldown = q_t.is_some_and(|q| (travel_end..QT_COOLDOWN_END).contains(&q));
        // Distance and ETA stop where the jump was cut.
        let q_left =
            q_t.map(|q| f64::from((QT_TRAVEL_END - q.min(cut.unwrap_or(q))).clamp(0.0, 20.0)));
        let qt_speed = match (q_t, cut) {
            (Some(q), Some(c)) if q > c => {
                (120_000.0 * (1.0 - (q - c) / 1.5).max(0.0).powi(2)).max(300.0)
            }
            _ => 120_000.0,
        };
        let ground = self.vehicle != pb::VehicleType::Spaceship;
        // Ground vehicles always "fly" (they have an altitude and move), slowly.
        let flying = ground || !s.gear_down;
        let speed = if ground {
            wave(15.0, 0.0, 22.0)
        } else if traveling {
            qt_speed
        } else if flying {
            wave(20.0, 80.0, 260.0)
        } else {
            0.0
        };

        let actor = pb::ActorFrame {
            vitals: Some(pb::ActorVitals {
                health: if self.game_log
                    && (INJURED..HEALED).contains(&self.started.elapsed().as_secs())
                {
                    gauge(wave(60.0, 50.0, 80.0), 80.0)
                } else {
                    gauge(wave(60.0, 70.0, 100.0), 100.0)
                },
                oxygen: gauge(wave(45.0, 80.0, 100.0), 100.0),
                hunger: gauge(wave(120.0, 30.0, 90.0), 100.0),
                thirst: gauge(wave(90.0, 20.0, 80.0), 100.0),
                body_temperature: gauge(wave(30.0, 36.4, 37.4), 42.0),
                heart_rate: wave(7.0, 68.0, 96.0),
                gravity: if seated && flying { 0.0 } else { 1.0 },
                pressure: 1.0,
                intoxication_level: 0,
            }),
            state: Some(pb::ActorState {
                locomotion: if seated {
                    pb::ActorLocomotionState::Seated
                } else {
                    pb::ActorLocomotionState::OnFoot
                } as i32,
                crew_role: if seated { self.role as i32 } else { 0 },
                seat_name: if seated {
                    "Pilot".into()
                } else {
                    String::new()
                },
                uec_balance: wallet(t),
                // QT operator mode through the jump, like the game (the quantum UI follows it).
                operator_mode: Some(if seated && (spooling || aligning || traveling) {
                    pb::ActorOperatorMode::QuantumNavigation as i32
                } else if seated {
                    pb::ActorOperatorMode::Flight as i32
                } else {
                    pb::ActorOperatorMode::Inactive as i32
                }),
                location: Some(pb::ActorLocation {
                    hierarchy: vec![
                        pb::LocationName {
                            id: "stanton".into(),
                            display_name: "Stanton".into(),
                        },
                        pb::LocationName {
                            id: "stanton2".into(),
                            display_name: "Crusader".into(),
                        },
                        pb::LocationName {
                            id: "orison".into(),
                            display_name: "Orison".into(),
                        },
                    ],
                    jurisdiction: Some(pb::LocationName {
                        id: "crusader".into(),
                        display_name: "Crusader Industries".into(),
                    }),
                    armistice_zone: !flying,
                }),
                tracked_contract: Some(pb::ActorContract {
                    revision: 3,
                    details: Some(pb::ContractDetails {
                        contract_id: "c-1".into(),
                        title: "Neutralize the scouts".into(),
                        giver_name: "Crusader Security".into(),
                        current_objective: Some(pb::ContractObjective {
                            text: "Destroy 2 of 3 targets".into(),
                        }),
                        objectives_completed: 1,
                        objectives_total: 3,
                        ends_at_unix_ms: Some(*CONTRACT_ENDS),
                    }),
                }),
                crime_stat: 0,
                player_name: "Mock Pilot".into(),
            }),
            environment: Some(pb::ActorEnvironment {
                external_temperature: wave(200.0, -15.0, 25.0),
                ambient_radiation_rate: wave(40.0, 0.0, 0.3),
                // In a seat it is the cabin's.
                breathable_atmosphere: true,
            }),
        };

        let mut frame = pb::TelemetryStreamResponse {
            header: Some(pb::FrameHeader {
                sequence: seq,
                game_time_unix_ms: std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |d| d.as_millis() as i64),
            }),
            actor: Some(actor),
            game: Some(pb::GameFrame {
                state: pb::GameState::InGame as i32,
                menu_open: false,
                game_mode: "SC_Default".into(),
                debug: Some(pb::GameDebugInfo {
                    fps: wave(5.0, 55.0, 75.0),
                    frame_time_ms: 15.0,
                    main_thread_ms: 9.0,
                    render_thread_ms: 7.0,
                    gpu_ms: Some(11.0),
                    vram: Some(pb::VideoMemory {
                        used_mb: 7800,
                        budget_mb: 12000,
                    }),
                    network: Some(pb::NetworkStats {
                        ping_ms: wave(9.0, 40.0, 70.0),
                        packet_loss_percent: wave(11.0, -4.0, 1.5).max(0.0),
                        bits_per_second_in: 900_000,
                        bits_per_second_out: 120_000,
                    }),
                    server: Some(pb::ServerPerformance {
                        fps: wave(13.0, 8.0, 28.0),
                        min_frame_time_ms: 30.0,
                        max_frame_time_ms: wave(13.0, 140.0, 40.0),
                        hitch_count: u32::from(t % 20.0 < 1.0),
                    }),
                    universe_time_unix_ms: 0,
                    shard_id: Some(shard.0.into()),
                    // Like the game: only for a moment after joining.
                    shard_name: (shard_t < 1.5).then(|| shard.1.into()),
                }),
            }),
            ..Default::default()
        };

        if seated {
            let shield_face = |p: f32| if s.shields { wave(p, 0.55, 1.0) } else { 0.0 };
            let maker = (!self.makers.is_empty())
                .then(|| self.makers[t as usize / 10 % self.makers.len()].as_str());
            frame.vehicle = Some(pb::VehicleFrame {
                state: Some(pb::VehicleState {
                    name: if maker.is_some() {
                        ""
                    } else if ground {
                        "Mock Rover"
                    } else {
                        "Cutlass Black"
                    }
                    .into(),
                    class_name: match maker {
                        Some(code) => sample_ship(code),
                        None if ground => "MOCK_Rover".into(),
                        None => "DRAK_Cutlass_Black".into(),
                    },
                    manufacturer: if maker.is_some() {
                        ""
                    } else if ground {
                        "ScMon"
                    } else {
                        "Drake Interplanetary"
                    }
                    .into(),
                    r#type: self.vehicle as i32,
                    lights_enabled: s.lights,
                    doors: Some(pb::VehicleDoorState {
                        open_state: if s.doors_open {
                            pb::DoorOpenState::Opened
                        } else {
                            pb::DoorOpenState::Closed
                        } as i32,
                        lock_state: if s.doors_locked {
                            pb::DoorLockState::Locked
                        } else {
                            pb::DoorLockState::Unlocked
                        } as i32,
                    }),
                    annunciators: Some(pb::VehicleAnnunciator {
                        pwr: ann(!s.power, false),
                        wpn: ann(false, false),
                        thr: ann(!s.engines, false),
                        shld: ann(!s.shields, true),
                        cool: ann(self.fault, false),
                        qdrv: ann(false, false),
                        // Somebody locks on to the ship.
                        radr: ann(self.fault && (8.0..12.0).contains(&(t % 20.0)), true),
                        // Never in quantum travel (nothing comes close), like the game.
                        prox: ann(!s.gear_down && !traveling && t % 30.0 < 3.0, true),
                        hit: ann(self.fault && t % 20.0 < 3.0, true),
                        misl: ann(false, false),
                    }),
                    flight: Some(pb::VehicleFlight {
                        state: Some(pb::VehicleFlightState {
                            is_landed: s.gear_down,
                            gear: deploy(s.gear_down),
                            vtol: deploy(s.vtol),
                            transformation: None,
                        }),
                        settings: Some(pb::VehicleFlightSettings {
                            ifcs_coupled: avail(s.coupled),
                            ifcs_esp: avail(s.esp),
                            ifcs_gravity_compensation: avail(true),
                            ifcs_g_safe: avail(s.g_safe),
                            ifcs_cruise_mode: avail(false),
                            ifcs_spacebreak_enables_boost: true,
                            ifcs_speed_limiter: avail(true),
                            ifcs_proximity_assist: avail(s.proximity),
                            ifcs_proximity_assist_landing: avail(true),
                            ifcs_stability: avail(true),
                            ifcs_core: avail(true),
                            advanced_hud_enabled_scm: true,
                            advanced_hud_enabled_nav: false,
                            advanced_hud_labels: true,
                            course_prediction: true,
                            ifcs_wind_compensation: avail(true),
                            ifcs_g_safe_disabled_by_boost: false,
                            ifcs_command_behaviour: avail(false),
                            flight_light_amplification: s.night_vision,
                        }),
                        instruments: Some(pb::VehicleFlightInstruments {
                            speed,
                            // Like 5.0: no fuel levels while the engines are off.
                            hydrogen_fuel: if s.power && s.engines {
                                Level::at(self.fuel, t).unwrap_or_else(|| wave(300.0, 0.4, 0.9))
                            } else {
                                0.0
                            },
                            quantum_fuel: (s.power && s.engines).then_some(0.73),
                            g_meter: Some(pb::Gauge {
                                current: wave(4.0, 0.8, 2.4),
                                max: self.g_max,
                            }),
                            boost: Some(pb::VehicleThrusterBoost {
                                engaged: false,
                                output: 0.0,
                                reserves: wave(25.0, 0.5, 1.0),
                                critical: false,
                            }),
                            altitude: Some(if ground {
                                wave(60.0, 180.0, 260.0)
                            } else if flying {
                                wave(50.0, 400.0, 2200.0)
                            } else {
                                3.402_823_5e38
                            }),
                            radar_altitude: if ground {
                                wave(3.0, 0.6, 1.4)
                            } else if flying {
                                wave(50.0, 300.0, 1800.0)
                            } else {
                                2.0
                            },
                            vertical_speed_indicator: if ground {
                                wave(9.0, -3.0, 3.0)
                            } else if flying {
                                wave(10.0, -20.0, 20.0)
                            } else {
                                0.0
                            },
                            atmospheric_density: 0.9,
                            heading: (t * 6.0) % 360.0,
                        }),
                    }),
                    power: Some(pb::VehiclePowerState {
                        powerplants: s.power,
                        engines: s.power && s.engines,
                        weapons: s.power && s.weapons,
                        coolers: s.power,
                        life_support: s.power,
                        gravity_generators: s.power,
                        sensors: s.power,
                        shield_generators: s.power && s.shields,
                        shield_emitters: s.power && s.shields,
                    }),
                    shields: Some(pb::VehicleShields {
                        level: if s.shields {
                            Level::at(self.shields, t).unwrap_or_else(|| wave(30.0, 0.7, 1.0))
                        } else {
                            0.0
                        },
                        faces: vec![
                            shield_face(11.0),
                            shield_face(13.0),
                            shield_face(17.0),
                            shield_face(19.0),
                        ],
                    }),
                    health: Some(Level::at(self.hull, t).unwrap_or_else(|| wave(400.0, 0.8, 1.0))),
                    master_mode: Some(pb::VehicleMasterModeState {
                        mode: if s.nav {
                            pb::VehicleMasterMode::Navigation
                        } else {
                            pb::VehicleMasterMode::Scm
                        } as i32,
                        spooled: true,
                    }),
                    quantum_travel: Some(pb::VehicleQuantumTravel {
                        state: if aligning {
                            pb::QuantumTravelState::Aligning
                        } else if traveling {
                            pb::QuantumTravelState::Traveling
                        } else if cooldown {
                            pb::QuantumTravelState::Cooldown
                        } else {
                            pb::QuantumTravelState::Idle
                        } as i32,
                        spool_ratio: if spooling || aligning || traveling {
                            q_t.map_or(0.0, |q| (q / QT_SPOOL_END).min(1.0))
                        } else {
                            0.0
                        },
                        // Like 5.0: calibration starts in idle (quantum mode), the state turns
                        // aligning only near the end of it; the spool alone is not quantum mode.
                        calibration_ratio: if spooling || aligning || traveling {
                            q_t.map_or(0.0, |q| (q / QT_ALIGN_END).clamp(0.0, 1.0))
                        } else {
                            0.0
                        },
                        destination: (spooling || aligning || traveling).then(|| {
                            pb::LocationName {
                                id: "arccorp".into(),
                                display_name: "ArcCorp".into(),
                            }
                        }),
                        eta_seconds: traveling.then(|| q_left.unwrap_or(0.0) as f32),
                        remaining_distance_m: traveling.then(|| q_left.unwrap_or(0.0) * 2.0e9),
                    }),
                }),
            });
            frame.weapons = Some(pb::WeaponsFrame {
                settings: Some(pb::WeaponsSettings {
                    gimbals_locked: s.gimbals,
                    staggered_fire: s.stagger,
                    use_lag_pips: s.lag_pips,
                    use_single_pips: s.single_pips,
                    use_fading_pips: s.fade_pips,
                    precision_lines: s.prec_lines,
                    magnified_ui: s.mag_ui,
                    fallback_convergence_distance: true,
                }),
                preset_index: 1,
                preset_name: "Guns".into(),
                // Two in the preset ready, a third still charging after power on, a fourth
                // outside the preset.
                weapons: [
                    ("CF-337 Panther", true, true),
                    ("CF-337 Panther", true, true),
                    ("CF-227 Badger", (t % 6.0) > 2.0, true),
                    ("CF-227 Badger", true, false),
                ]
                .iter()
                .map(|(n, ready, preset)| pb::WeaponState {
                    name: (*n).into(),
                    is_powered: s.weapons && *preset,
                    ready_to_fire: s.weapons && *ready && *preset,
                    contained_in_preset: *preset,
                })
                .collect(),
                countermeasures: vec![
                    pb::Countermeasures {
                        r#type: pb::CountermeasureType::Decoy as i32,
                        amount: 24,
                    },
                    pb::Countermeasures {
                        r#type: pb::CountermeasureType::Noise as i32,
                        amount: 8,
                    },
                ],
            });
        }
        match self.scenario {
            Some(Scenario::Area18) => fly_area18(&mut frame, (t + self.from) % AREA18_LOOP_S),
            Some(Scenario::OnFoot) => walk_area18(&mut frame, t + self.from),
            None => {}
        }
        if self.space
            && let Some(i) = frame
                .vehicle
                .as_mut()
                .and_then(|v| v.state.as_mut()?.flight.as_mut()?.instruments.as_mut())
        {
            i.altitude = None;
            i.radar_altitude = f32::MAX;
            i.vertical_speed_indicator = 0.0;
            i.heading = 165.0;
        }
        if t < self.loading {
            if let Some(g) = frame.game.as_mut() {
                g.state = pb::GameState::Loading as i32;
            }
            frame.actor = Some(pb::ActorFrame {
                state: Some(pb::ActorState::default()),
                ..Default::default()
            });
            frame.vehicle = None;
            frame.weapons = None;
        }
        frame
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Scenario {
    Area18,
    OnFoot,
}

/// `--scenario onfoot`: on foot in Area 18 after the trip, for as long as it runs. Health,
/// hydration and nutrition rise and fall on their own slow cycles, each going through low and
/// critical; the heart rate follows the health.
fn walk_area18(f: &mut pb::TelemetryStreamResponse, t: f32) {
    fly_area18(f, AREA18_LOOP_S - 1.0);
    let cycle = |period: f32, lo: f32, hi: f32| lo + (hi - lo) * (0.5 + 0.5 * (t / period).cos());
    if let Some(v) = f.actor.as_mut().and_then(|a| a.vitals.as_mut()) {
        let health = cycle(9.0, 15.0, 100.0);
        v.health = gauge(health, 100.0);
        v.thirst = gauge(cycle(7.0, 12.0, 95.0), 100.0);
        v.hunger = gauge(cycle(11.0, 18.0, 90.0), 100.0);
        v.heart_rate = 62.0 + (100.0 - health) * 1.2 + 4.0 * (t * 0.7).sin();
        v.body_temperature = gauge(cycle(13.0, 32.5, 40.5), 42.0);
        v.oxygen = gauge(cycle(8.0, 15.0, 100.0), 100.0);
        v.intoxication_level = cycle(15.0, -40.0, 90.0).max(0.0) as i32;
    }
    if let Some(e) = f.actor.as_mut().and_then(|a| a.environment.as_mut()) {
        e.ambient_radiation_rate = cycle(10.0, 0.0, 0.8).max(0.01);
    }
}

/// `--scenario area18`: one scripted flight, over and over.
const AREA18_LOOP_S: f32 = 220.0;

/// Linear between keyframes `(t, value)`, held before the first and after the last.
fn keys(t: f32, k: &[(f32, f32)]) -> f32 {
    if t <= k[0].0 {
        return k[0].1;
    }
    for w in k.windows(2) {
        let ((a, va), (b, vb)) = (w[0], w[1]);
        if t <= b {
            return va + (vb - va) * (t - a) / (b - a);
        }
    }
    k[k.len() - 1].1
}

/// The area under `keys` from the first keyframe to `t` (height from a vertical speed).
fn integral(t: f32, k: &[(f32, f32)]) -> f32 {
    let mut sum = 0.0;
    for w in k.windows(2) {
        let ((a, va), (b, _)) = (w[0], w[1]);
        if t <= a {
            break;
        }
        let e = t.min(b);
        sum += (va + keys(e, k)) * 0.5 * (e - a);
    }
    sum + k[k.len() - 1].1 * (t - k[k.len() - 1].0).max(0.0)
}

fn place(path: &[(&str, &str)], armistice: bool) -> Option<pb::ActorLocation> {
    let name = |(id, n): &(&str, &str)| pb::LocationName {
        id: (*id).into(),
        display_name: (*n).into(),
    };
    Some(pb::ActorLocation {
        hierarchy: path.iter().map(name).collect(),
        jurisdiction: path.get(1).map(name),
        armistice_zone: armistice,
    })
}

/// Everus Harbor (Hurston) to Area 18 (ArcCorp): undock, quantum jump, interdicted halfway,
/// a fight (guns, an incoming missile, missiles back), the jump again, down through the
/// atmosphere, a dive that calls TERRAIN then PULL UP, a fast pass at 20 m (TOO LOW TERRAIN),
/// slowing among the towers (PROXIMITY), gear down and landing on the pad; then the ride
/// (`drive_area18`).
fn fly_area18(f: &mut pb::TelemetryStreamResponse, t: f32) {
    use pb::ActorOperatorMode as M;
    use pb::QuantumTravelState as Q;
    const NONE: f32 = 3.402_823_5e38;
    // Two jumps: (start, travel from, planned end, cut at).
    const LEG1: (f32, f32, f32, f32) = (20.0, 27.0, 57.0, 39.0);
    const LEG2: (f32, f32, f32, f32) = (60.0, 67.0, 82.0, f32::MAX);
    let docked = t < 8.0;
    let landed = docked || t >= 150.0;
    let gear = docked || t >= 140.0;
    let arrived = t >= 82.0;
    let in_air = t >= 84.0;

    let leg = |(s, from, end, cut): (f32, f32, f32, f32)| {
        let drop_end = cut + 1.5;
        let travel_end = end.min(drop_end);
        let state = if t < s || t >= travel_end + 5.0 {
            None
        } else if t < from - 3.0 {
            Some(Q::Idle) // spooling (calibration starts in idle)
        } else if t < from {
            Some(Q::Aligning)
        } else if t < travel_end {
            Some(Q::Traveling)
        } else {
            Some(Q::Cooldown)
        };
        let speed = if t > cut {
            (120_000.0 * (1.0 - (t - cut) / 1.5).max(0.0).powi(2)).max(300.0)
        } else {
            120_000.0
        };
        let left = (end - t.min(cut)).max(0.0);
        (state, (t - s) / 4.0, (t - s) / 7.0, speed, left, end - from)
    };
    let (q1, q2) = (leg(LEG1), leg(LEG2));
    let jump = if q1.0.is_some() { q1 } else { q2 };
    let (q_state, spool, calib, q_speed, q_left, q_total) = jump;
    let quantum = matches!(q_state, Some(Q::Idle | Q::Aligning | Q::Traveling));
    let traveling = q_state == Some(Q::Traveling);

    let mode = if quantum || (20.0..41.0).contains(&t) {
        M::QuantumNavigation
    } else if (43.0..49.0).contains(&t) || (55.0..59.0).contains(&t) {
        M::Combat
    } else if (49.0..55.0).contains(&t) {
        M::Missile
    } else if (86.0..91.0).contains(&t) {
        M::Scanning
    } else {
        M::Flight
    };
    let combat = (41.0..60.0).contains(&t);
    let nav = (16.0..41.0).contains(&t) || (59.0..104.0).contains(&t);

    // Height above the ground in the atmosphere, from the vertical speed: down from 8.8 km (quiet,
    // above the GPWS ceiling until 104 s at 3.3 km), then the dive.
    const DIVE: &[(f32, f32)] = &[
        (84.0, -500.0),
        (96.0, -250.0),
        (104.0, 0.0),
        (106.0, -110.0),
        (111.0, -110.0),
        (115.0, -250.0),
        (120.73, -250.0),
        (123.73, -40.0),
        (125.23, 0.0),
        (140.0, 0.0),
        (141.0, -3.0),
        (147.0, -3.0),
        (148.5, 0.0),
    ];
    let (radar, vsi) = if !in_air {
        // In space: climbing and diving through the fight (against the nearest body).
        let weave = if combat { 70.0 * (t * 0.45).sin() } else { 0.0 };
        (NONE, weave)
    } else {
        ((8800.0 + integral(t, DIVE)).max(0.0), keys(t, DIVE))
    };
    let radar = if landed && in_air { 0.5 } else { radar };
    let altitude = if in_air { radar + 120.0 } else { NONE };

    let speed = if traveling || (t > LEG1.3 && t < LEG1.3 + 1.5) {
        q_speed
    } else if combat {
        keys(
            t,
            &[
                (41.0, 300.0),
                (44.0, 210.0),
                (50.0, 160.0),
                (56.0, 240.0),
                (60.0, 200.0),
            ],
        ) + 25.0 * (t * 0.9).sin()
    } else {
        keys(
            t,
            &[
                (8.0, 0.0),
                (16.0, 180.0),
                (20.0, 900.0),
                (82.0, 900.0),
                (84.0, 1100.0),
                (104.0, 300.0),
                (111.0, 260.0),
                (124.0, 290.0),
                (132.0, 120.0),
                (140.0, 30.0),
                (148.0, 4.0),
                (150.0, 0.0),
            ],
        )
    };
    let heading = if combat {
        (120.0 + 70.0 * (t * 0.35).sin() + 360.0) % 360.0
    } else if in_air {
        keys(
            t,
            &[
                (84.0, 200.0),
                (104.0, 238.0),
                (135.0, 262.0),
                (148.0, 271.0),
            ],
        )
    } else {
        keys(t, &[(0.0, 310.0), (16.0, 352.0), (20.0, 74.0)])
    };
    let g = keys(t, &[(119.5, 1.0), (121.5, 4.8), (124.0, 5.6), (125.5, 1.2)]).max(if combat {
        1.5 + 1.2 * (t * 1.3).sin().abs()
    } else {
        1.0
    });
    // Hits on the shields during the fight, one face at a time.
    let hit = (45.0..47.0).contains(&t) || (52.5..53.5).contains(&t);
    let face = |i: usize, at: f32| {
        let dip = if combat && t > at {
            (0.6 - (t - at) * 0.02).max(0.25)
        } else {
            0.0
        };
        let back = if t > 60.0 {
            ((t - 60.0) / 40.0).min(1.0)
        } else {
            0.0
        };
        (1.0 - dip + dip * back).min(1.0) - 0.01 * i as f32
    };

    if let Some(st) = f.actor.as_mut().and_then(|a| a.state.as_mut()) {
        st.operator_mode = Some(mode as i32);
        st.location = if t < 16.0 {
            place(
                &[
                    ("stanton", "Stanton"),
                    ("stanton1", "Hurston"),
                    ("everus", "Everus Harbor"),
                ],
                t < 14.0,
            )
        } else if !arrived {
            place(&[("stanton", "Stanton")], false)
        } else if !landed {
            place(&[("stanton", "Stanton"), ("stanton3", "ArcCorp")], false)
        } else {
            place(
                &[
                    ("stanton", "Stanton"),
                    ("stanton3", "ArcCorp"),
                    ("area18", "Area 18"),
                ],
                true,
            )
        };
        if let Some(c) = st
            .tracked_contract
            .as_mut()
            .and_then(|c| c.details.as_mut())
        {
            c.title = "Deliver medical supplies to Area 18".into();
            c.giver_name = "Covalex Shipping".into();
            c.current_objective = Some(pb::ContractObjective {
                text: if landed && in_air {
                    "Drop off the cargo at Area 18"
                } else {
                    "Fly to Area 18 on ArcCorp"
                }
                .into(),
            });
            (c.objectives_completed, c.objectives_total) = (u32::from(landed && in_air), 2);
        }
    }
    if let Some(a) = f.actor.as_mut() {
        if let Some(v) = a.vitals.as_mut() {
            v.gravity = if landed { 1.0 } else { 0.0 };
            v.heart_rate = 72.0
                + if combat || (104.0..135.0).contains(&t) {
                    48.0
                } else {
                    0.0
                };
        }
        if let Some(e) = a.environment.as_mut() {
            // The cabin's, in space too, as the game sends it in a seat.
            e.breathable_atmosphere = true;
            e.external_temperature = 21.0;
        }
    }
    let Some(v) = f.vehicle.as_mut().and_then(|v| v.state.as_mut()) else {
        return;
    };
    v.name = "Cutlass Black".into();
    if let Some(a) = v.annunciators.as_mut() {
        a.qdrv = ann((39.0..45.0).contains(&t), true);
        a.radr = ann((39.0..43.0).contains(&t), false);
        a.hit = ann(hit, true);
        a.misl = ann((47.0..51.0).contains(&t), true);
        a.prox = ann((135.0..142.0).contains(&t), true);
        a.wpn = ann(false, false);
        a.shld = ann(false, false);
    }
    if let Some(fl) = v.flight.as_mut() {
        if let Some(s) = fl.state.as_mut() {
            s.is_landed = landed;
            s.gear = deploy(gear);
        }
        if let Some(s) = fl.settings.as_mut() {
            s.ifcs_speed_limiter = avail(t < 16.0 || t >= 136.0);
            s.ifcs_coupled = avail(true);
            s.ifcs_proximity_assist = avail(t >= 136.0);
        }
        if let Some(i) = fl.instruments.as_mut() {
            i.speed = speed;
            i.altitude = Some(altitude);
            i.radar_altitude = radar;
            i.vertical_speed_indicator = vsi;
            i.heading = heading;
            i.atmospheric_density = if in_air {
                0.9 * (-altitude / 9000.0).exp()
            } else {
                0.0
            };
            i.hydrogen_fuel = keys(
                t,
                &[
                    (8.0, 0.86),
                    (20.0, 0.8),
                    (41.0, 0.78),
                    (60.0, 0.6),
                    (150.0, 0.38),
                ],
            );
            i.quantum_fuel = Some(keys(
                t,
                &[(27.0, 0.92), (39.0, 0.81), (67.0, 0.8), (82.0, 0.63)],
            ));
            if let Some(gm) = i.g_meter.as_mut() {
                gm.current = g;
            }
            // Boosting away from the interdictor, the reserve draining, then filling again.
            if let Some(b) = i.boost.as_mut() {
                b.engaged = (43.0..47.0).contains(&t) || (52.0..54.0).contains(&t);
                b.output = if b.engaged { 1.0 } else { 0.0 };
                b.reserves = keys(
                    t,
                    &[
                        (43.0, 1.0),
                        (47.0, 0.35),
                        (52.0, 0.55),
                        (54.0, 0.12),
                        (70.0, 1.0),
                    ],
                );
                b.critical = b.reserves < 0.15;
            }
        }
    }
    if let Some(p) = v.power.as_mut() {
        p.weapons = combat;
        // Engines off while docked (standby), started before undocking.
        p.engines = t >= 5.0;
    }
    if let Some(s) = v.shields.as_mut() {
        s.faces = (0..4)
            .map(|i| face(i, [44.0, 45.5, 52.5, 46.0][i]))
            .collect();
        s.level = s.faces.iter().sum::<f32>() / 4.0;
    }
    if let Some(m) = v.master_mode.as_mut() {
        m.mode = if nav {
            pb::VehicleMasterMode::Navigation
        } else {
            pb::VehicleMasterMode::Scm
        } as i32;
    }
    if let Some(q) = v.quantum_travel.as_mut() {
        let dest = if t < 60.0 { "ArcCorp" } else { "Area 18" };
        q.state = q_state.unwrap_or(Q::Idle) as i32;
        q.spool_ratio = if quantum { spool.clamp(0.0, 1.0) } else { 0.0 };
        q.calibration_ratio = if quantum { calib.clamp(0.0, 1.0) } else { 0.0 };
        q.destination = quantum.then(|| pb::LocationName {
            id: dest.to_lowercase().replace(' ', ""),
            display_name: dest.into(),
        });
        q.eta_seconds = traveling.then_some(q_left);
        q.remaining_distance_m = traveling.then(|| f64::from(q_left / q_total) * 28.0e9);
    }
    if let Some(w) = f.weapons.as_mut() {
        for x in &mut w.weapons {
            x.is_powered = combat;
            x.ready_to_fire = combat;
        }
        w.preset_name = if mode == M::Missile {
            "Missiles"
        } else {
            "Guns"
        }
        .into();
    }
    if t >= 155.0 {
        drive_area18(f, t);
    }
}

/// After the landing at Area 18: out of the ship on foot (155 s), then a ride in a ground
/// vehicle through the city to the warehouse (160 s to 199 s), then on foot again from 201 s,
/// thirsty after the trip, until the loop ends.
fn drive_area18(f: &mut pb::TelemetryStreamResponse, t: f32) {
    let riding = (160.0..201.0).contains(&t);
    if !riding && let Some(v) = f.actor.as_mut().and_then(|a| a.vitals.as_mut()) {
        // Hydration running low on the walk to the warehouse (critical from about 212 s).
        let thirst = if t < 160.0 {
            48.0
        } else {
            keys(t, &[(201.0, 38.0), (220.0, 18.0)])
        };
        v.thirst = gauge(thirst, 100.0);
        v.hunger = gauge(if t < 160.0 { 62.0 } else { 55.0 }, 100.0);
        v.health = gauge(92.0, 100.0);
        v.heart_rate = 82.0 + 6.0 * (t * 0.7).sin();
    }
    if let Some(st) = f.actor.as_mut().and_then(|a| a.state.as_mut()) {
        st.locomotion = if riding {
            pb::ActorLocomotionState::Seated
        } else {
            pb::ActorLocomotionState::OnFoot
        } as i32;
        st.crew_role = if riding {
            pb::ActorCrewRole::Pilot as i32
        } else {
            0
        };
        st.seat_name = if riding { "Driver" } else { "" }.into();
        st.operator_mode = Some(if riding {
            pb::ActorOperatorMode::Flight
        } else {
            pb::ActorOperatorMode::Inactive
        } as i32);
        if let Some(c) = st
            .tracked_contract
            .as_mut()
            .and_then(|c| c.details.as_mut())
        {
            let done = t >= 199.0;
            c.current_objective = Some(pb::ContractObjective {
                text: if done {
                    "Contract complete"
                } else {
                    "Drive the cargo to the Area 18 warehouse"
                }
                .into(),
            });
            c.objectives_completed = 1 + u32::from(done);
        }
    }
    if let Some(e) = f.actor.as_mut().and_then(|a| a.environment.as_mut()) {
        e.breathable_atmosphere = true;
    }
    f.weapons = None;
    if !riding {
        f.vehicle = None;
        return;
    }
    let Some(v) = f.vehicle.as_mut().and_then(|v| v.state.as_mut()) else {
        return;
    };
    v.name = "Ursa Rover".into();
    v.class_name = "RSI_Ursa_Rover".into();
    v.manufacturer = "Roberts Space Industries".into();
    v.r#type = pb::VehicleType::Ground as i32;
    v.shields = None;
    v.quantum_travel = None;
    v.master_mode = None;
    if let Some(a) = v.annunciators.as_mut() {
        *a = pb::VehicleAnnunciator::default();
        let ok = ann(false, false);
        (a.pwr, a.wpn, a.thr, a.shld, a.cool) = (ok, ok, ok, ok, ok);
        (a.qdrv, a.radr, a.prox, a.hit, a.misl) = (ok, ok, ok, ok, ok);
    }
    if let Some(p) = v.power.as_mut() {
        p.engines = true;
        p.weapons = false;
    }
    // Speed (m/s) along the ride: off the pad, through the streets, slowing for the corners,
    // stopping at the warehouse.
    const RIDE: &[(f32, f32)] = &[
        (160.0, 0.0),
        (164.0, 11.0),
        (171.0, 19.0),
        (176.0, 7.0),
        (182.0, 21.0),
        (190.0, 16.0),
        (195.0, 6.0),
        (199.0, 0.0),
    ];
    let speed = keys(t, RIDE);
    // Gentle ups and downs along the road (by the distance driven, so they stop when parked):
    // the elevation and its rate (the slope on the drive display).
    let w = 0.012;
    let dist = integral(t, RIDE);
    let elevation = 132.0 + 9.0 * (dist * w).sin();
    let climb = 9.0 * w * (dist * w).cos() * speed;
    if let Some(fl) = v.flight.as_mut() {
        if let Some(s) = fl.state.as_mut() {
            s.is_landed = speed < 0.1;
            s.gear = None;
            s.vtol = None;
        }
        if let Some(s) = fl.settings.as_mut() {
            s.ifcs_speed_limiter = avail(false);
            s.ifcs_esp = avail(true);
            s.ifcs_cruise_mode = avail((182.0..190.0).contains(&t));
        }
        if let Some(i) = fl.instruments.as_mut() {
            i.speed = speed;
            i.altitude = Some(elevation);
            i.radar_altitude = 0.9;
            i.vertical_speed_indicator = climb;
            i.heading = keys(
                t,
                &[
                    (160.0, 271.0),
                    (172.0, 271.0),
                    (176.0, 180.0),
                    (186.0, 182.0),
                    (190.0, 225.0),
                    (199.0, 236.0),
                ],
            );
            i.hydrogen_fuel = 0.74 - (t - 160.0) * 0.001;
            i.quantum_fuel = None;
            i.boost = None;
            i.atmospheric_density = 0.9;
            if let Some(g) = i.g_meter.as_mut() {
                g.current = 1.0 + 0.15 * (t * 1.7).sin().abs();
            }
        }
    }
}

type FrameStream = Pin<Box<dyn Stream<Item = Result<pb::TelemetryStreamResponse, Status>> + Send>>;

#[tonic::async_trait]
impl GameTelemetryService for Arc<Mock> {
    type TelemetryStreamStream = FrameStream;

    async fn telemetry_stream(
        &self,
        req: Request<pb::TelemetryStreamRequest>,
    ) -> Result<Response<Self::TelemetryStreamStream>, Status> {
        self.authorize(&req)?;
        println!("client connected");
        let (tx, rx) = tokio::sync::mpsc::channel(16);
        let me = self.clone();
        tokio::spawn(async move {
            let mut tick = tokio::time::interval(Duration::from_secs_f32(1.0 / me.rate));
            let mut seq = 0u64;
            loop {
                tick.tick().await;
                seq += 1;
                if tx.send(Ok(me.frame(seq))).await.is_err() {
                    println!("client gone");
                    return;
                }
            }
        });
        Ok(Response::new(Box::pin(
            tokio_stream::wrappers::ReceiverStream::new(rx),
        )))
    }

    async fn trigger_game_action(
        &self,
        req: Request<pb::TriggerGameActionRequest>,
    ) -> Result<Response<pb::TriggerGameActionResponse>, Status> {
        self.authorize(&req)?;
        let r = req.into_inner();
        let known = apply(&mut self.ship.lock().unwrap(), &r.action_name);
        println!(
            "action {} (hold {:?}) -> {}",
            r.action_name,
            r.hold_ms,
            if known { "OK" } else { "UNKNOWN" }
        );
        Ok(Response::new(pb::TriggerGameActionResponse {
            status: if known {
                pb::TriggerGameActionStatus::Ok
            } else {
                pb::TriggerGameActionStatus::UnknownAction
            } as i32,
            message: String::new(),
        }))
    }

    async fn list_triggerable_actions(
        &self,
        req: Request<pb::ListTriggerableActionsRequest>,
    ) -> Result<Response<pb::ListTriggerableActionsResponse>, Status> {
        self.authorize(&req)?;
        Ok(Response::new(pb::ListTriggerableActionsResponse {
            actions: ACTIONS
                .iter()
                .map(|(n, c, h)| pb::TriggerableAction {
                    action_name: (*n).into(),
                    category: (*c).into(),
                    holdable: *h,
                })
                .collect(),
        }))
    }
}

/// Prints what ScMon forwards: POST / (JSON) and WebSocket /ws.
async fn sink(port: u16) {
    use axum::extract::ws::{Message, WebSocketUpgrade};
    use axum::routing::{get, post};
    let app = axum::Router::new()
        .route(
            "/",
            post(|body: String| async move {
                println!(
                    "POST {} bytes: {}",
                    body.len(),
                    &body[..body.len().min(300)]
                );
                "ok"
            }),
        )
        .route(
            "/ws",
            get(|ws: WebSocketUpgrade| async move {
                ws.on_upgrade(|mut socket| async move {
                    println!("WebSocket connected");
                    while let Some(Ok(msg)) = socket.recv().await {
                        if let Message::Text(t) = msg {
                            println!("WS {} bytes: {}", t.len(), &t[..t.len().min(300)]);
                        }
                    }
                    println!("WebSocket closed");
                })
            }),
        );
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", port))
        .await
        .expect("bind sink");
    println!("sink on http://127.0.0.1:{port}/ and ws://127.0.0.1:{port}/ws");
    axum::serve(listener, app).await.expect("sink");
}

fn arg(args: &[String], name: &str) -> Option<String> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1).cloned())
}

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(p) = arg(&args, "--sink") {
        sink(p.parse().expect("--sink PORT")).await;
        return;
    }
    let port: u16 = arg(&args, "--port")
        .and_then(|p| p.parse().ok())
        .unwrap_or(2942);
    let quantum_loop: Option<u64> = arg(&args, "--quantum-loop").and_then(|n| n.parse().ok());
    let game_log = arg(&args, "--log");
    let mock = Arc::new(Mock {
        game_log: game_log.is_some(),
        rate: arg(&args, "--rate")
            .and_then(|r| r.parse().ok())
            .unwrap_or(18.0),
        shards: arg(&args, "--shards").and_then(|n| n.parse().ok()),
        walk: arg(&args, "--walk").and_then(|w| w.parse().ok()),
        quantum_loop,
        scenario: match arg(&args, "--scenario").as_deref() {
            Some("area18") => Some(Scenario::Area18),
            Some("onfoot") => Some(Scenario::OnFoot),
            _ => None,
        },
        from: arg(&args, "--from")
            .and_then(|n| n.parse().ok())
            .unwrap_or(0.0),
        space: args.iter().any(|a| a == "--space"),
        g_max: arg(&args, "--g-max")
            .and_then(|v| v.parse().ok())
            .unwrap_or(9.0),
        hull: arg(&args, "--hull").and_then(|v| Level::parse(&v)),
        shields: arg(&args, "--shields").and_then(|v| Level::parse(&v)),
        fuel: arg(&args, "--fuel").and_then(|v| Level::parse(&v)),
        fault: args.iter().any(|a| a == "--fault"),
        role: match arg(&args, "--role").as_deref() {
            Some("gunner") => pb::ActorCrewRole::Gunner,
            Some("crew") => pb::ActorCrewRole::Crew,
            _ => pb::ActorCrewRole::Pilot,
        },
        loading: arg(&args, "--loading")
            .and_then(|n| n.parse().ok())
            .unwrap_or(0.0),
        vehicle: match arg(&args, "--vehicle").as_deref() {
            Some("ground") => pb::VehicleType::Ground,
            Some("gravlev") => pb::VehicleType::Gravlev,
            Some("boat") => pb::VehicleType::Boat,
            _ => pb::VehicleType::Spaceship,
        },
        makers: arg(&args, "--maker")
            .map(|m| m.split(',').map(|c| c.trim().to_uppercase()).collect())
            .unwrap_or_default(),
        started: Instant::now(),
        ship: Arc::new(Mutex::new(ShipState {
            gear_down: quantum_loop.is_none() && !args.iter().any(|a| a == "--space"),
            ..ShipState::default()
        })),
        passphrase: arg(&args, "--passphrase"),
        wrong: Mutex::new((0, None)),
    });
    if let Some(path) = game_log {
        std::thread::spawn(move || {
            if let Err(e) = write_log(&path) {
                eprintln!("{path}: {e}");
            }
        });
    }
    println!(
        "mock game telemetry on 127.0.0.1:{port}{}",
        if mock.passphrase.is_some() {
            ", passphrase required"
        } else {
            ""
        }
    );
    tonic::transport::Server::builder()
        .add_service(GameTelemetryServiceServer::new(mock))
        .serve(([127, 0, 0, 1], port).into())
        .await
        .expect("serving");
}

/// The contract runs out 47 minutes after the start.
static CONTRACT_ENDS: std::sync::LazyLock<i64> = std::sync::LazyLock::new(|| {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64 + 47 * 60_000)
});

/// The balance: a trickle every 10 s, a contract reward every 40 s and a purchase 20 s after
/// each, so the wallet goes up and down in steps of every size.
fn wallet(t: f32) -> i64 {
    let s = t.max(0.0) as i64;
    1_284_560 + s / 10 * 25 + s / 40 * 12_500 - (s + 20) / 40 * 3_240
}

/// A vehicle's class name for a manufacturer's code (`--maker`).
fn sample_ship(code: &str) -> String {
    let ship = match code {
        "AEGS" => "Gladius",
        "ANVL" => "Carrack",
        "ARGO" => "MOLE",
        "BANU" => "Defender",
        "CNOU" => "Nomad",
        "CRUS" => "Star_Runner",
        "DRAK" => "Corsair",
        "ESPR" => "Prowler",
        "GAMA" => "Railen",
        "GLSN" => "Shiv",
        "GRIN" => "ROC",
        "KRIG" => "P52_Merlin",
        "MISC" => "Freelancer",
        "MRAI" => "Guardian",
        "ORIG" => "300i",
        "RSI" => "Zeus",
        "TMBL" => "Cyclone",
        "VNCL" => "Glaive",
        "XIAN" => "Scout",
        _ => "Prototype",
    };
    format!("{code}_{ship}")
}
