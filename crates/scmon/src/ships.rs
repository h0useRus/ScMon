//! What is known of each vehicle's model, and its views (holograms, assets/ships): for every
//! display, which only shows what it gets from here (`/vehicle/model`).

use scmon_model::{ModelImages, VehicleKind, VehicleModel};
use sha2::{Digest as _, Sha256};

include!(concat!(env!("OUT_DIR"), "/ships.rs"));

/// Display name (as the image source lists it) -> model, for the ships whose class name does
/// not lead to one.
const NAMES: &str = include_str!("../assets/ships/names.tsv");

/// Role, career, size, crew, length, width and height of each model (assets/vehicles/prep.py).
const INFO: &str = include_str!("../assets/ships/info.tsv");

/// The model of a vehicle by its class or display name; `None` for one we do not know.
pub fn model(class: &str, name: &str) -> Option<VehicleModel> {
    let (id, sure) = find(class, name)?;
    let tag = |view| Some(self::tag(picture(id, view)?));
    let mut m = VehicleModel {
        id: id.into(),
        images: ModelImages {
            top: tag("top"),
            side: tag("side"),
            front: tag("front"),
        },
        ..Default::default()
    };
    if !sure {
        // Only looks like it: its images, not its facts.
        return Some(m);
    }
    let line = INFO.lines().find_map(|l| {
        let (stem, facts) = l.split_once('\t')?;
        (stem == id).then_some(facts)
    });
    if let Some(line) = line {
        let mut f = line.split('\t').map(|s| (!s.is_empty()).then_some(s));
        let mut next = || f.next().flatten();
        m.role = next().map(Into::into);
        m.career = next().map(Into::into);
        m.size = next().and_then(|s| s.parse().ok());
        m.crew = next().and_then(|s| s.parse().ok());
        m.length_m = next().and_then(|s| s.parse().ok());
        m.width_m = next().and_then(|s| s.parse().ok());
        m.height_m = next().and_then(|s| s.parse().ok());
    }
    Some(m)
}

/// A view (`top`, `side`, `front`) of a model: a WebP file.
pub fn picture(id: &str, view: &str) -> Option<&'static [u8]> {
    let all = match view {
        "top" => SHIPS,
        "side" => SIDES,
        "front" => FRONTS,
        _ => return None,
    };
    let i = all.binary_search_by(|(s, _)| (*s).cmp(id)).ok()?;
    Some(all[i].1)
}

/// Tells two pictures apart.
pub fn tag(file: &[u8]) -> String {
    let hash = Sha256::digest(file);
    hash.iter().take(16).map(|b| format!("{b:02x}")).collect()
}

/// The model of a vehicle, and whether it is that one: its class name lowercased
/// (`DRAK_Cutlass_Black` -> `drak_cutlass_black`), else the class name with its last words
/// dropped one by one (a variant of a base model), else its display name in the image list,
/// else, not sure, another variant of the same model (`MISC_Hull_D` -> `misc_hull_a`).
fn find(class: &str, name: &str) -> Option<(&'static str, bool)> {
    let mut key = class.trim().to_ascii_lowercase();
    // AI and mission variants (`misc_freelancer_pu_ai_crim`), entity ids at the end.
    if let Some(i) = key.find("_pu_") {
        key.truncate(i);
    }
    while key
        .rsplit_once('_')
        .is_some_and(|(_, last)| last.chars().all(|c| c.is_ascii_digit()))
    {
        key.truncate(key.rfind('_').unwrap_or(0));
    }
    let mut sibling = None;
    while sibling.is_none() && key.contains('_') {
        if let Some(s) = known(&key) {
            return Some((s, true));
        }
        let prefix = format!("{key}_");
        sibling = SHIPS
            .iter()
            .map(|(s, _)| *s)
            .filter(|s| s.starts_with(&prefix))
            .min_by_key(|s| s.len());
        key.truncate(key.rfind('_').unwrap_or(0));
    }
    by_name(name)
        .map(|s| (s, true))
        .or(sibling.map(|s| (s, false)))
}

/// The models that do not fly, by how their ids begin, and those that hover. All others are ships.
const GROUND: &[&str] = &[
    "anvl_ballista",
    "anvl_centurion",
    "anvl_spartan",
    "argo_atls",
    "argo_csv",
    "drak_mule",
    "grin_",
    "rsi_lynx",
    "rsi_ursa",
    "tmbl_",
];
const GRAVLEV: &[&str] = &[
    "cnou_hoverquad",
    "drak_dragonfly",
    "mrai_pulse",
    "orig_x1",
    "xian_nox",
];

/// What the player sits in, by the entity name of the seat (`RSI_Ursa_Rover_SCItem_Seat_Pilot_1072280396234`).
/// `None` for a seat of no vehicle that we know.
pub fn kind_by_seat(seat: &str) -> Option<VehicleKind> {
    let (id, _) = find(seat, "")?;
    let one_of = |all: &[&str]| all.iter().any(|s| id.starts_with(s));
    Some(if one_of(GROUND) {
        VehicleKind::Ground
    } else if one_of(GRAVLEV) {
        VehicleKind::Gravlev
    } else {
        VehicleKind::Spaceship
    })
}

fn by_name(name: &str) -> Option<&'static str> {
    let name = name.trim();
    if name.is_empty() {
        return None;
    }
    // "Cutlass Black" is "Drake Cutlass Black" in the list: the name, or a maker before it.
    NAMES
        .lines()
        .filter(|l| !l.starts_with('#'))
        .filter_map(|l| l.split_once('\t'))
        .filter(|(full, _)| {
            // In bytes: a name may have letters longer than one ("San'tok.yāi").
            let (full, name) = (full.as_bytes(), name.as_bytes());
            full.len().checked_sub(name.len()).is_some_and(|at| {
                full[at..].eq_ignore_ascii_case(name) && (at == 0 || full[at - 1] == b' ')
            })
        })
        .min_by_key(|(full, _)| full.len())
        .and_then(|(_, stem)| known(stem))
}

fn image(stem: &str) -> Option<&'static str> {
    SHIPS
        .binary_search_by(|(s, _)| (*s).cmp(stem))
        .ok()
        .map(|i| SHIPS[i].0)
}

/// A model we have the images or, for a vehicle the image source lacks, only the facts of.
fn known(stem: &str) -> Option<&'static str> {
    image(stem).or_else(|| {
        INFO.lines()
            .filter(|l| !l.starts_with('#'))
            .filter_map(|l| Some(l.split_once('\t')?.0))
            .find(|s| *s == stem)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_seat_tells_what_it_is_in() {
        use VehicleKind as K;
        // As the game sent it (5.0), without any vehicle section.
        let ursa = "RSI_Ursa_Rover_SCItem_Seat_Pilot_1072280396234";
        assert_eq!(kind_by_seat(ursa), Some(K::Ground));
        let corsair = "DRAK_Corsair_Seat_Pilot_932094968980";
        assert_eq!(kind_by_seat(corsair), Some(K::Spaceship));
        for (seat, kind) in [
            ("TMBL_Cyclone_RN_Seat_Driver_1072280396234", K::Ground),
            ("GRIN_ROC_SCItem_Seat_Driver_1072280396234", K::Ground),
            ("DRAK_Dragonfly_Seat_Pilot_1072280396234", K::Gravlev),
            ("XIAN_Nox_SCItem_Seat_Pilot_1072280396234", K::Gravlev),
            ("ORIG_100i_Seat_Pilot_1072280396234", K::Spaceship),
        ] {
            assert_eq!(kind_by_seat(seat), Some(kind), "{seat}");
        }
        // A chair somewhere.
        for seat in [
            "",
            "Driver",
            "Seat_Bar_Stool_1072280396234",
            "RSI_Chair_Seat_1",
        ] {
            assert_eq!(kind_by_seat(seat), None, "{seat}");
        }
        // Each name of the lists is one of a model.
        for start in GROUND.iter().chain(GRAVLEV) {
            assert!(INFO.lines().any(|l| l.starts_with(start)), "{start}");
        }
    }

    #[test]
    fn images_found_by_class_and_name() {
        let find = |class: &str, name: &str| super::find(class, name).map(|(s, _)| s);
        assert!(!SHIPS.is_empty());
        assert!(
            SHIPS.windows(2).all(|w| w[0].0 < w[1].0),
            "sorted for the search"
        );
        assert_eq!(find("DRAK_Cutlass_Black", ""), Some("drak_cutlass_black"));
        // A variant with an image of its own, one without, and a base model without.
        assert_eq!(
            find("AEGS_Gladius_Valiant", ""),
            Some("aegs_gladius_valiant")
        );
        assert_eq!(find("DRAK_Corsair_Special", ""), Some("drak_corsair"));
        assert_eq!(find("AEGS_Idris", ""), Some("aegs_idris_m"));
        // AI and entity ids.
        assert_eq!(
            find("MISC_Freelancer_PU_AI_CRIM", ""),
            Some("misc_freelancer")
        );
        assert_eq!(find("DRAK_Corsair_932094968980", ""), Some("drak_corsair"));
        // By display name.
        assert_eq!(find("", "Gladius Valiant"), Some("aegs_gladius_valiant"));
        assert_eq!(find("", "Nothing Like It"), None);
        // Any length of a name against one with letters longer than a byte.
        for n in 1..40 {
            assert_eq!(find("", &"~".repeat(n)), None);
        }
        assert!(find("", "San'tok.yāi").is_some());
        // An edition is its own variant's, not the group's first.
        for (edition, stem) in [
            ("Crusader C1 Spirit Wikelo Special", "crus_spirit_c1"),
            ("Aegis Idris-P Wikelo War Special", "aegs_idris_p"),
            ("RSI Zeus Mk II ES Wikelo Work Special", "rsi_zeus_es"),
        ] {
            assert_eq!(find("", edition), Some(stem));
        }
        // Every name of the list leads to a model.
        for l in NAMES.lines().filter(|l| !l.starts_with('#')) {
            let (name, stem) = l.split_once('\t').expect(l);
            assert!(known(stem).is_some() && find("", name).is_some(), "{l}");
        }
        assert_eq!(find("MOCK_Rover", "Mock Rover"), None);
    }

    #[test]
    fn facts_of_the_models() {
        let size = |m: &VehicleModel| [m.length_m, m.width_m, m.height_m];
        let c = model("DRAK_Cutlass_Black", "").unwrap();
        assert_eq!(c.role.as_deref(), Some("Light Freight / Medium Fighter"));
        assert_eq!((c.size, c.crew), (Some(3), Some(3)));
        assert_eq!(size(&c), [Some(37.5), Some(26.5), Some(11.5)]);
        let top = picture(&c.id, "top").unwrap();
        assert_eq!(c.images.top, Some(tag(top)));
        // A wrong height in the source, and a ground vehicle in a box of its whole class.
        let c = model("DRAK_Caterpillar", "").unwrap();
        assert_eq!(size(&c), [Some(111.5), Some(39.5), None]);
        assert_eq!(model("TMBL_Cyclone", "").unwrap().length_m, None);
        assert_eq!(model("MOCK_Rover", "Mock Rover"), None);
        // A variant we do not have: the images of another, not its facts, unless the name says.
        let d = model("MISC_Hull_D", "Hull D").unwrap();
        assert!(d.images.top.is_some() && d.role.is_none() && d.crew.is_none());
        assert!(d.length_m.is_none());
        let p = model("AEGS_Idris", "Aegis Idris-P").unwrap();
        assert!(p.id == "aegs_idris_p" && p.role.is_some());
        assert_eq!(picture("drak_cutlass_black", "back"), None);
        // Facts without images; a ground vehicle's box of its class left out.
        let a = model("ANVL_Auxilia", "").unwrap();
        assert_eq!(a.role.as_deref(), Some("Generalist"));
        assert_eq!((a.size, a.crew, a.length_m), (Some(4), Some(1), None));
        assert_eq!(a.images, ModelImages::default());
        assert_eq!(model("", "HM6 Auxilia"), Some(a));
        let l = model("ANVL_Liberator_123456789012", "").unwrap();
        assert_eq!(size(&l), [Some(119.0), Some(67.0), Some(25.0)]);
        assert_eq!(model("RSI_Galaxy_TEMP_Cargo", "").unwrap().crew, Some(6));
        let geo = model("ARGO_ATLS_GEO_Collector_Grad01", "").unwrap();
        assert_eq!(geo.id, "argo_atls_geo");
        for l in INFO.lines().filter(|l| !l.starts_with('#')) {
            let (stem, _) = l.split_once('\t').expect(l);
            let m = model(stem, "").expect(l);
            assert!(
                m.id == stem && m.role.is_some() && m.career.is_some(),
                "{l}"
            );
            assert!(m.size.is_some() && m.crew.is_some(), "{l}");
            // All its images, or none where the source lacks the vehicle.
            let i = [m.images.top, m.images.side, m.images.front];
            let n = i.iter().flatten().count();
            assert_eq!(n, if image(stem).is_some() { 3 } else { 0 }, "{l}");
        }
    }

    #[test]
    fn every_image_decodes() {
        for (s, png) in [SHIPS, SIDES, FRONTS].concat() {
            let img = image::load_from_memory(png).unwrap_or_else(|e| panic!("{s}: {e}"));
            assert!(img.width() <= 512 && img.height() <= 512, "{s}");
        }
    }
}
