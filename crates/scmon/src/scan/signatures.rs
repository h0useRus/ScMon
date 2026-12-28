//! What a scan signature can be: every deposit has a base value, and the number at a scan ping
//! is that times how many there are.
//!
//! The table and the decoding are adapted from Smart Citizen (`src/utils/mining_signatures.py`),
//! Copyright 2026 Osiris DevWorks, LLC, Apache License 2.0 (see NOTICE); changed: in Rust, and
//! the telemetry tells space from a surface.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Deposit {
    /// A rock for a mining ship: the id of its main ore.
    Ore(&'static str),
    /// Gems for a ROC.
    Roc,
    /// Gems for a hand tool.
    Hand,
    Salvage,
}

impl Deposit {
    /// The end of its name's key in the language files (`scan-*`).
    pub fn id(self) -> &'static str {
        match self {
            Deposit::Ore(id) => id,
            Deposit::Roc => "roc",
            Deposit::Hand => "hand",
            Deposit::Salvage => "salvage",
        }
    }
}

/// Deposit, its signature, and the most of them in one ping.
const TABLE: &[(Deposit, u32, u32)] = &[
    (Deposit::Ore("quantainium"), 3170, 2),
    (Deposit::Ore("stileron"), 3185, 2),
    (Deposit::Ore("savrillium"), 3200, 2),
    (Deposit::Ore("ouratite"), 3370, 3),
    (Deposit::Ore("riccite"), 3385, 3),
    (Deposit::Ore("lindinium"), 3400, 3),
    (Deposit::Ore("beryl"), 3540, 4),
    (Deposit::Ore("taranite"), 3555, 4),
    (Deposit::Ore("borase"), 3570, 4),
    (Deposit::Ore("gold"), 3585, 4),
    (Deposit::Ore("bexalite"), 3600, 4),
    (Deposit::Ore("laranite"), 3825, 5),
    (Deposit::Ore("aslarite"), 3840, 5),
    (Deposit::Ore("titanium"), 3855, 5),
    (Deposit::Ore("tungsten"), 3870, 5),
    (Deposit::Ore("agricium"), 3885, 5),
    (Deposit::Ore("torite"), 3900, 5),
    (Deposit::Ore("hephaestanite"), 4180, 6),
    (Deposit::Ore("tin"), 4195, 6),
    (Deposit::Ore("quartz"), 4210, 6),
    (Deposit::Ore("corundum"), 4225, 6),
    (Deposit::Ore("copper"), 4240, 6),
    (Deposit::Ore("silicon"), 4255, 6),
    (Deposit::Ore("iron"), 4270, 6),
    (Deposit::Ore("aluminium"), 4285, 6),
    (Deposit::Ore("ice"), 4300, 6),
    (Deposit::Roc, 4000, 20),
    (Deposit::Hand, 3000, 20),
    (Deposit::Salvage, 2000, 30),
];

/// Every way to read `value`, salvage first, then the fewest pieces; none for a misread or a deposit that is
/// not in the table.
pub fn decode(value: u32) -> Vec<(u32, Deposit)> {
    let mut found: Vec<_> = TABLE
        .iter()
        .filter(|(_, base, most)| value > 0 && value.is_multiple_of(*base) && value / base <= *most)
        .map(|(d, base, _)| (value / base, *d))
        .collect();
    found.sort_by_key(|(count, d)| (*d != Deposit::Salvage, *count));
    found
}

/// Only what can be there: gems lie on the ground, so in space a round number is salvage.
pub fn plausible(mut found: Vec<(u32, Deposit)>, in_space: bool) -> Vec<(u32, Deposit)> {
    if in_space && found.iter().any(|(_, d)| *d == Deposit::Salvage) {
        found.retain(|(_, d)| !matches!(d, Deposit::Roc | Deposit::Hand));
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_deposit_has_a_name() {
        for (code, text) in crate::LANGUAGES {
            for (d, ..) in TABLE {
                let key = format!("scan-{} = ", d.id());
                assert!(text.lines().any(|l| l.starts_with(&key)), "{code}: {key}");
            }
        }
    }

    #[test]
    fn exact_minerals() {
        assert_eq!(decode(10_200), [(3, Deposit::Ore("lindinium"))]);
        assert_eq!(decode(3_170), [(1, Deposit::Ore("quantainium"))]);
        assert_eq!(decode(17_080), [(4, Deposit::Ore("iron"))]);
        assert_eq!(decode(0), []);
        assert_eq!(decode(15_697), []);
        // Quantainium comes in twos at most.
        assert_eq!(decode(3 * 3_170), []);
    }

    /// Two ship ores never share a number: a reading names the mineral.
    #[test]
    fn ores_are_never_ambiguous() {
        for (_, base, most) in TABLE {
            for n in 1..=*most {
                let ores = decode(base * n);
                let ores = ores.iter().filter(|(_, d)| matches!(d, Deposit::Ore(_)));
                assert!(ores.count() <= 1, "{}", base * n);
            }
        }
    }

    #[test]
    fn space_tells_salvage_from_gems() {
        use Deposit::{Hand, Roc, Salvage};
        let all = decode(12_000);
        assert_eq!(all, [(6, Salvage), (3, Roc), (4, Hand)]);
        assert_eq!(plausible(all.clone(), false), all);
        assert_eq!(plausible(all, true), [(6, Salvage)]);
        // A number that is no salvage stays: the altitude may be missing for a moment.
        assert_eq!(plausible(decode(3_000), true), [(1, Hand)]);
    }
}
