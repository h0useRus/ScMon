//! The units values are shown in. The API always sends metric ones (`speed_mps`, `altitude_m`);
//! which ones the player wants to read is SC Monitor's setting, told in `/system/status`.

use serde::{Deserialize, Serialize};

const FEET: f32 = 3.280_84;
const MILE_M: f32 = 1_609.344;

/// What the displays show: metric, or feet, miles and Fahrenheit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum Units {
    #[default]
    Metric,
    Imperial,
}

impl Units {
    pub const ALL: [Units; 2] = [Units::Metric, Units::Imperial];

    fn pick<T>(self, metric: T, imperial: T) -> T {
        match self {
            Units::Metric => metric,
            Units::Imperial => imperial,
        }
    }

    /// Metres to metres or feet: factor and unit. Vertical speed too, per second.
    pub fn height(self) -> (f32, &'static str) {
        self.pick((1.0, "m"), (FEET, "ft"))
    }

    /// The speed of a ship in flight, from m/s.
    pub fn flight_speed(self) -> (f32, &'static str) {
        self.pick((1.0, "m/s"), (3600.0 / MILE_M, "mph"))
    }

    /// The speed of a vehicle on the ground, from m/s.
    pub fn drive_speed(self) -> (f32, &'static str) {
        self.pick((3.6, "km/h"), (3600.0 / MILE_M, "mph"))
    }

    /// A temperature from °C.
    pub fn temperature(self, c: f32) -> f32 {
        self.pick(c, c * 1.8 + 32.0)
    }

    pub fn temperature_unit(self) -> &'static str {
        self.pick("°C", "°F")
    }

    /// A pressure from hPa, as text, and its unit.
    pub fn pressure(self, hpa: f32) -> (String, &'static str) {
        match self {
            Units::Metric => (format!("{hpa:.0}"), "hPa"),
            Units::Imperial => (format!("{:.1}", hpa * 0.014_503_8), "psi"),
        }
    }

    /// `850 m`, `12.4 km`, `3.2 Gm`; `850 ft`, `7.7 mi`, `2.0M mi`.
    pub fn distance(self, m: f32) -> String {
        let a = m.abs();
        match self {
            Units::Metric if a >= 1.0e9 => format!("{:.1} Gm", m / 1.0e9),
            Units::Metric if a >= 1.0e6 => format!("{:.1} Mm", m / 1.0e6),
            Units::Metric if a >= 10_000.0 => format!("{:.1} km", m / 1000.0),
            Units::Metric => format!("{m:.0} m"),
            Units::Imperial => {
                let mi = m / MILE_M;
                match a / MILE_M {
                    b if b >= 1.0e6 => format!("{:.1}M mi", mi / 1.0e6),
                    b if b >= 10_000.0 => format!("{:.0}k mi", mi / 1000.0),
                    b if b >= 1000.0 => format!("{mi:.0} mi"),
                    _ if a * FEET >= 10_000.0 => format!("{mi:.1} mi"),
                    _ => format!("{:.0} ft", m * FEET),
                }
            }
        }
    }

    /// A dimension of a ship, without the unit: metres as given, feet whole from 10 up.
    pub fn size(self, m: f32) -> String {
        match self {
            Units::Metric => m.to_string(),
            Units::Imperial if m * FEET >= 10.0 => format!("{:.0}", m * FEET),
            Units::Imperial => format!("{:.1}", m * FEET),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distances() {
        let both = |m| Units::ALL.map(|u| u.distance(m));
        assert_eq!(both(850.0), ["850 m", "2789 ft"]);
        assert_eq!(both(12_400.0), ["12.4 km", "7.7 mi"]);
        assert_eq!(both(5.0e6), ["5.0 Mm", "3107 mi"]);
        assert_eq!(both(2.0e8), ["200.0 Mm", "124k mi"]);
        assert_eq!(both(3.2e9), ["3.2 Gm", "2.0M mi"]);
    }

    #[test]
    fn values() {
        let u = Units::Imperial;
        assert_eq!((u.flight_speed().0 * 100.0).round(), 224.0);
        assert_eq!(u.pressure(1013.25), ("14.7".into(), "psi"));
        assert_eq!(u.temperature(37.0).round(), 99.0);
        assert_eq!(Units::ALL.map(|u| u.size(37.5)), ["37.5", "123"]);
        assert_eq!(u.size(1.32), "4.3");
        assert_eq!(serde_json::to_string(&u).unwrap(), "\"imperial\"");
    }
}
