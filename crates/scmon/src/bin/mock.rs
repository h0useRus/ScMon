//! A fake Star Citizen telemetry service for development and tests (no game needed).
//!
//! ```text
//! scmon-mock [--port 2942] [--mode v5|live410] [--rate 18] [--walk SECONDS]
//!            [--vehicle ship|ground|gravlev|boat]
//! scmon-mock --sink 9000      # prints what ScMon forwards (HTTP POST / and WebSocket /ws)
//! ```
//! `v5` answers the action RPCs and applies actions to its state; `live410` answers them
//! UNIMPLEMENTED like the 4.10 LIVE client. `--walk N` leaves the ship every N seconds.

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

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    V5,
    Live410,
}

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
        }
    }
}

struct Mock {
    mode: Mode,
    rate: f32,
    walk: Option<u64>,
    /// The vehicle the player sits in (`--vehicle`, a spaceship by default).
    vehicle: pb::VehicleType,
    started: Instant,
    ship: Arc<Mutex<ShipState>>,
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
    ("toggle_flashlight", "player", false),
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
        "v_lock_all_doors" => s.doors_locked = true,
        "v_unlock_all_doors" => s.doors_locked = false,
        "v_toggle_qdrive_engagement" => {
            s.quantum_since = match s.quantum_since {
                Some(_) => None,
                None => Some(Instant::now()),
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
        let traveling = s
            .quantum_since
            .is_some_and(|q| q.elapsed() < Duration::from_secs(20));
        let ground = self.vehicle != pb::VehicleType::Spaceship;
        // Ground vehicles always "fly" (they have an altitude and move), slowly.
        let flying = ground || !s.gear_down;
        let speed = if ground {
            wave(15.0, 0.0, 22.0)
        } else if traveling {
            120_000.0
        } else if flying {
            wave(20.0, 80.0, 260.0)
        } else {
            0.0
        };

        let actor = pb::ActorFrame {
            vitals: Some(pb::ActorVitals {
                health: gauge(wave(60.0, 70.0, 100.0), 100.0),
                oxygen: gauge(wave(45.0, 80.0, 100.0), 100.0),
                hunger: gauge(wave(120.0, 30.0, 90.0), 100.0),
                thirst: gauge(wave(90.0, 20.0, 80.0), 100.0),
                body_temperature: gauge(wave(30.0, 36.4, 37.4), 42.0),
                heart_rate: wave(7.0, 68.0, 96.0),
                gravity: if seated && flying { 0.0 } else { 1.0 },
                pressure: 1013.0,
                intoxication_level: 0,
            }),
            state: Some(pb::ActorState {
                locomotion: if seated {
                    pb::ActorLocomotionState::Seated
                } else {
                    pb::ActorLocomotionState::OnFoot
                } as i32,
                crew_role: if seated {
                    pb::ActorCrewRole::Pilot as i32
                } else {
                    0
                },
                seat_name: if seated {
                    "Pilot".into()
                } else {
                    String::new()
                },
                uec_balance: 1_284_560 + (t as i64 / 10) * 25,
                operator_mode: (self.mode == Mode::V5).then_some(if seated {
                    pb::ActorOperatorMode::Flight as i32
                } else {
                    pb::ActorOperatorMode::Inactive as i32
                }),
                location: (self.mode == Mode::V5).then(|| pb::ActorLocation {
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
                tracked_contract: (self.mode == Mode::V5).then(|| pb::ActorContract {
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
                        ends_at_unix_ms: None,
                    }),
                }),
                crime_stat: 0,
                player_name: "Mock Pilot".into(),
            }),
            environment: Some(pb::ActorEnvironment {
                external_temperature: wave(200.0, -15.0, 25.0),
                ambient_radiation_rate: wave(40.0, 0.0, 0.3),
                breathable_atmosphere: !flying,
            }),
        };

        let mut frame = pb::TelemetryStreamResponse {
            header: (self.mode == Mode::V5).then_some(pb::FrameHeader {
                sequence: seq,
                game_time_unix_ms: std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |d| d.as_millis() as i64),
            }),
            actor: Some(actor),
            game: (self.mode == Mode::V5).then(|| pb::GameFrame {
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
                        packet_loss_percent: 0.0,
                        bits_per_second_in: 900_000,
                        bits_per_second_out: 120_000,
                    }),
                    server: Some(pb::ServerPerformance {
                        fps: 30.0,
                        min_frame_time_ms: 30.0,
                        max_frame_time_ms: 40.0,
                        hitch_count: 0,
                    }),
                    universe_time_unix_ms: 0,
                    shard_id: Some("eu-1".into()),
                    shard_name: Some("EUW 042".into()),
                }),
            }),
            ..Default::default()
        };

        if seated {
            let shield_face = |p: f32| if s.shields { wave(p, 0.55, 1.0) } else { 0.0 };
            frame.vehicle = Some(pb::VehicleFrame {
                state: Some(pb::VehicleState {
                    name: if ground {
                        "Mock Rover"
                    } else {
                        "Cutlass Black"
                    }
                    .into(),
                    class_name: if ground {
                        "MOCK_Rover"
                    } else {
                        "DRAK_Cutlass_Black"
                    }
                    .into(),
                    manufacturer: if ground {
                        "ScMon"
                    } else {
                        "Drake Interplanetary"
                    }
                    .into(),
                    r#type: self.vehicle as i32,
                    lights_enabled: s.lights,
                    doors: (self.mode == Mode::V5).then_some(pb::VehicleDoorState {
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
                        cool: ann(false, false),
                        qdrv: ann(false, false),
                        radr: ann(false, false),
                        prox: ann(!s.gear_down && t % 30.0 < 3.0, true),
                        hit: ann(false, false),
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
                            hydrogen_fuel: wave(300.0, 0.4, 0.9),
                            quantum_fuel: Some(0.73),
                            g_meter: Some(pb::Gauge {
                                current: wave(4.0, 0.8, 2.4),
                                max: 9.0,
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
                        level: if s.shields { wave(30.0, 0.7, 1.0) } else { 0.0 },
                        faces: vec![
                            shield_face(11.0),
                            shield_face(13.0),
                            shield_face(17.0),
                            shield_face(19.0),
                        ],
                    }),
                    health: Some(wave(400.0, 0.8, 1.0)),
                    master_mode: Some(pb::VehicleMasterModeState {
                        mode: if s.nav {
                            pb::VehicleMasterMode::Navigation
                        } else {
                            pb::VehicleMasterMode::Scm
                        } as i32,
                        spooled: true,
                    }),
                    quantum_travel: (self.mode == Mode::V5).then(|| pb::VehicleQuantumTravel {
                        state: if traveling {
                            pb::QuantumTravelState::Traveling
                        } else {
                            pb::QuantumTravelState::Idle
                        } as i32,
                        spool_ratio: if traveling { 1.0 } else { 0.0 },
                        calibration_ratio: if traveling { 1.0 } else { 0.0 },
                        destination: traveling.then(|| pb::LocationName {
                            id: "arccorp".into(),
                            display_name: "ArcCorp".into(),
                        }),
                        eta_seconds: s
                            .quantum_since
                            .map(|q| (20.0 - q.elapsed().as_secs_f32()).max(0.0)),
                        remaining_distance_m: s
                            .quantum_since
                            .map(|q| ((20.0 - q.elapsed().as_secs_f64()).max(0.0)) * 2.0e9),
                    }),
                }),
            });
            frame.weapons = Some(pb::WeaponsFrame {
                settings: Some(pb::WeaponsSettings {
                    gimbals_locked: true,
                    staggered_fire: false,
                    ..Default::default()
                }),
                preset_index: 1,
                preset_name: "Guns".into(),
                weapons: [
                    "CF-337 Panther",
                    "CF-337 Panther",
                    "CF-337 Panther",
                    "CF-337 Panther",
                ]
                .iter()
                .map(|n| pb::WeaponState {
                    name: (*n).into(),
                    is_powered: s.weapons,
                    ready_to_fire: s.weapons,
                    contained_in_preset: true,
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
        frame
    }
}

type FrameStream = Pin<Box<dyn Stream<Item = Result<pb::TelemetryStreamResponse, Status>> + Send>>;

#[tonic::async_trait]
impl GameTelemetryService for Arc<Mock> {
    type TelemetryStreamStream = FrameStream;

    async fn telemetry_stream(
        &self,
        _req: Request<pb::TelemetryStreamRequest>,
    ) -> Result<Response<Self::TelemetryStreamStream>, Status> {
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
        if self.mode == Mode::Live410 {
            return Err(Status::unimplemented("not in 4.10"));
        }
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
        _req: Request<pb::ListTriggerableActionsRequest>,
    ) -> Result<Response<pb::ListTriggerableActionsResponse>, Status> {
        if self.mode == Mode::Live410 {
            return Err(Status::unimplemented("not in 4.10"));
        }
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
    let mode = match arg(&args, "--mode").as_deref() {
        Some("live410") => Mode::Live410,
        _ => Mode::V5,
    };
    let mock = Arc::new(Mock {
        mode,
        rate: arg(&args, "--rate")
            .and_then(|r| r.parse().ok())
            .unwrap_or(18.0),
        walk: arg(&args, "--walk").and_then(|w| w.parse().ok()),
        vehicle: match arg(&args, "--vehicle").as_deref() {
            Some("ground") => pb::VehicleType::Ground,
            Some("gravlev") => pb::VehicleType::Gravlev,
            Some("boat") => pb::VehicleType::Boat,
            _ => pb::VehicleType::Spaceship,
        },
        started: Instant::now(),
        ship: Arc::new(Mutex::new(ShipState::default())),
    });
    println!(
        "mock game telemetry ({}) on 127.0.0.1:{port}",
        if mode == Mode::V5 {
            "5.x, actions"
        } else {
            "4.10, read-only"
        }
    );
    tonic::transport::Server::builder()
        .add_service(GameTelemetryServiceServer::new(mock))
        .serve(([127, 0, 0, 1], port).into())
        .await
        .expect("serving");
}
