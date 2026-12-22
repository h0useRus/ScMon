//! Events ScMon derives by comparing snapshots: the game sends few events of its own (no
//! death, no quantum arrival), so changes in the telemetry fill the journal.

use scmon_model::{EventKind, Locomotion, MasterModeKind, QuantumState};

use crate::hub::Snapshot;
use crate::map;

/// A jump that stops with more than this ETA left was interrupted, not finished.
const INTERRUPTED_ETA_S: f32 = 3.0;

pub fn changes(before: &Snapshot, after: &Snapshot) -> Vec<(EventKind, Option<String>)> {
    let mut out = Vec::new();
    actor(before, after, &mut out);
    vehicle(before, after, &mut out);
    out
}

fn actor(before: &Snapshot, after: &Snapshot, out: &mut Vec<(EventKind, Option<String>)>) {
    let (Some(b), Some(a)) = (&before.actor, &after.actor) else {
        return;
    };
    if b.at == a.at {
        return;
    }
    let health = |s: &crate::pb::ActorFrame| {
        s.vitals
            .as_ref()
            .and_then(|v| v.health.as_ref())
            .map(|h| h.current)
    };
    if let (Some(hb), Some(ha)) = (health(&b.value), health(&a.value))
        && hb > 0.0
        && ha <= 0.0
    {
        out.push((EventKind::Death, None));
    }
    let loco = |s: &crate::pb::ActorFrame| {
        s.state
            .as_ref()
            .map(|st| map::locomotion(st.locomotion))
            .unwrap_or_default()
    };
    if loco(&b.value) == Locomotion::Seated && loco(&a.value) != Locomotion::Seated {
        out.push((EventKind::VehicleLeft, None));
    }
    let (cb, ca) = (map::contract(&b.value), map::contract(&a.value));
    match (&cb, &ca) {
        (_, Some(c)) if cb.as_ref().map(|x| &x.id) != Some(&c.id) => {
            out.push((EventKind::ContractChanged, Some(c.title.clone())));
        }
        (Some(x), Some(c)) if x.objective != c.objective && c.objective.is_some() => {
            out.push((EventKind::ObjectiveChanged, c.objective.clone()));
        }
        _ => {}
    }
}

fn vehicle(before: &Snapshot, after: &Snapshot, out: &mut Vec<(EventKind, Option<String>)>) {
    let Some(a) = &after.vehicle else { return };
    // Only when this frame brought the vehicle section (a stale one stays in the snapshot
    // after leaving the seat; frames without it change nothing here).
    if before.vehicle.as_ref().is_some_and(|b| b.at == a.at) {
        return;
    }
    let b = before.vehicle.as_ref().filter(|b| b.fresh());
    let name_a = map::vehicle(&a.value).map(|v| v.name).unwrap_or_default();
    let name_b = b
        .and_then(|b| map::vehicle(&b.value))
        .map(|v| v.name)
        .unwrap_or_default();
    if !name_a.is_empty() && name_a != name_b {
        out.push((EventKind::VehicleChanged, Some(name_a)));
    }
    let Some(b) = b else { return };
    let (qb, qa) = (map::quantum(&b.value), map::quantum(&a.value));
    if let (Some(qb), Some(qa)) = (qb, qa) {
        if qb.state != QuantumState::Traveling && qa.state == QuantumState::Traveling {
            out.push((EventKind::QuantumStarted, qa.destination.map(|d| d.name)));
        } else if qb.state == QuantumState::Traveling && qa.state != QuantumState::Traveling {
            // Still seconds away when the travel stopped: the jump was cut short.
            let kind = if qb.eta_s.is_some_and(|e| e > INTERRUPTED_ETA_S) {
                EventKind::QuantumInterrupted
            } else {
                EventKind::QuantumArrived
            };
            out.push((kind, qb.destination.map(|d| d.name)));
        }
    }
    let (mb, ma) = (map::master_mode(&b.value), map::master_mode(&a.value));
    if let (Some(mb), Some(ma)) = (mb, ma)
        && mb.mode != ma.mode
        && ma.mode != MasterModeKind::Unknown
    {
        let name = serde_json::to_value(ma.mode)
            .ok()
            .and_then(|v| v.as_str().map(str::to_string));
        out.push((EventKind::MasterModeChanged, name));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pb;

    fn actor_frame(health: f32) -> pb::TelemetryStreamResponse {
        pb::TelemetryStreamResponse {
            actor: Some(pb::ActorFrame {
                vitals: Some(pb::ActorVitals {
                    health: Some(pb::Gauge {
                        current: health,
                        max: 100.0,
                    }),
                    ..Default::default()
                }),
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    #[test]
    fn death_from_health() {
        let mut s = Snapshot::default();
        s.merge(actor_frame(40.0));
        let before = s.clone();
        std::thread::sleep(std::time::Duration::from_millis(2));
        s.merge(actor_frame(0.0));
        let ev = changes(&before, &s);
        assert_eq!(ev, vec![(EventKind::Death, None)]);
    }

    fn contract_frame(revision: u32, details: bool) -> pb::TelemetryStreamResponse {
        pb::TelemetryStreamResponse {
            actor: Some(pb::ActorFrame {
                state: Some(pb::ActorState {
                    tracked_contract: Some(pb::ActorContract {
                        revision,
                        details: details.then(|| pb::ContractDetails {
                            contract_id: "c-1".into(),
                            title: "Neutralize the scouts".into(),
                            ..Default::default()
                        }),
                    }),
                    ..Default::default()
                }),
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    #[test]
    fn contract_changed_once() {
        let mut s = Snapshot::default();
        s.merge(actor_frame(100.0));
        let mut count = 0;
        for (revision, details) in [(1, true), (1, false), (1, false), (1, true), (1, false)] {
            let before = s.clone();
            std::thread::sleep(std::time::Duration::from_millis(2));
            s.merge(contract_frame(revision, details));
            let ev = changes(&before, &s);
            count += ev
                .iter()
                .filter(|(k, _)| *k == EventKind::ContractChanged)
                .count();
            assert!(map::contract(&s.actor.as_ref().unwrap().value).is_some());
        }
        assert_eq!(count, 1);
    }

    fn quantum_frame(
        state: pb::QuantumTravelState,
        eta: Option<f32>,
    ) -> pb::TelemetryStreamResponse {
        pb::TelemetryStreamResponse {
            vehicle: Some(pb::VehicleFrame {
                state: Some(pb::VehicleState {
                    name: "DRAK_Cutlass_Black_1".into(),
                    quantum_travel: Some(pb::VehicleQuantumTravel {
                        state: state as i32,
                        eta_seconds: eta,
                        ..Default::default()
                    }),
                    ..Default::default()
                }),
            }),
            ..Default::default()
        }
    }

    fn quantum_end(eta_before: f32) -> Vec<EventKind> {
        use pb::QuantumTravelState as Q;
        let mut s = Snapshot::default();
        s.merge(quantum_frame(Q::Traveling, Some(eta_before)));
        let before = s.clone();
        std::thread::sleep(std::time::Duration::from_millis(2));
        s.merge(quantum_frame(Q::Cooldown, None));
        changes(&before, &s).into_iter().map(|(k, _)| k).collect()
    }

    #[test]
    fn quantum_arrived_or_interrupted() {
        assert_eq!(quantum_end(0.5), vec![EventKind::QuantumArrived]);
        assert_eq!(quantum_end(14.0), vec![EventKind::QuantumInterrupted]);
    }

    fn vehicle_frame(name: &str) -> pb::TelemetryStreamResponse {
        pb::TelemetryStreamResponse {
            vehicle: Some(pb::VehicleFrame {
                state: Some(pb::VehicleState {
                    name: name.into(),
                    class_name: "DRAK_Corsair".into(),
                    ..Default::default()
                }),
            }),
            ..Default::default()
        }
    }

    #[test]
    fn vehicle_changed_once() {
        let mut s = Snapshot::default();
        let before = s.clone();
        s.merge(vehicle_frame("DRAK_Corsair_932094968882"));
        assert_eq!(
            changes(&before, &s),
            vec![(EventKind::VehicleChanged, Some("Corsair".into()))]
        );
        // Out of the seat: the vehicle section stops and goes stale, the actor frames go on.
        let old = std::time::Instant::now() - std::time::Duration::from_secs(10);
        s.vehicle.as_mut().unwrap().at = old;
        for _ in 0..3 {
            let before = s.clone();
            s.merge(actor_frame(100.0));
            assert_eq!(changes(&before, &s), vec![]);
        }
        // Back in the seat after a while: the ship counts as new again.
        let before = s.clone();
        s.merge(vehicle_frame("DRAK_Corsair_932094968882"));
        assert_eq!(changes(&before, &s).len(), 1);
    }
}
