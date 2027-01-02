//! Names of the readable resources, as used in URLs (`/api/v1/<name>`), SSE subscriptions,
//! WebSocket messages, OSC addresses and forwarding filters.

/// Every resource that answers GET with an [`crate::Envelope`], and so can be streamed.
pub const RESOURCES: &[&str] = &[
    "system/status",
    "system/client",
    "system/forwarding",
    "system/screens",
    "session",
    "session/performance",
    "session/network",
    "player",
    "player/vitals",
    "player/environment",
    "player/location",
    "wallet",
    "contracts/tracked",
    "vehicle",
    "ship",
    "vehicle/flight",
    "vehicle/flight/assists",
    "vehicle/flight/boost",
    "vehicle/fuel",
    "vehicle/landing-gear",
    "vehicle/lights",
    "vehicle/power",
    "vehicle/shields",
    "vehicle/doors",
    "vehicle/master-mode",
    "vehicle/quantum",
    "vehicle/warnings",
    "vehicle/messages",
    "vehicle/hud",
    "vehicle/weapons",
    "vehicle/countermeasures",
    "vehicle/turret",
    "vehicle/haptics",
    "navigation/heading-marker",
];

/// Whether `name` is a resource ([`RESOURCES`]).
pub fn is_resource(name: &str) -> bool {
    RESOURCES.contains(&name.trim_matches('/'))
}

/// Splits `a,b, c` into known resource names; unknown ones are returned in the error.
pub fn parse_resource_list(list: &str) -> Result<Vec<String>, Vec<String>> {
    let mut ok = Vec::new();
    let mut bad = Vec::new();
    for name in list.split(',').map(|s| s.trim().trim_matches('/')) {
        if name.is_empty() {
            continue;
        }
        if is_resource(name) {
            if !ok.iter().any(|n| n == name) {
                ok.push(name.to_string());
            }
        } else {
            bad.push(name.to_string());
        }
    }
    if bad.is_empty() { Ok(ok) } else { Err(bad) }
}

/// One update of a resource in a multiplexed stream (`/stream`, `/ws`).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ResourceUpdate {
    pub resource: String,
    /// The resource's envelope (`{data, meta}`).
    pub value: serde_json::Value,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_lists() {
        assert_eq!(
            parse_resource_list("vehicle/flight, /wallet/,wallet"),
            Ok(vec!["vehicle/flight".to_string(), "wallet".to_string()])
        );
        assert_eq!(
            parse_resource_list("wallet,nope"),
            Err(vec!["nope".to_string()])
        );
    }
}
