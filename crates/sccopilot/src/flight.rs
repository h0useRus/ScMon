//! Flight numbers as text.

/// `850 m`, `12.4 km`, `3.2 Gm`.
pub fn fmt_dist(m: f32) -> String {
    let a = m.abs();
    if a >= 1.0e9 {
        format!("{:.1} Gm", m / 1.0e9)
    } else if a >= 1.0e6 {
        format!("{:.1} Mm", m / 1.0e6)
    } else if a >= 10_000.0 {
        format!("{:.1} km", m / 1000.0)
    } else {
        format!("{m:.0} m")
    }
}
