//! The manufacturer of a vehicle: whose skin it wears, and whether its ships are alien.

use crate::skin::{self, DEFAULT, Skin};

/// Skin id, the code that starts the game's class names, and words that name the manufacturer.
const MAKERS: &[(&str, &[&str], &[&str])] = &[
    ("aegis", &["AEGS"], &["aegis"]),
    ("anvil", &["ANVL"], &["anvil"]),
    ("aopoa", &["AOPOA", "XIAN", "XNAA"], &["aopoa"]),
    ("argo", &["ARGO"], &["argo"]),
    ("banu", &["BANU"], &["banu"]),
    ("outland", &["CNOU"], &["consolidated", "outland"]),
    ("crusader", &["CRUS"], &["crusader"]),
    ("drake", &["DRAK"], &["drake"]),
    ("esperia", &["ESPR"], &["esperia"]),
    ("gatac", &["GAMA"], &["gatac"]),
    ("greycat", &["GRIN"], &["greycat"]),
    ("greys", &["GLSN"], &["grey"]),
    ("kruger", &["KRIG"], &["kruger"]),
    ("mirai", &["MRAI"], &["mirai"]),
    ("misc", &["MISC"], &["musashi"]),
    ("origin", &["ORIG"], &["origin"]),
    ("rsi", &["RSI"], &["roberts"]),
    ("tumbril", &["TMBL"], &["tumbril"]),
    ("vanduul", &["VNCL"], &["vanduul"]),
];

/// The skin of a vehicle: by its manufacturer's name or code, else by its class name; the
/// default when neither is known.
pub fn of_vehicle(maker: &str, class: &str) -> &'static Skin {
    let by_code = |word: &str| {
        MAKERS
            .iter()
            .find(|(_, codes, _)| codes.iter().any(|c| c.eq_ignore_ascii_case(word)))
    };
    let words = || {
        maker
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
    };
    words()
        .find_map(|w| {
            by_code(w).or_else(|| {
                MAKERS
                    .iter()
                    .find(|(_, _, names)| names.iter().any(|n| n.eq_ignore_ascii_case(w)))
            })
        })
        .or_else(|| by_code(class.split('_').next().unwrap_or_default()))
        .and_then(|(id, ..)| skin::by_id(id))
        .unwrap_or(&DEFAULT)
}

/// Whether the ship is not human-made, or a replica of such a one (Esperia builds nothing else).
pub fn alien(maker: &str, class: &str) -> bool {
    matches!(
        of_vehicle(maker, class).id,
        "aopoa" | "banu" | "esperia" | "gatac" | "vanduul"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_maker_has_its_own_skin() {
        for (id, codes, names) in MAKERS {
            assert!(skin::by_id(id).is_some(), "{id}");
            for code in *codes {
                assert_eq!(of_vehicle("", &format!("{code}_Ship")).id, *id);
                assert_eq!(of_vehicle(code, "").id, *id);
            }
            for name in *names {
                assert_eq!(of_vehicle(name, "").id, *id);
            }
        }
        // And every skin but the default is some maker's, found by its full name.
        for s in &skin::SKINS[1..] {
            assert_eq!(of_vehicle(s.name, "").id, s.id);
        }
    }

    #[test]
    fn alien_ships() {
        assert!(alien("Gatac Manufacture", "GAMA_Syulen"));
        assert!(alien("", "XIAN_Nox"));
        assert!(alien("Esperia", "ESPR_Prowler"));
        assert!(alien("", "VNCL_Scythe"));
        assert!(alien("Banu", "BANU_Defender"));
        assert!(!alien("Drake Interplanetary", "DRAK_Corsair"));
        assert!(!alien("", ""));
    }
}
