//! The dashboards that show SC Monitor's data (SC Co-Pilot on a phone or tablet, any other
//! program or page), and the layouts sent to them. SC Monitor keeps a layout as it is: only the
//! dashboard's own app knows its form.

use serde::{Deserialize, Serialize};

/// What a dashboard runs on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum DashboardKind {
    Phone,
    Tablet,
    Computer,
    /// A web page, a button box, or whatever else.
    #[default]
    Other,
}

/// What a dashboard says of itself, every few seconds while it is there.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct DashboardHello {
    /// The program, e.g. `sccopilot`: it takes the layouts of this form.
    pub app: String,
    /// What the player knows it by, e.g. `Pixel 8`.
    pub name: String,
    pub kind: DashboardKind,
    /// The room a layout has on it, width and height in its own points.
    pub size: [f32; 2],
    /// SC Co-Pilot's main window is open, which opens and closes screens (`CoPilotStart`,
    /// `CoPilotExit`).
    pub window: bool,
}

/// A dashboard SC Monitor knows.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct Dashboard {
    /// Made once by the dashboard itself, random.
    pub id: String,
    pub app: String,
    pub name: String,
    pub kind: DashboardKind,
    /// The room a layout has on it, width and height in its own points.
    pub size: [f32; 2],
    /// It is there now.
    pub online: bool,
    pub seen_unix: i64,
    /// The name of the layout sent to it; none: it shows its own.
    pub layout: Option<String>,
    /// Which layout that is: another number for each one sent, 0 for none.
    pub revision: u64,
}

/// An event a dashboard chooses its screen by. Dashboards show what SC Monitor lists and compare
/// names; which name shows which screen is in the layout.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct DashboardEvent {
    /// As in an event's `kind` and in the player's `travel`, e.g. `on_foot`.
    pub name: String,
}

impl DashboardEvent {
    /// Those that this version sends.
    pub fn all() -> Vec<Self> {
        let all = crate::Travel::ALL.map(|t| Self {
            name: t.name().into(),
        });
        all.into()
    }
}

/// A layout for one dashboard.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct DashboardLayout {
    /// The program whose form it has, as in the dashboard's `app`; a layout of another one is
    /// refused.
    pub app: String,
    pub name: String,
    /// Given by SC Monitor; what is sent here does not count.
    pub revision: u64,
    /// The layout itself, in the form of that program. SC Monitor only keeps it.
    #[cfg_attr(feature = "openapi", schema(value_type = Object))]
    pub layout: serde_json::Value,
}

#[cfg(test)]
mod tests {
    #[test]
    fn places_are_sent_as_events() {
        for t in crate::Travel::ALL {
            let kind: crate::EventKind = serde_json::from_value(t.name().into()).unwrap();
            assert!(kind.is_place(), "{t:?}");
        }
    }
}
