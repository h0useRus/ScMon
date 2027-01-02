//! The messages ScMon finds in the telemetry: what each is called, where it begins, the player's
//! choice (the settings' `messages`), and how one is sent (`/vehicle/messages`): complete, with its
//! text, style and what to say, so a display shows it without knowing it.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// How a message looks and sounds; each display has its own color for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum MessageStyle {
    /// Red.
    Warning,
    /// News, in the display's own bright color.
    Notice,
    /// Amber; also what an older display makes of a style it does not know.
    #[serde(other)]
    Caution,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum Message {
    PullUp,
    Missile,
    Terrain,
    TooLowTerrain,
    HullCritical,
    ShieldsCritical,
    Hit,
    FuelCritical,
    QuantumInterrupted,
    HullLow,
    ShieldsLow,
    Proximity,
    Power,
    Thrusters,
    ShieldGenerator,
    Weapons,
    Cooling,
    /// Somebody's radar has locked on to the ship: that is what the game's RADR lamp says.
    Radar,
    QuantumDrive,
    FuelLow,
    BoostLow,
    QuantumArrived,
    Contract,
    Objective,
    HealthLow,
    HealthCritical,
    /// The game said so; over once the health no longer falls.
    Bleeding,
    HydrationLow,
    HydrationCritical,
    NutritionLow,
    NutritionCritical,
    Radiation,
    AirBad,
    AirOk,
}

/// TERRAIN is never said higher than this radar altitude.
pub const TERRAIN_M: f32 = 3000.0;
/// TOO LOW TERRAIN begins under this one.
pub const TOO_LOW_M: f32 = 25.0;

impl Message {
    /// The most urgent first: said in this order.
    pub const ALL: [Message; 34] = [
        Message::PullUp,
        Message::Missile,
        Message::Terrain,
        Message::TooLowTerrain,
        Message::HullCritical,
        Message::ShieldsCritical,
        Message::HealthCritical,
        Message::Bleeding,
        Message::Radar,
        Message::Hit,
        Message::FuelCritical,
        Message::QuantumInterrupted,
        Message::HydrationCritical,
        Message::NutritionCritical,
        Message::HullLow,
        Message::ShieldsLow,
        Message::Proximity,
        Message::Radiation,
        // Over in seconds: before what stays until the player eats or heals.
        Message::AirBad,
        Message::HealthLow,
        Message::Power,
        Message::Thrusters,
        Message::ShieldGenerator,
        Message::Weapons,
        Message::Cooling,
        Message::QuantumDrive,
        Message::FuelLow,
        Message::BoostLow,
        Message::HydrationLow,
        Message::NutritionLow,
        Message::AirOk,
        Message::QuantumArrived,
        Message::Contract,
        Message::Objective,
    ];

    /// The same, as the settings list them: by group (its name there), what belongs together one
    /// under another.
    pub const GROUPS: [(&'static str, &'static [Message]); 5] = [
        (
            "danger",
            &[
                Message::PullUp,
                Message::Missile,
                Message::Radar,
                Message::Hit,
                Message::Proximity,
                Message::Terrain,
                Message::TooLowTerrain,
            ],
        ),
        (
            "condition",
            &[
                Message::HullLow,
                Message::HullCritical,
                Message::ShieldsLow,
                Message::ShieldsCritical,
                Message::FuelLow,
                Message::FuelCritical,
                Message::BoostLow,
            ],
        ),
        (
            "systems",
            &[
                Message::Power,
                Message::Thrusters,
                Message::ShieldGenerator,
                Message::Weapons,
                Message::Cooling,
                Message::QuantumDrive,
            ],
        ),
        (
            "on-foot",
            &[
                Message::HealthLow,
                Message::HealthCritical,
                Message::Bleeding,
                Message::HydrationLow,
                Message::HydrationCritical,
                Message::NutritionLow,
                Message::NutritionCritical,
                Message::Radiation,
                Message::AirBad,
                Message::AirOk,
            ],
        ),
        (
            "events",
            &[
                Message::QuantumArrived,
                Message::QuantumInterrupted,
                Message::Contract,
                Message::Objective,
            ],
        ),
    ];

    /// Its name in the settings, of its clips and (with `message-`) of its description; the same
    /// as in JSON.
    pub fn id(self) -> &'static str {
        match self {
            Message::PullUp => "pull_up",
            Message::Missile => "missile",
            Message::Terrain => "terrain",
            Message::TooLowTerrain => "too_low_terrain",
            Message::HullCritical => "hull_critical",
            Message::ShieldsCritical => "shields_critical",
            Message::Hit => "hit",
            Message::FuelCritical => "fuel_critical",
            Message::HullLow => "hull_low",
            Message::ShieldsLow => "shields_low",
            Message::Proximity => "proximity",
            Message::Power => "power",
            Message::Thrusters => "thrusters",
            Message::ShieldGenerator => "shield_generator",
            Message::Weapons => "weapons",
            Message::Cooling => "cooling",
            Message::Radar => "radar",
            Message::QuantumDrive => "quantum_drive",
            Message::FuelLow => "fuel_low",
            Message::BoostLow => "boost_low",
            Message::QuantumInterrupted => "quantum_interrupted",
            Message::QuantumArrived => "quantum_arrived",
            Message::Contract => "contract",
            Message::Objective => "objective",
            Message::HealthLow => "health_low",
            Message::HealthCritical => "health_critical",
            Message::Bleeding => "bleeding",
            Message::HydrationLow => "hydration_low",
            Message::HydrationCritical => "hydration_critical",
            Message::NutritionLow => "nutrition_low",
            Message::NutritionCritical => "nutrition_critical",
            Message::Radiation => "radiation",
            Message::AirBad => "air_bad",
            Message::AirOk => "air_ok",
        }
    }

    /// Shown on the displays (aviation English, like the voice).
    pub fn label(self) -> &'static str {
        match self {
            Message::PullUp => "PULL UP",
            Message::Missile => "MISSILE",
            Message::Terrain => "TERRAIN",
            Message::TooLowTerrain => "TOO LOW TERRAIN",
            Message::HullCritical => "HULL CRITICAL",
            Message::ShieldsCritical => "SHIELDS CRITICAL",
            Message::Hit => "TAKING HITS",
            Message::FuelCritical => "FUEL CRITICAL",
            Message::HullLow => "HULL LOW",
            Message::ShieldsLow => "SHIELDS LOW",
            Message::Proximity => "PROXIMITY",
            Message::Power => "POWER FAULT",
            Message::Thrusters => "THRUSTER FAULT",
            Message::ShieldGenerator => "SHIELD GEN FAULT",
            Message::Weapons => "WEAPONS FAULT",
            Message::Cooling => "COOLING FAULT",
            Message::Radar => "RADAR LOCK",
            Message::QuantumDrive => "QUANTUM DRIVE FAULT",
            Message::FuelLow => "FUEL LOW",
            Message::BoostLow => "BOOST LOW",
            Message::QuantumInterrupted => "QUANTUM INTERRUPTED",
            Message::QuantumArrived => "QUANTUM COMPLETE",
            Message::Contract => "NEW CONTRACT",
            Message::Objective => "NEW OBJECTIVE",
            Message::HealthLow => "HEALTH LOW",
            Message::HealthCritical => "HEALTH CRITICAL",
            Message::Bleeding => "BLEEDING",
            Message::HydrationLow => "HYDRATION LOW",
            Message::HydrationCritical => "HYDRATION CRITICAL",
            Message::NutritionLow => "NUTRITION LOW",
            Message::NutritionCritical => "NUTRITION CRITICAL",
            Message::Radiation => "RADIATION",
            Message::AirBad => "AIR NOT BREATHABLE",
            Message::AirOk => "AIR BREATHABLE",
        }
    }

    /// How it looks, unless the game says how bad it is (the systems' lamps).
    pub fn style(self) -> MessageStyle {
        match self {
            Message::PullUp
            | Message::Missile
            | Message::HullCritical
            | Message::ShieldsCritical
            | Message::Hit
            | Message::Radar
            | Message::FuelCritical
            | Message::QuantumInterrupted
            | Message::HealthCritical
            | Message::Bleeding
            | Message::HydrationCritical
            | Message::NutritionCritical
            | Message::Proximity => MessageStyle::Warning,
            Message::QuantumArrived
            | Message::Contract
            | Message::Objective
            | Message::AirBad
            | Message::AirOk => MessageStyle::Notice,
            _ => MessageStyle::Caution,
        }
    }

    /// About the ground: a flight display draws these in the middle of the attitude.
    pub fn is_terrain(self) -> bool {
        matches!(
            self,
            Message::PullUp | Message::Terrain | Message::TooLowTerrain
        )
    }

    /// About the player on foot or in EVA, not the ship.
    pub fn is_on_foot(self) -> bool {
        Self::GROUPS
            .iter()
            .any(|(group, list)| *group == "on-foot" && list.contains(&self))
    }

    /// The value it begins at, if the player can set one.
    pub fn threshold(self) -> Option<Threshold> {
        let percent = |default| Threshold {
            default,
            min: 1.0,
            max: 95.0,
            step: 1.0,
            unit: " %",
        };
        Some(match self {
            Message::FuelLow => percent(20.0),
            Message::FuelCritical => percent(10.0),
            Message::HealthLow => percent(50.0),
            Message::HealthCritical => percent(30.0),
            Message::HullLow
            | Message::ShieldsLow
            | Message::HydrationLow
            | Message::NutritionLow => percent(30.0),
            Message::HullCritical
            | Message::ShieldsCritical
            | Message::HydrationCritical
            | Message::NutritionCritical => percent(15.0),
            Message::Terrain => Threshold {
                default: TERRAIN_M,
                min: 100.0,
                max: TERRAIN_M,
                step: 100.0,
                unit: " m",
            },
            Message::TooLowTerrain => Threshold {
                default: TOO_LOW_M,
                min: 10.0,
                max: 500.0,
                step: 5.0,
                unit: " m",
            },
            _ => return None,
        })
    }

    /// The milder message of the same thing: out of place while this one is shown.
    pub fn milder(self) -> Option<Message> {
        match self {
            Message::HullCritical => Some(Message::HullLow),
            Message::ShieldsCritical => Some(Message::ShieldsLow),
            Message::FuelCritical => Some(Message::FuelLow),
            Message::HealthCritical => Some(Message::HealthLow),
            Message::HydrationCritical => Some(Message::HydrationLow),
            Message::NutritionCritical => Some(Message::NutritionLow),
            _ => None,
        }
    }

    /// Shown until the player says otherwise; the game shows contracts and objectives itself.
    fn shown_by_default(self) -> bool {
        !matches!(self, Message::Contract | Message::Objective)
    }

    /// When and how it is said.
    fn speech(self) -> Speech {
        let ground = self.is_terrain();
        Speech {
            clip: self.id().into(),
            cuts_in: matches!(self, Message::PullUp | Message::Missile),
            alone: self == Message::PullUp,
            // The terrain ones after TSO-C151b, appendix 1: PULL UP over and over, a cycle of two
            // sweeps and the words in 2 s at most (3.3 e); a caution ahead every 7 s (table 4-2);
            // TOO LOW TERRAIN only again when it got worse (`ActiveMessage::worse`).
            repeat_s: match self {
                Message::PullUp => Some(1.85),
                Message::Missile => Some(5.0),
                Message::Terrain => Some(7.0),
                Message::HullCritical
                | Message::ShieldsCritical
                | Message::HealthCritical
                | Message::Bleeding => Some(15.0),
                Message::FuelCritical => Some(60.0),
                // Hours go by like this.
                Message::HydrationCritical | Message::NutritionCritical => Some(300.0),
                _ => None,
            },
            // Shields come and go in a fight, and so do hits and the boost.
            quiet_s: match self {
                Message::Hit | Message::BoostLow | Message::Radiation => 30.0,
                Message::Missile => 0.0,
                _ if ground || self.style() == MessageStyle::Notice => 0.0,
                _ => 10.0,
            },
            covers: self.milder().map(|m| m.id().into()),
        }
    }
}

/// What the player can set for a message to begin at, in `unit`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Threshold {
    pub default: f32,
    pub min: f32,
    pub max: f32,
    pub step: f32,
    pub unit: &'static str,
}

/// The player's switches of one message.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct Switches {
    pub show: bool,
    /// Spoken, when shown and the voice is on.
    pub voice: bool,
    /// Where it begins, when not at the default: % left of the hull or shields, metres above
    /// the ground.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub threshold: Option<f32>,
}

impl Default for Switches {
    fn default() -> Self {
        Self {
            show: true,
            voice: true,
            threshold: None,
        }
    }
}

/// By [`Message::id`]; one without an entry is as by default.
pub type MessageChoice = BTreeMap<String, Switches>;

/// The ship's computer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "snake_case")]
pub enum Voice {
    #[default]
    Female,
    Male,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct MessageSettings {
    /// Say them aloud on this computer.
    pub sound: bool,
    /// Have the other devices say them: phones, tablets and computers with SC Co-Pilot.
    pub devices: bool,
    pub voice: Voice,
    /// How loud this computer says them, percent (100: as recorded); the other devices have a
    /// volume of their own.
    pub volume: u8,
    /// The switches by message (`pull_up`, `hull_low`...); one not listed is as by default.
    pub list: MessageChoice,
}

impl Default for MessageSettings {
    fn default() -> Self {
        Self {
            sound: false,
            devices: false,
            voice: Voice::default(),
            volume: 100,
            list: MessageChoice::default(),
        }
    }
}

impl MessageSettings {
    pub fn switches(&self, m: Message) -> Switches {
        self.list.get(m.id()).copied().unwrap_or(Switches {
            show: m.shown_by_default(),
            ..Switches::default()
        })
    }

    /// Where a message begins, in the unit of its threshold; 0 when it has none.
    pub fn threshold(&self, m: Message) -> f32 {
        m.threshold().map_or(0.0, |t| {
            let own = self.switches(m).threshold.filter(|v| v.is_finite());
            own.unwrap_or(t.default).clamp(t.min, t.max)
        })
    }
}

/// When and how a message is said.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Speech {
    /// The clip's name; who has none by it plays the tones of the message's style.
    pub clip: String,
    /// Said over a milder message that is being said.
    #[serde(default)]
    pub cuts_in: bool,
    /// Nothing else is said while it lasts.
    #[serde(default)]
    pub alone: bool,
    /// Seconds from one callout to the next while it lasts; without: said once.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repeat_s: Option<f64>,
    /// Gone and back again, it is not said sooner than this after the last time.
    #[serde(default)]
    pub quiet_s: f64,
    /// The `id` of a milder message that counts as said with this one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub covers: Option<String>,
}

/// A message in force, with all a display needs to show and say it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ActiveMessage {
    /// What it is about (`pull_up`, `hull_low`...). New ones may come at any time: show them too.
    pub id: String,
    /// To be shown as it is: `PULL UP`.
    pub text: String,
    pub style: MessageStyle,
    /// `#rrggbb` instead of the style's color.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    /// 0 is the most urgent.
    pub urgency: u8,
    #[serde(default)]
    pub flashing: bool,
    /// How many times it got clearly worse since it began: said again each time.
    #[serde(default)]
    pub worse: u32,
    /// About the ground: for the middle of an attitude display.
    #[serde(default)]
    pub ground: bool,
    /// Shown on the overlay in the game alone; other displays only say it.
    #[serde(default)]
    pub overlay_only: bool,
    /// Without: only shown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speech: Option<Speech>,
}

impl ActiveMessage {
    /// The message as it is by itself, spoken.
    pub fn new(m: Message) -> Self {
        let urgency = Message::ALL.iter().position(|a| *a == m).unwrap_or(0);
        Self {
            id: m.id().into(),
            text: m.label().into(),
            style: m.style(),
            color: None,
            urgency: urgency as u8,
            flashing: false,
            worse: 0,
            ground: m.is_terrain(),
            // The displays have the vitals anyway, but nothing else says that the player bleeds.
            overlay_only: m.is_on_foot() && m != Message::Bleeding,
            speech: Some(m.speech()),
        }
    }
}

fn known_voice<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Voice, D::Error> {
    let name = String::deserialize(d)?;
    let voice = serde::de::value::StrDeserializer::<D::Error>::new(&name);
    Ok(Voice::deserialize(voice).unwrap_or_default())
}

/// Who says the messages on the devices that are not SC Monitor's computer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Speaking {
    /// One this program does not know is the default one.
    #[serde(default, deserialize_with = "known_voice")]
    pub voice: Voice,
    /// The computer of an alien ship.
    pub alien: bool,
    /// Another value: the recordings (`/vehicle/messages/clips/{clip}`) may have changed.
    #[serde(default)]
    pub clips: String,
}

/// `/vehicle/messages`: only what the player wants to see.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Messages {
    /// The most urgent first.
    pub active: Vec<ActiveMessage>,
    /// The one the player tries out in the settings, for a few seconds.
    pub test: Option<ActiveMessage>,
    /// Without: other devices only show them.
    pub speaking: Option<Speaking>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_message_is_listed_once_by_its_json_name() {
        let groups = Message::GROUPS.iter().flat_map(|(_, list)| *list);
        let mut listed: Vec<_> = groups.map(|m| m.id()).collect();
        let mut all = Message::ALL.map(Message::id);
        listed.sort_unstable();
        all.sort_unstable();
        assert_eq!(listed, all);
        assert!(all.windows(2).all(|w| w[0] != w[1]));
        for m in Message::ALL {
            assert_eq!(serde_json::to_value(m).unwrap(), m.id());
        }
    }

    /// A display may be older than SC Monitor: a message it never heard of still arrives whole.
    #[test]
    fn a_message_nobody_knows_yet() {
        let json = r##"{"active":[{"id":"tea_ready","text":"TEA READY","style":"notice",
            "color":"#ff00ff","urgency":200}],"test":null,"speaking":null}"##;
        let m: Messages = serde_json::from_str(json).unwrap();
        assert_eq!(m.active[0].text, "TEA READY");
        assert_eq!(m.active[0].speech, None);
        // Nor does a style, a voice or a field from a later version take the others down.
        let json = r#"{"active":[{"id":"a","text":"A","style":"sparkling","urgency":1,"size":3,
            "speech":{"clip":"a","whispered":true}}],"test":null,"later":{},
            "speaking":{"voice":"robot","alien":true,"speed":2}}"#;
        let m: Messages = serde_json::from_str(json).unwrap();
        assert_eq!(m.active[0].style, MessageStyle::Caution);
        assert_eq!(m.active[0].speech.as_ref().unwrap().clip, "a");
        let who = m.speaking.unwrap();
        assert!(who.voice == Voice::Female && who.alien);
        let male: Speaking = serde_json::from_str(r#"{"voice":"male","alien":false}"#).unwrap();
        assert_eq!(male.voice, Voice::Male);
        let own = ActiveMessage::new(Message::HullCritical);
        let back = serde_json::from_value(serde_json::to_value(&own).unwrap()).unwrap();
        assert_eq!(own, back);
    }

    #[test]
    fn on_foot_only_on_the_overlay() {
        assert!(ActiveMessage::new(Message::HealthLow).overlay_only);
        assert!(!ActiveMessage::new(Message::HullLow).overlay_only);
        assert!(!ActiveMessage::new(Message::Bleeding).overlay_only);
    }

    #[test]
    fn contracts_are_off_until_switched_on() {
        let s = MessageSettings::default();
        assert!(!s.switches(Message::Contract).show && s.switches(Message::FuelLow).show);
    }

    #[test]
    fn thresholds() {
        let mut s = MessageSettings::default();
        assert_eq!(s.threshold(Message::HullLow), 30.0);
        assert_eq!(s.threshold(Message::Missile), 0.0);
        let mut set = |m: Message, v| {
            let own = Switches {
                threshold: Some(v),
                ..Default::default()
            };
            s.list.insert(m.id().into(), own);
        };
        set(Message::HullLow, 40.0);
        // Typed into the file by hand.
        set(Message::TooLowTerrain, -5.0);
        set(Message::Terrain, f32::NAN);
        assert_eq!(s.threshold(Message::HullLow), 40.0);
        assert_eq!(s.threshold(Message::TooLowTerrain), 10.0);
        assert_eq!(s.threshold(Message::Terrain), TERRAIN_M);
    }
}
