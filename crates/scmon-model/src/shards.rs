//! `/session/shards`: the shards (servers) the player was on, with the statistics of each visit,
//! and what a shard's id says.

use serde::{Deserialize, Serialize};

/// The lowest, average and highest of a value over a visit.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Stat {
    pub min: f64,
    pub avg: f64,
    pub max: f64,
    /// How many measurements it is made of.
    pub samples: u64,
}

impl Stat {
    pub fn add(stat: &mut Option<Stat>, value: f64) {
        Self::add_range(stat, value, value, value);
    }

    /// A measurement that is itself a range.
    pub fn add_range(stat: &mut Option<Stat>, min: f64, value: f64, max: f64) {
        if ![min, value, max].iter().all(|v| v.is_finite()) {
            return;
        }
        let (min, max) = (min.min(value), max.max(value));
        match stat {
            Some(s) => {
                s.samples += 1;
                s.avg += (value - s.avg) / s.samples as f64;
                s.min = s.min.min(min);
                s.max = s.max.max(max);
            }
            None => {
                *stat = Some(Stat {
                    min,
                    avg: value,
                    max,
                    samples: 1,
                })
            }
        }
    }
}

/// One stay on a shard.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct ShardVisit {
    /// As the game names it, e.g. `pub_apse2a_13459838_020`.
    pub shard_id: String,
    /// The game's friendly name (`organized_geocentric`), when known.
    pub name: Option<String>,
    pub joined_unix_ms: i64,
    /// None: the player is on it now.
    pub left_unix_ms: Option<i64>,
    pub server_fps: Option<Stat>,
    pub server_frame_ms: Option<Stat>,
    pub ping_ms: Option<Stat>,
    pub packet_loss_ratio: Option<Stat>,
    pub bits_per_second_in: Option<Stat>,
    pub bits_per_second_out: Option<Stat>,
    /// Hitches of the server seen during the visit; none: not measured.
    pub server_hitches: Option<u32>,
}

/// What a shard's id says: `pub_apse2a_13459838_020` is region APSE2, zone a, the server build
/// and the shard's number.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShardId<'a> {
    /// Region and zone, `apse2a`.
    pub zone: &'a str,
    pub number: &'a str,
}

/// Region codes seen in the game, with the continent and the place. CIG documents none of them: the
/// places are those of the servers' addresses.
const REGIONS: [(&str, &str, &str); 4] = [
    ("apse2", "Australia", "Sydney"),
    ("ape1", "Asia", "Taiwan"),
    ("euw1", "Europe", "Belgium"),
    ("use1", "US East", "Virginia"),
];

impl<'a> ShardId<'a> {
    pub fn parse(id: &'a str) -> Option<Self> {
        let mut parts = id.split('_');
        let (_, zone, build, number) = (parts.next()?, parts.next()?, parts.next()?, parts.next()?);
        let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
        let good = parts.next().is_none() && !zone.is_empty() && digits(build) && digits(number);
        good.then_some(Self { zone, number })
    }

    /// The region alone: `apse2` of `apse2a`.
    pub fn region(&self) -> &'a str {
        self.zone
            .trim_end_matches(|c: char| c.is_ascii_alphabetic())
    }

    /// The continent and the place, when the region is a known one.
    pub fn place(&self) -> Option<(&'static str, &'static str)> {
        let r = self.region();
        REGIONS
            .iter()
            .find(|(code, ..)| code.eq_ignore_ascii_case(r))
            .map(|(_, area, place)| (*area, *place))
    }

    /// `APSE2A / 020`.
    pub fn short(&self) -> String {
        format!("{} / {}", self.zone.to_uppercase(), self.number)
    }
}

/// How a shard is called on screen: its name in words, else its number, else its id.
pub fn shard_title(id: &str, name: Option<&str>) -> String {
    match (name.filter(|n| !n.trim().is_empty()), ShardId::parse(id)) {
        (Some(n), _) => n
            .split(['_', ' '])
            .filter(|w| !w.is_empty())
            .map(|w| {
                let mut c = w.chars();
                c.next().map_or(String::new(), |f| {
                    f.to_uppercase().collect::<String>() + c.as_str()
                })
            })
            .collect::<Vec<_>>()
            .join(" "),
        (None, Some(s)) => format!("Shard {}", s.number),
        (None, None) => id.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_id_says_where_the_shard_is() {
        let s = ShardId::parse("pub_apse2a_13459838_020").unwrap();
        assert_eq!((s.region(), s.short().as_str()), ("apse2", "APSE2A / 020"));
        assert_eq!(s.place(), Some(("Australia", "Sydney")));
        assert_eq!(ShardId::parse("pub_usw2b_1_010").unwrap().place(), None);
        for odd in ["", "eu-1", "pub_euw1b_x_010", "pub_euw1b_1_010_2"] {
            assert_eq!(ShardId::parse(odd), None, "{odd}");
        }
    }

    #[test]
    fn titles() {
        let id = "pub_apse2a_13459838_020";
        let title = |id, name| shard_title(id, name);
        assert_eq!(
            title(id, Some("organized_geocentric")),
            "Organized Geocentric"
        );
        assert_eq!(title(id, Some("EUW 042")), "EUW 042");
        assert_eq!(title(id, None), "Shard 020");
        assert_eq!(title("eu-1", Some(" ")), "eu-1");
    }

    #[test]
    fn stats_add_up() {
        let mut s = None;
        for v in [10.0, 20.0, 30.0, f64::NAN] {
            Stat::add(&mut s, v);
        }
        Stat::add_range(&mut s, 5.0, 20.0, 60.0);
        let s = s.unwrap();
        assert_eq!((s.min, s.avg, s.max, s.samples), (5.0, 20.0, 60.0, 4));
    }
}
