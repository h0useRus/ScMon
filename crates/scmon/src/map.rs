//! The game's protobuf sections to the API's resource model (`scmon_model`). Renamed or moved
//! proto fields only touch this file.

use scmon_model as m;

use crate::pb;

/// The game sends float max (3.4028235e38) for "no value" (altitude far from a surface).
pub fn flt(v: f32) -> Option<f32> {
    (v.is_finite() && v.abs() < 1.0e38).then_some(v)
}

fn text(s: &str) -> Option<String> {
    (!s.is_empty()).then(|| s.to_string())
}

/// Drops the entity id the game appends: `DRAK_Corsair_932094968882` -> `DRAK_Corsair`.
pub fn strip_id(raw: &str) -> &str {
    match raw.rsplit_once('_') {
        Some((head, id)) if id.len() >= 6 && id.bytes().all(|b| b.is_ascii_digit()) => head,
        _ => raw,
    }
}

/// Manufacturer codes that start the game's class names.
const MAKERS: &[(&str, &str)] = &[
    ("AEGS", "Aegis Dynamics"),
    ("ANVL", "Anvil Aerospace"),
    ("AOPOA", "Aopoa"),
    ("ARGO", "Argo Astronautics"),
    ("BANU", "Banu"),
    ("CNOU", "Consolidated Outland"),
    ("CRUS", "Crusader Industries"),
    ("DRAK", "Drake Interplanetary"),
    ("ESPR", "Esperia"),
    ("GAMA", "Gatac Manufacture"),
    ("GLSN", "Grey's Market"),
    ("GRIN", "Greycat Industrial"),
    ("KRIG", "Kruger Intergalactic"),
    ("MISC", "MISC"),
    ("MRAI", "Mirai"),
    ("ORIG", "Origin Jumpworks"),
    ("RSI", "Roberts Space Industries"),
    ("TMBL", "Tumbril Land Systems"),
    ("VNCL", "Vanduul"),
    ("XIAN", "Aopoa"),
    ("XNAA", "Aopoa"),
];

/// A readable name and the manufacturer from a class name: `DRAK_Corsair` -> (`Corsair`,
/// `Drake Interplanetary`); unknown prefixes stay in the name.
pub fn split_class(class: &str) -> (String, Option<&'static str>) {
    let class = strip_id(class);
    let (maker, rest) = match class.split_once('_') {
        Some((code, rest)) => match MAKERS.iter().find(|(c, _)| c.eq_ignore_ascii_case(code)) {
            Some((_, name)) => (Some(*name), rest),
            None => (None, class),
        },
        None => (None, class),
    };
    // Mirai's first ships still carry the code of its parent company.
    let maker = match rest.split('_').next() {
        Some("Fury" | "Razor") if maker == Some("MISC") => Some("Mirai"),
        _ => maker,
    };
    // AI and mission variants: `MISC_Freelancer_PU_AI_CRIM`.
    let rest = rest.split_once("_PU_").map_or(rest, |(head, _)| head);
    (rest.replace('_', " "), maker)
}

/// `DRAK_Corsair_Seat_Pilot_932094968980` -> `Pilot`.
fn seat_name(raw: &str) -> Option<String> {
    let raw = strip_id(raw);
    if raw.is_empty() {
        return None;
    }
    let short = match raw.find("_Seat_") {
        Some(i) if i + 6 < raw.len() => &raw[i + 6..],
        _ => raw,
    };
    Some(short.replace('_', " "))
}

fn gauge(g: &Option<pb::Gauge>) -> Option<m::Gauge> {
    g.as_ref().map(|g| m::Gauge::new(g.current, g.max))
}

fn place(p: &pb::LocationName) -> m::Place {
    m::Place {
        id: p.id.clone(),
        name: if p.display_name.is_empty() {
            p.id.clone()
        } else {
            p.display_name.clone()
        },
    }
}

/// Values that look like percents (above 1.0) become ratios.
fn ratio(v: f32) -> f32 {
    if v > 1.0 {
        (v / 100.0).min(1.0)
    } else {
        v.max(0.0)
    }
}

// ------------------------------------------------------------------ session

pub fn session(game: Option<&pb::GameFrame>, header: Option<&pb::FrameHeader>) -> m::Session {
    let mut s = m::Session {
        game_time_unix_ms: header.map(|h| h.game_time_unix_ms).filter(|t| *t > 0),
        ..m::Session::default()
    };
    if let Some(g) = game {
        s.state = match pb::GameState::try_from(g.state) {
            Ok(pb::GameState::FrontEnd) => m::GameState::FrontEnd,
            Ok(pb::GameState::Loading) => m::GameState::Loading,
            Ok(pb::GameState::InGame) => m::GameState::InGame,
            _ => m::GameState::Unknown,
        };
        s.menu_open = g.menu_open;
        s.game_mode = text(&g.game_mode);
        s.game_mode_name = s.game_mode.as_deref().map(mode_name);
        if let Some(d) = &g.debug {
            s.universe_time_unix_ms =
                (d.universe_time_unix_ms > 0).then_some(d.universe_time_unix_ms);
            s.shard_id = d.shard_id.as_deref().and_then(text);
            s.shard_name = d.shard_name.as_deref().and_then(text);
        }
    }
    s
}

/// A game mode in words: `EA_FreeFlight` (of Arena Commander) is `Free Flight`.
fn mode_name(id: &str) -> String {
    match id {
        "SC_Default" => return "Persistent Universe".into(),
        "SC_Frontend" => return "Menus".into(),
        _ => {}
    }
    let rest = id.strip_prefix("EA_").or_else(|| id.strip_prefix("SC_"));
    let mut out = String::new();
    for c in rest.filter(|r| !r.is_empty()).unwrap_or(id).chars() {
        let word = c.is_uppercase() && out.ends_with(|p: char| p.is_lowercase());
        if (word || c == '_') && !out.is_empty() {
            out.push(' ');
        }
        if c != '_' {
            out.push(c);
        }
    }
    out
}

pub fn performance(d: &pb::GameDebugInfo) -> m::Performance {
    m::Performance {
        fps: d.fps,
        frame_time_ms: d.frame_time_ms,
        main_thread_ms: d.main_thread_ms,
        render_thread_ms: d.render_thread_ms,
        gpu_ms: d.gpu_ms,
        vram_used_mb: d.vram.as_ref().map(|v| v.used_mb),
        vram_budget_mb: d.vram.as_ref().map(|v| v.budget_mb),
    }
}

pub fn network(d: &pb::GameDebugInfo) -> Option<m::Network> {
    if d.network.is_none() && d.server.is_none() {
        return None;
    }
    let n = d.network.as_ref();
    let s = d.server.as_ref();
    Some(m::Network {
        ping_ms: n.map(|n| n.ping_ms),
        // Before the clamp: no value comes as the largest number.
        packet_loss_ratio: n
            .map(|n| n.packet_loss_percent)
            .filter(|p| (0.0..1e6).contains(p))
            .map(|p| (p / 100.0).min(1.0)),
        bits_per_second_in: n.map(|n| n.bits_per_second_in),
        bits_per_second_out: n.map(|n| n.bits_per_second_out),
        server_fps: s.map(|s| s.fps),
        server_min_frame_time_ms: s.map(|s| s.min_frame_time_ms),
        server_max_frame_time_ms: s.map(|s| s.max_frame_time_ms),
        server_hitch_count: s.map(|s| s.hitch_count),
    })
}

// ------------------------------------------------------------------ player

pub fn player(a: &pb::ActorFrame) -> Option<m::Player> {
    let s = a.state.as_ref()?;
    Some(m::Player {
        name: text(&s.player_name),
        locomotion: locomotion(s.locomotion),
        travel: None,
        crew_role: match pb::ActorCrewRole::try_from(s.crew_role) {
            Ok(pb::ActorCrewRole::Pilot) => m::CrewRole::Pilot,
            Ok(pb::ActorCrewRole::Gunner) => m::CrewRole::Gunner,
            Ok(pb::ActorCrewRole::Crew) => m::CrewRole::Crew,
            _ => m::CrewRole::None,
        },
        seat: seat_name(&s.seat_name),
        operator_mode: s.operator_mode.map(operator_mode),
        crime_stat: s.crime_stat,
    })
}

/// `kind`: of the vehicle the player sits in, when the game sends one.
pub fn travel(player: &m::Player, kind: Option<m::VehicleKind>) -> Option<m::Travel> {
    use m::VehicleKind as K;
    // The menus have a player without a name.
    player.name.as_ref()?;
    if matches!(
        player.locomotion,
        m::Locomotion::OnFoot | m::Locomotion::Eva
    ) {
        return Some(m::Travel::FOOT);
    }
    // `Gunner` is a manned turret; one worked from another seat is `Crew` in the turret mode.
    let turret = player.operator_mode == Some(m::OperatorMode::Turret);
    let role = match player.crew_role {
        m::CrewRole::Crew if turret => m::CrewRole::Gunner,
        role => role,
    };
    let ground = matches!(kind?, K::Ground | K::Gravlev | K::Boat);
    Some(match (ground, role) {
        (false, m::CrewRole::Pilot) => m::Travel::SHIP_PILOT,
        (false, m::CrewRole::Gunner) => m::Travel::SHIP_GUNNER,
        // A passenger has no role.
        (false, m::CrewRole::Crew | m::CrewRole::None) => m::Travel::SHIP_CREW,
        (true, m::CrewRole::Pilot) => m::Travel::VEHICLE_DRIVER,
        (true, m::CrewRole::Gunner) => m::Travel::VEHICLE_GUNNER,
        (true, m::CrewRole::Crew | m::CrewRole::None) => m::Travel::VEHICLE_CREW,
    })
}

pub fn locomotion(v: i32) -> m::Locomotion {
    match pb::ActorLocomotionState::try_from(v) {
        Ok(pb::ActorLocomotionState::OnFoot) => m::Locomotion::OnFoot,
        Ok(pb::ActorLocomotionState::Eva) => m::Locomotion::Eva,
        Ok(pb::ActorLocomotionState::Seated) => m::Locomotion::Seated,
        _ => m::Locomotion::Unknown,
    }
}

fn operator_mode(v: i32) -> m::OperatorMode {
    use pb::ActorOperatorMode as P;
    match P::try_from(v) {
        Ok(P::Inactive) => m::OperatorMode::Inactive,
        Ok(P::Flight) => m::OperatorMode::Flight,
        Ok(P::Combat) => m::OperatorMode::Combat,
        Ok(P::Turret) => m::OperatorMode::Turret,
        Ok(P::Missile) => m::OperatorMode::Missile,
        Ok(P::Scanning) => m::OperatorMode::Scanning,
        Ok(P::Mining) => m::OperatorMode::Mining,
        Ok(P::QuantumNavigation) => m::OperatorMode::QuantumNavigation,
        Ok(P::Refuel) => m::OperatorMode::Refuel,
        Ok(P::Salvage) => m::OperatorMode::Salvage,
        _ => m::OperatorMode::Unknown,
    }
}

pub fn vitals(a: &pb::ActorFrame) -> Option<m::Vitals> {
    let v = a.vitals.as_ref()?;
    Some(m::Vitals {
        health: gauge(&v.health),
        oxygen: gauge(&v.oxygen),
        hunger: gauge(&v.hunger),
        thirst: gauge(&v.thirst),
        body_temperature_c: gauge(&v.body_temperature),
        heart_rate_bpm: v.heart_rate,
        gravity_g: v.gravity,
        pressure: v.pressure,
        intoxication_level: v.intoxication_level,
        // Not in the telemetry: from Game.log (gamelog.rs).
        injuries: None,
    })
}

pub fn environment(a: &pb::ActorFrame) -> Option<m::Environment> {
    let e = a.environment.as_ref()?;
    Some(m::Environment {
        external_temperature_c: e.external_temperature,
        radiation_rate: e.ambient_radiation_rate,
        breathable: e.breathable_atmosphere,
        air: Some(air(
            e.breathable_atmosphere,
            a.vitals.as_ref().map(|v| v.pressure),
        )),
    })
}

/// Under this pressure, atm, there is next to no air.
const VACUUM: f32 = 0.01;

fn air(breathable: bool, pressure: Option<f32>) -> m::Air {
    if breathable {
        m::Air::Breathable
    } else if pressure.is_some_and(|p| p < VACUUM) {
        m::Air::Vacuum
    } else {
        m::Air::Unbreathable
    }
}

pub fn location(a: &pb::ActorFrame) -> Option<m::Location> {
    let l = a.state.as_ref()?.location.as_ref()?;
    Some(m::Location {
        hierarchy: l.hierarchy.iter().map(place).collect(),
        jurisdiction: l.jurisdiction.as_ref().map(place),
        armistice_zone: l.armistice_zone,
        monitored_space: None,
    })
}

pub fn wallet(a: &pb::ActorFrame) -> Option<m::Wallet> {
    Some(m::Wallet {
        balance_auec: a.state.as_ref()?.uec_balance,
    })
}

pub fn contract(a: &pb::ActorFrame) -> Option<m::Contract> {
    let c = a.state.as_ref()?.tracked_contract.as_ref()?;
    let d = c.details.as_ref()?;
    Some(m::Contract {
        id: d.contract_id.clone(),
        title: d.title.clone(),
        giver: d.giver_name.clone(),
        objective: d.current_objective.as_ref().and_then(|o| text(&o.text)),
        objectives_completed: d.objectives_completed,
        objectives_total: d.objectives_total,
        progress_ratio: (d.objectives_total > 0)
            .then(|| d.objectives_completed as f32 / d.objectives_total as f32),
        ends_at_unix_ms: d.ends_at_unix_ms,
        seconds_left: seconds_left(d.ends_at_unix_ms, crate::now_ms()),
        revision: c.revision,
    })
}

fn seconds_left(ends_at: Option<i64>, now: i64) -> Option<u64> {
    let end = ends_at.filter(|t| *t > 0)?;
    Some(end.saturating_sub(now).max(0) as u64 / 1000)
}

// ------------------------------------------------------------------ vehicle

fn state(v: &pb::VehicleFrame) -> Option<&pb::VehicleState> {
    v.state.as_ref()
}

pub fn vehicle(v: &pb::VehicleFrame) -> Option<m::Vehicle> {
    let s = state(v)?;
    // Without a class name, fall back on the entity name (`DRAK_Corsair_932094968882`).
    let class = if s.class_name.is_empty() {
        strip_id(&s.name)
    } else {
        &s.class_name
    };
    let (short, maker) = split_class(class);
    let raw_name = strip_id(&s.name);
    Some(m::Vehicle {
        name: if raw_name.is_empty() || raw_name == class {
            short
        } else {
            s.name.clone()
        },
        class_name: s.class_name.clone(),
        manufacturer: if s.manufacturer.is_empty() {
            maker.unwrap_or_default().to_string()
        } else {
            s.manufacturer.clone()
        },
        kind: match pb::VehicleType::try_from(s.r#type) {
            Ok(pb::VehicleType::Spaceship) => m::VehicleKind::Spaceship,
            Ok(pb::VehicleType::Ground) => m::VehicleKind::Ground,
            Ok(pb::VehicleType::Gravlev) => m::VehicleKind::Gravlev,
            Ok(pb::VehicleType::Boat) => m::VehicleKind::Boat,
            _ => m::VehicleKind::Unknown,
        },
        health_ratio: s.health.map(ratio),
        is_landed: s
            .flight
            .as_ref()
            .and_then(|f| f.state.as_ref())
            .map(|st| st.is_landed),
    })
}

pub fn flight(v: &pb::VehicleFrame) -> Option<m::Flight> {
    let i = state(v)?.flight.as_ref()?.instruments.as_ref()?;
    Some(m::Flight {
        speed_mps: i.speed,
        altitude_m: i.altitude.and_then(flt),
        radar_altitude_m: flt(i.radar_altitude),
        vertical_speed_mps: i.vertical_speed_indicator,
        heading_deg: i.heading,
        g_load: i.g_meter.as_ref().map(|g| g.current),
        // 0 while landed / unknown.
        g_load_max: i.g_meter.as_ref().map(|g| g.max).filter(|m| *m > 0.0),
        atmospheric_density: i.atmospheric_density,
        controls: None,
    })
}

/// In space 5.0 freezes the heading and sends no altitude and a climb of exactly 0 (inside a
/// station or near a planet the climb is live).
pub fn no_rotation(f: &m::Flight) -> bool {
    f.altitude_m.is_none() && f.vertical_speed_mps == 0.0
}

fn assist(a: &Option<pb::Availability>) -> Option<m::Assist> {
    a.as_ref().map(|a| m::Assist {
        enabled: a.enabled,
        active: a.active,
    })
}

pub fn assists(v: &pb::VehicleFrame) -> Option<m::Assists> {
    let s = state(v)?.flight.as_ref()?.settings.as_ref()?;
    Some(m::Assists {
        coupled: assist(&s.ifcs_coupled),
        esp: assist(&s.ifcs_esp),
        gravity_compensation: assist(&s.ifcs_gravity_compensation),
        g_safe: assist(&s.ifcs_g_safe),
        cruise: assist(&s.ifcs_cruise_mode),
        speed_limiter: assist(&s.ifcs_speed_limiter),
        proximity_assist: assist(&s.ifcs_proximity_assist),
        proximity_assist_landing: assist(&s.ifcs_proximity_assist_landing),
        stability: assist(&s.ifcs_stability),
        core: assist(&s.ifcs_core),
        wind_compensation: assist(&s.ifcs_wind_compensation),
        command_behaviour: assist(&s.ifcs_command_behaviour),
        spacebrake_enables_boost: s.ifcs_spacebreak_enables_boost,
        g_safe_disabled_by_boost: s.ifcs_g_safe_disabled_by_boost,
    })
}

pub fn hud(v: &pb::VehicleFrame) -> Option<m::Hud> {
    let s = state(v)?.flight.as_ref()?.settings.as_ref()?;
    Some(m::Hud {
        advanced_scm: s.advanced_hud_enabled_scm,
        advanced_nav: s.advanced_hud_enabled_nav,
        labels: s.advanced_hud_labels,
        course_prediction: s.course_prediction,
        night_vision: s.flight_light_amplification,
    })
}

pub fn boost(v: &pb::VehicleFrame) -> Option<m::Boost> {
    let b = state(v)?
        .flight
        .as_ref()?
        .instruments
        .as_ref()?
        .boost
        .as_ref()?;
    Some(m::Boost {
        engaged: b.engaged,
        output_ratio: ratio(b.output),
        reserves_ratio: ratio(b.reserves),
        critical: b.critical,
    })
}

pub fn fuel(v: &pb::VehicleFrame) -> Option<m::Fuel> {
    let i = state(v)?.flight.as_ref()?.instruments.as_ref()?;
    Some(m::Fuel {
        hydrogen_ratio: ratio(i.hydrogen_fuel),
        quantum_ratio: i.quantum_fuel.map(ratio),
    })
}

fn deployment(v: i32) -> m::Deployment {
    use pb::VehicleComponentDeploymentState as P;
    match P::try_from(v) {
        Ok(P::Retracted) => m::Deployment::Retracted,
        Ok(P::Deploying) => m::Deployment::Deploying,
        Ok(P::Deployed) => m::Deployment::Deployed,
        Ok(P::Retracting) => m::Deployment::Retracting,
        _ => m::Deployment::Unknown,
    }
}

pub fn landing_gear(v: &pb::VehicleFrame) -> Option<m::LandingGear> {
    let st = state(v)?.flight.as_ref()?.state.as_ref()?;
    Some(m::LandingGear {
        gear: st.gear.map(deployment),
        vtol: st.vtol.map(deployment),
        transformation: st.transformation.map(deployment),
    })
}

pub fn lights(v: &pb::VehicleFrame) -> Option<m::Lights> {
    Some(m::Lights {
        on: state(v)?.lights_enabled,
    })
}

pub fn power(v: &pb::VehicleFrame) -> Option<m::Power> {
    let p = state(v)?.power.as_ref()?;
    Some(m::Power {
        powerplants: p.powerplants,
        engines: p.engines,
        weapons: p.weapons,
        coolers: p.coolers,
        life_support: p.life_support,
        gravity_generators: p.gravity_generators,
        sensors: p.sensors,
        shield_generators: p.shield_generators,
        shield_emitters: p.shield_emitters,
        // Not in the telemetry schema (VehiclePowerState has only on/off per system).
        pips: None,
    })
}

pub fn shields(v: &pb::VehicleFrame) -> Option<m::Shields> {
    let s = state(v)?.shields.as_ref()?;
    Some(m::Shields {
        level_ratio: ratio(s.level),
        faces: s.faces.iter().copied().map(ratio).collect(),
    })
}

pub fn doors(v: &pb::VehicleFrame) -> Option<m::Doors> {
    let d = state(v)?.doors.as_ref()?;
    Some(m::Doors {
        open: match pb::DoorOpenState::try_from(d.open_state) {
            Ok(pb::DoorOpenState::Opened) => Some(true),
            Ok(pb::DoorOpenState::Closed) => Some(false),
            _ => None,
        },
        locked: match pb::DoorLockState::try_from(d.lock_state) {
            Ok(pb::DoorLockState::Locked) => Some(true),
            Ok(pb::DoorLockState::Unlocked) => Some(false),
            _ => None,
        },
    })
}

pub fn master_mode(v: &pb::VehicleFrame) -> Option<m::MasterMode> {
    let mm = state(v)?.master_mode.as_ref()?;
    Some(m::MasterMode {
        mode: match pb::VehicleMasterMode::try_from(mm.mode) {
            Ok(pb::VehicleMasterMode::Navigation) => m::MasterModeKind::Nav,
            Ok(pb::VehicleMasterMode::Scm) => m::MasterModeKind::Scm,
            Ok(pb::VehicleMasterMode::Stealth) => m::MasterModeKind::Stealth,
            _ => m::MasterModeKind::Unknown,
        },
        spooled: mm.spooled,
    })
}

pub fn quantum(v: &pb::VehicleFrame) -> Option<m::Quantum> {
    let q = state(v)?.quantum_travel.as_ref()?;
    use pb::QuantumTravelState as P;
    Some(m::Quantum {
        state: match P::try_from(q.state) {
            Ok(P::Off) => m::QuantumState::Off,
            Ok(P::Idle) => m::QuantumState::Idle,
            Ok(P::Aligning) => m::QuantumState::Aligning,
            Ok(P::Traveling) => m::QuantumState::Traveling,
            Ok(P::Cooldown) => m::QuantumState::Cooldown,
            _ => m::QuantumState::Unknown,
        },
        spool_ratio: ratio(q.spool_ratio),
        calibration_ratio: ratio(q.calibration_ratio),
        destination: q.destination.as_ref().map(place),
        target_selected: q.destination.is_some(),
        eta_s: q.eta_seconds.and_then(flt),
        distance_m: q
            .remaining_distance_m
            .filter(|d| d.is_finite() && *d < 1.0e38),
    })
}

fn warning(v: i32) -> m::WarningLevel {
    use pb::AnnunciatorState as P;
    match P::try_from(v) {
        Ok(P::Nominal) => m::WarningLevel::Nominal,
        Ok(P::Off) => m::WarningLevel::Off,
        Ok(P::MinorFlashing) => m::WarningLevel::MinorFlashing,
        Ok(P::MinorOn) => m::WarningLevel::Minor,
        Ok(P::MajorFlashing) => m::WarningLevel::MajorFlashing,
        Ok(P::MajorOn) => m::WarningLevel::Major,
        _ => m::WarningLevel::Unknown,
    }
}

pub fn warnings(v: &pb::VehicleFrame) -> Option<m::Warnings> {
    let a = state(v)?.annunciators.as_ref()?;
    Some(m::Warnings {
        pwr: warning(a.pwr),
        wpn: warning(a.wpn),
        thr: warning(a.thr),
        shld: warning(a.shld),
        cool: warning(a.cool),
        qdrv: warning(a.qdrv),
        radr: warning(a.radr),
        prox: warning(a.prox),
        hit: warning(a.hit),
        misl: warning(a.misl),
    })
}

// ------------------------------------------------------------------ weapons, turret, haptics

pub fn weapons(w: &pb::WeaponsFrame) -> m::Weapons {
    let s = w.settings.unwrap_or_default();
    m::Weapons {
        preset_index: w.preset_index,
        preset_name: w.preset_name.clone(),
        weapons: w
            .weapons
            .iter()
            .map(|x| m::Weapon {
                name: x.name.clone(),
                powered: x.is_powered,
                ready: x.ready_to_fire,
                in_preset: x.contained_in_preset,
            })
            .collect(),
        settings: m::WeaponSettings {
            gimbals_locked: s.gimbals_locked,
            staggered_fire: s.staggered_fire,
            precision_lines: s.precision_lines,
            magnified_ui: s.magnified_ui,
            fallback_convergence_distance: s.fallback_convergence_distance,
            lag_pips: s.use_lag_pips,
            single_pips: s.use_single_pips,
            fading_pips: s.use_fading_pips,
        },
    }
}

pub fn countermeasures(w: &pb::WeaponsFrame) -> m::Countermeasures {
    let mut c = m::Countermeasures::default();
    for cm in &w.countermeasures {
        match pb::CountermeasureType::try_from(cm.r#type) {
            Ok(pb::CountermeasureType::Decoy) => c.decoy = Some(cm.amount),
            Ok(pb::CountermeasureType::Noise) => c.noise = Some(cm.amount),
            _ => {}
        }
    }
    c
}

pub fn turret(t: &pb::TurretFrame) -> m::Turret {
    m::Turret {
        light_amplification: t.light_amplification,
    }
}

fn axes(a: &Option<pb::FeedbackAxes>) -> m::FeedbackAxes {
    let ax = |x: &Option<pb::AxisFeedback>| {
        x.as_ref()
            .map(|x| m::AxisFeedback {
                resistance: x.resistance,
                damping: x.damping,
            })
            .unwrap_or_default()
    };
    match a {
        Some(a) => m::FeedbackAxes {
            x: ax(&a.x),
            y: ax(&a.y),
            z: ax(&a.z),
        },
        None => m::FeedbackAxes::default(),
    }
}

pub fn haptics(f: &pb::ForceFeedbackFrame) -> m::Haptics {
    m::Haptics {
        angular: axes(&f.angular),
        linear: axes(&f.linear),
        gunfire: f.gunfire,
        stick_shaker: f.stick_shaker,
    }
}

// ------------------------------------------------------------------ events, actions

pub fn game_event(t: i32) -> Option<m::EventKind> {
    use pb::GameEventType as P;
    Some(match P::try_from(t).ok()? {
        P::ActorSpawn => m::EventKind::ActorSpawn,
        P::ActorDead => m::EventKind::ActorDead,
        P::ActorEnterSeat => m::EventKind::ActorEnterSeat,
        P::ActorLeaveSeat => m::EventKind::ActorLeaveSeat,
        P::ActorRespawn => m::EventKind::ActorRespawn,
        P::ActorDowned => m::EventKind::ActorDowned,
        P::Unspecified => return None,
    })
}

pub fn action_status(v: i32) -> m::ActionStatus {
    use pb::TriggerGameActionStatus as P;
    match P::try_from(v) {
        Ok(P::Ok) => m::ActionStatus::Ok,
        Ok(P::UnknownAction) => m::ActionStatus::UnknownAction,
        Ok(P::MapInactive) => m::ActionStatus::MapInactive,
        Ok(P::RateLimited) => m::ActionStatus::RateLimited,
        Ok(P::Failed) => m::ActionStatus::Failed,
        Ok(P::HoldNotAllowed) => m::ActionStatus::HoldNotAllowed,
        Ok(P::Filtered) => m::ActionStatus::Filtered,
        _ => m::ActionStatus::Unspecified,
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn modes_in_words() {
        for (id, name) in [
            ("SC_Default", "Persistent Universe"),
            ("SC_Frontend", "Menus"),
            ("EA_FreeFlight", "Free Flight"),
            ("EA_Team_Elimination", "Team Elimination"),
            ("EA_FPSGunGame", "FPSGun Game"),
            ("EA_", "EA"),
        ] {
            assert_eq!(super::mode_name(id).trim_end(), name);
        }
    }

    #[test]
    fn game_names() {
        use super::*;
        assert_eq!(strip_id("DRAK_Corsair_932094968882"), "DRAK_Corsair");
        assert_eq!(strip_id("ANVL_F7C_Mk2"), "ANVL_F7C_Mk2");
        assert_eq!(
            split_class("DRAK_Corsair"),
            ("Corsair".to_string(), Some("Drake Interplanetary"))
        );
        assert_eq!(split_class("ANVL_F7C_Mk2").0, "F7C Mk2");
        assert_eq!(split_class("MISC_Freelancer_PU_AI_CRIM").0, "Freelancer");
        assert_eq!(split_class("MISC_Fury_LX").1, Some("Mirai"));
        assert_eq!(split_class("MISC_Freelancer").1, Some("MISC"));
        assert_eq!(split_class("GLSN_Shiv").1, Some("Grey's Market"));
        assert_eq!(split_class("Mock Rover"), ("Mock Rover".to_string(), None));
        assert_eq!(
            seat_name("DRAK_Corsair_Seat_Pilot_932094968980").as_deref(),
            Some("Pilot")
        );
        assert_eq!(seat_name(""), None);
    }

    use super::*;

    #[test]
    fn float_max_is_null() {
        assert_eq!(flt(3.402_823_5e38), None);
        assert_eq!(flt(f32::NAN), None);
        assert_eq!(flt(120.5), Some(120.5));
    }

    #[test]
    fn flight_maps_units_and_sentinels() {
        let frame = pb::VehicleFrame {
            state: Some(pb::VehicleState {
                name: "Cutlass Black".into(),
                r#type: pb::VehicleType::Spaceship as i32,
                flight: Some(pb::VehicleFlight {
                    instruments: Some(pb::VehicleFlightInstruments {
                        speed: 210.0,
                        altitude: Some(3.402_823_5e38),
                        radar_altitude: 55.0,
                        hydrogen_fuel: 68.0,
                        ..Default::default()
                    }),
                    ..Default::default()
                }),
                ..Default::default()
            }),
        };
        let f = flight(&frame).unwrap();
        assert_eq!(f.speed_mps, 210.0);
        assert_eq!(f.altitude_m, None);
        assert_eq!(f.radar_altitude_m, Some(55.0));
        assert!(no_rotation(&f));
        let climbing = m::Flight {
            vertical_speed_mps: -0.0007,
            ..f.clone()
        };
        assert!(!no_rotation(&climbing));
        assert_eq!(fuel(&frame).unwrap().hydrogen_ratio, 0.68);
        assert_eq!(vehicle(&frame).unwrap().kind, m::VehicleKind::Spaceship);
        // No power section: the resource is unavailable, not all-false.
        assert!(power(&frame).is_none());
    }

    #[test]
    fn enums_become_short_strings() {
        let json = serde_json::to_value(m::MasterModeKind::Nav).unwrap();
        assert_eq!(json, "nav");
        assert_eq!(locomotion(3), m::Locomotion::Seated);
        let by = |name: Option<&str>, locomotion, kind| {
            let player = m::Player {
                name: name.map(String::from),
                locomotion,
                ..Default::default()
            };
            travel(&player, kind)
        };
        use m::{Locomotion as L, Travel as T, VehicleKind as K};
        let me = Some("Pilot");
        assert_eq!(by(me, L::Seated, Some(K::Spaceship)), Some(T::SHIP_CREW));
        for k in [K::Ground, K::Gravlev, K::Boat] {
            assert_eq!(by(me, L::Seated, Some(k)), Some(T::VEHICLE_CREW));
        }
        // On foot also while the vehicle just left is still sent.
        assert_eq!(by(me, L::OnFoot, Some(K::Spaceship)), Some(T::FOOT));
        assert_eq!(by(me, L::Eva, None), Some(T::FOOT));
        assert_eq!(by(me, L::Seated, None), None);
        assert_eq!(by(None, L::OnFoot, None), None, "the menus");
        let seat = |crew_role, mode, kind| {
            let player = m::Player {
                name: Some("Pilot".into()),
                locomotion: L::Seated,
                crew_role,
                operator_mode: Some(mode),
                ..Default::default()
            };
            travel(&player, Some(kind)).unwrap()
        };
        use m::{CrewRole as R, OperatorMode as O};
        let (ship, tank) = (K::Spaceship, K::Ground);
        assert_eq!(seat(R::Gunner, O::Combat, ship), T::SHIP_GUNNER);
        assert_eq!(seat(R::Gunner, O::Turret, tank), T::VEHICLE_GUNNER);
        assert_eq!(seat(R::Crew, O::Turret, ship), T::SHIP_GUNNER, "remote");
        assert_eq!(seat(R::Crew, O::Scanning, ship), T::SHIP_CREW, "co-pilot");
        assert_eq!(
            seat(R::Pilot, O::Turret, ship),
            T::SHIP_PILOT,
            "still flies"
        );
        assert_eq!(seat(R::Pilot, O::Flight, tank), T::VEHICLE_DRIVER);
        assert_eq!(seat(R::None, O::Inactive, tank), T::VEHICLE_CREW);
        assert_eq!(warning(5), m::WarningLevel::MajorFlashing);
    }

    #[test]
    fn what_the_air_is_like() {
        use m::Air::{Breathable, Unbreathable, Vacuum};
        assert_eq!(super::air(true, Some(1.0)), Breathable);
        assert_eq!(super::air(true, None), Breathable);
        assert_eq!(super::air(false, Some(0.8)), Unbreathable);
        assert_eq!(super::air(false, None), Unbreathable);
        assert_eq!(super::air(false, Some(0.0)), Vacuum);
    }

    #[test]
    fn a_contract_counts_down_to_its_end() {
        assert_eq!(super::seconds_left(Some(271_000), 1_000), Some(270));
        assert_eq!(super::seconds_left(Some(1_000), 5_000), Some(0));
        assert_eq!(super::seconds_left(Some(0), 5_000), None);
        assert_eq!(super::seconds_left(None, 5_000), None);
    }
}
