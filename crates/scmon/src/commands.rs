//! Changes to resources: the desired state is compared with the telemetry and only the
//! actions that make a difference are sent, explicit `*_on` / `*_off` where the game has them
//! (a toggle only where it has nothing else). The same entry points serve HTTP, WebSocket and
//! OSC.

use scmon_model::*;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::error::Fail;
use crate::game::{self, GameLink};
use crate::hub::Hub;
use crate::resources::View;

/// One wanted change: the action to send when the current state differs (or is unknown).
#[derive(Debug, Clone, PartialEq)]
pub struct Step {
    pub action: &'static str,
    pub confirm: bool,
}

/// `want` vs `current`: `None` when it already matches.
fn switch(current: Option<bool>, want: bool, on: &'static str, off: &'static str) -> Option<Step> {
    (current != Some(want)).then_some(Step {
        action: if want { on } else { off },
        confirm: false,
    })
}

/// Only a toggle exists: send it when the state is known to differ.
fn toggle(current: Option<bool>, want: bool, action: &'static str) -> Option<Step> {
    (current.is_some_and(|c| c != want)).then_some(Step {
        action,
        confirm: false,
    })
}

fn body<T: DeserializeOwned>(v: &Value) -> Result<T, Fail> {
    serde_json::from_value(v.clone()).map_err(|e| Fail::bad_request(e.to_string()))
}

/// The actions a PATCH/PUT of `resource` with `value` needs, given the current telemetry.
pub fn plan(view: &View, resource: &str, value: &Value) -> Result<Vec<Step>, Fail> {
    let mut steps = Vec::new();
    match resource.trim_matches('/') {
        "vehicle/lights" => {
            let p: LightsPatch = body(value)?;
            let cur = view.lights().data.map(|l| l.on);
            if let Some(on) = p.on {
                steps.extend(switch(cur, on, "v_lights_on", "v_lights_off"));
            }
        }
        "vehicle/landing-gear" => {
            let p: LandingGearPatch = body(value)?;
            let cur = view.landing_gear().data.unwrap_or_default();
            if let Some(out) = p.gear {
                steps.extend(switch(
                    cur.gear.and_then(|g| g.is_out()),
                    out,
                    "v_deploy_landing_system",
                    "v_retract_landing_system",
                ));
            }
            if let Some(on) = p.vtol {
                steps.extend(switch(
                    cur.vtol.and_then(|g| g.is_out()),
                    on,
                    "v_vtol_on",
                    "v_vtol_off",
                ));
            }
        }
        "vehicle/flight/assists" => {
            let p: AssistsPatch = body(value)?;
            let cur = view.assists().data.unwrap_or_default();
            let active = |a: Option<Assist>| a.map(|a| a.active);
            if let Some(coupled) = p.coupled {
                // The game's switch is "decoupling".
                steps.extend(switch(
                    active(cur.coupled).map(|c| !c),
                    !coupled,
                    "v_ifcs_vector_decoupling_on",
                    "v_ifcs_vector_decoupling_off",
                ));
            }
            if let Some(on) = p.g_safe {
                steps.extend(switch(
                    active(cur.g_safe),
                    on,
                    "v_ifcs_gsafe_on",
                    "v_ifcs_gsafe_off",
                ));
            }
            if let Some(on) = p.proximity_assist {
                steps.extend(switch(
                    active(cur.proximity_assist),
                    on,
                    "v_ifcs_proximity_assist_on",
                    "v_ifcs_proximity_assist_off",
                ));
            }
            if let Some(on) = p.esp {
                steps.extend(toggle(active(cur.esp), on, "v_ifcs_toggle_esp"));
            }
        }
        "vehicle/power" => {
            let p: PowerPatch = body(value)?;
            let cur = view.power().data;
            let get = |f: fn(&Power) -> bool| cur.as_ref().map(f);
            if let Some(on) = p.powerplants {
                steps.extend(
                    switch(
                        get(|p| p.powerplants),
                        on,
                        "v_power_set_on",
                        "v_power_set_off",
                    )
                    .map(|s| Step { confirm: !on, ..s }),
                );
            }
            if let Some(on) = p.engines {
                steps.extend(switch(
                    get(|p| p.engines),
                    on,
                    "v_power_set_thrusters_on",
                    "v_power_set_thrusters_off",
                ));
            }
            if let Some(on) = p.weapons {
                steps.extend(switch(
                    get(|p| p.weapons),
                    on,
                    "v_power_set_weapons_on",
                    "v_power_set_weapons_off",
                ));
            }
            if let Some(on) = p.shield_generators {
                steps.extend(switch(
                    get(|p| p.shield_generators),
                    on,
                    "v_power_set_shields_on",
                    "v_power_set_shields_off",
                ));
            }
        }
        "vehicle/doors" => {
            let p: DoorsPatch = body(value)?;
            let cur = view.doors().data.unwrap_or_default();
            if let Some(open) = p.open {
                steps.extend(
                    switch(cur.open, open, "v_open_all_doors", "v_close_all_doors")
                        .map(|s| Step { confirm: open, ..s }),
                );
            }
            if let Some(locked) = p.locked {
                steps.extend(
                    switch(cur.locked, locked, "v_lock_all_doors", "v_unlock_all_doors").map(|s| {
                        Step {
                            confirm: !locked,
                            ..s
                        }
                    }),
                );
            }
        }
        "vehicle/master-mode" => {
            let p: MasterModePatch = body(value)?;
            let cur = view.master_mode().data.map(|m| m.mode);
            if cur != Some(p.mode) {
                let action = match p.mode {
                    MasterModeKind::Nav => "v_master_mode_set_nav",
                    MasterModeKind::Scm => "v_master_mode_set_scm",
                    _ => return Err(Fail::bad_request("mode must be \"nav\" or \"scm\"")),
                };
                steps.push(Step {
                    action,
                    confirm: false,
                });
            }
        }
        "vehicle/hud" => {
            let p: HudPatch = body(value)?;
            let cur = view.hud().data;
            if let Some(on) = p.night_vision {
                steps.extend(switch(
                    cur.map(|h| h.night_vision),
                    on,
                    "v_light_amplification_on",
                    "v_light_amplification_off",
                ));
            }
            if let Some(on) = p.advanced {
                let nav = view.master_mode().data.map(|m| m.mode) == Some(MasterModeKind::Nav);
                let current = cur.map(|h| if nav { h.advanced_nav } else { h.advanced_scm });
                steps.extend(switch(
                    current,
                    on,
                    "v_flight_advanced_hud_on",
                    "v_flight_advanced_hud_off",
                ));
            }
        }
        other if is_resource(other) => {
            return Err(Fail::new(
                405,
                "read_only",
                format!("{other} cannot be changed"),
            ));
        }
        other => return Err(Fail::not_found(format!("no resource {other}"))),
    }
    Ok(steps)
}

/// Commands that are not states: `POST /<resource>/<command>`.
pub fn command(resource_command: &str) -> Option<Step> {
    let action = match resource_command.trim_matches('/') {
        "vehicle/quantum/engage" => "v_toggle_qdrive_engagement",
        "vehicle/radar/ping" => "v_invoke_ping",
        "player/flashlight/toggle" => "toggle_flashlight",
        "vehicle/emergency/eject" => {
            return Some(Step {
                action: "v_eject",
                confirm: true,
            });
        }
        "vehicle/emergency/exit" => {
            return Some(Step {
                action: "v_emergency_exit",
                confirm: true,
            });
        }
        _ => return None,
    };
    Some(Step {
        action,
        confirm: false,
    })
}

/// Sends the steps; `confirm` from the request lets dangerous ones through.
pub async fn run(
    hub: &Hub,
    link: &GameLink,
    requested: Value,
    steps: Vec<Step>,
    confirm: bool,
    hold_ms: Option<u32>,
) -> Result<CommandResult, Fail> {
    if !hub.writable() {
        return Err(Fail::unsupported());
    }
    if let Some(s) = steps.iter().find(|s| s.confirm && !confirm) {
        return Err(Fail::new(
            409,
            "confirm_required",
            format!("{} is dangerous: send \"confirm\": true", s.action),
        ));
    }
    let mut sent = Vec::new();
    for s in steps {
        sent.push(game::trigger(hub, link, s.action, hold_ms, true).await?);
    }
    let ok = sent.iter().all(|o| o.status == ActionStatus::Ok);
    Ok(CommandResult {
        requested,
        sent,
        ok,
    })
}

/// PATCH/PUT entry point.
pub async fn patch(
    hub: &Hub,
    link: &GameLink,
    resource: &str,
    mut value: Value,
) -> Result<CommandResult, Fail> {
    let confirm = take_confirm(&mut value);
    let steps = plan(&View::new(hub), resource, &value)?;
    run(hub, link, value, steps, confirm, None).await
}

/// `"confirm": true` may come with any body; it is not part of the resource.
pub fn take_confirm(value: &mut Value) -> bool {
    value
        .as_object_mut()
        .and_then(|o| o.remove("confirm"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pb;
    use serde_json::json;

    fn view_with_lights(on: bool) -> View {
        let hub = Hub::new(Settings::default());
        hub.push_frame(pb::TelemetryStreamResponse {
            vehicle: Some(pb::VehicleFrame {
                state: Some(pb::VehicleState {
                    name: "Test".into(),
                    lights_enabled: on,
                    power: Some(pb::VehiclePowerState {
                        powerplants: true,
                        engines: true,
                        ..Default::default()
                    }),
                    ..Default::default()
                }),
            }),
            ..Default::default()
        });
        View::new(&hub)
    }

    #[test]
    fn matching_state_sends_nothing() {
        let v = view_with_lights(true);
        assert!(
            plan(&v, "vehicle/lights", &json!({"on": true}))
                .unwrap()
                .is_empty()
        );
        let steps = plan(&v, "vehicle/lights", &json!({"on": false})).unwrap();
        assert_eq!(steps[0].action, "v_lights_off");
    }

    #[test]
    fn power_off_needs_confirm() {
        let v = view_with_lights(true);
        let steps = plan(
            &v,
            "vehicle/power",
            &json!({"powerplants": false, "engines": true}),
        )
        .unwrap();
        assert_eq!(steps.len(), 1);
        assert_eq!(steps[0].action, "v_power_set_off");
        assert!(steps[0].confirm);
    }

    #[test]
    fn unknown_state_sends_explicit_action() {
        let hub = Hub::new(Settings::default());
        let v = View::new(&hub);
        let steps = plan(&v, "vehicle/landing-gear", &json!({"gear": true})).unwrap();
        assert_eq!(steps[0].action, "v_deploy_landing_system");
        // Toggle-only switches stay silent while the state is unknown.
        assert!(
            plan(&v, "vehicle/flight/assists", &json!({"esp": true}))
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn read_only_and_unknown_resources() {
        let hub = Hub::new(Settings::default());
        let v = View::new(&hub);
        assert_eq!(plan(&v, "wallet", &json!({})).unwrap_err().status, 405);
        assert_eq!(plan(&v, "nope", &json!({})).unwrap_err().status, 404);
        assert_eq!(
            plan(&v, "vehicle/lights", &json!({"on": "yes"}))
                .unwrap_err()
                .status,
            400
        );
    }
}
