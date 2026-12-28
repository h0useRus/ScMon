//! The game overlay's settings: which elements it shows, where, how large and how opaque.

use serde::{Deserialize, Serialize};

/// How small and how large an element can be made (1: its normal size).
pub const OVERLAY_SCALE: std::ops::RangeInclusive<f32> = 0.5..=3.0;
/// An element is never made so faint that it cannot be found again.
pub const OVERLAY_OPACITY: std::ops::RangeInclusive<f32> = 0.2..=1.0;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct OverlaySettings {
    /// Shown while the game is in front.
    pub enabled: bool,
    /// Shows and hides it in the game, `Ctrl+Alt+O`; empty: none.
    pub hotkey: String,
    /// Its look: `auto` (by the vehicle's manufacturer) or a skin's id (`default`, `drake`...).
    pub skin: String,
    /// The flight warnings.
    pub warnings: OverlayElement,
    /// Where the ship shows the scan signature: it is read there, and the result is under it.
    pub scan: OverlayElement,
    /// The side panel with its tabs.
    pub panel: OverlayElement,
}

impl Default for OverlaySettings {
    fn default() -> Self {
        Self {
            enabled: false,
            hotkey: "Ctrl+Alt+O".into(),
            skin: "auto".into(),
            warnings: OverlayElement::at(0.5, 0.2),
            scan: OverlayElement::at(0.5, 0.355),
            panel: OverlayElement::at(0.99, 0.4),
        }
    }
}

/// One element, in a window of its own.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(default)]
pub struct OverlayElement {
    pub show: bool,
    /// Its place across the game's screen, whatever its size: 0 at the left edge, 0.5 in the
    /// middle, 1 at the right edge.
    pub x: f32,
    /// The same from the top (0) to the bottom (1).
    pub y: f32,
    /// 1: its normal size, which follows the screen's height.
    pub scale: f32,
    pub opacity: f32,
}

impl OverlayElement {
    const fn at(x: f32, y: f32) -> Self {
        Self {
            show: true,
            x,
            y,
            scale: 1.0,
            opacity: 0.9,
        }
    }
}

impl Default for OverlayElement {
    fn default() -> Self {
        Self::at(0.5, 0.5)
    }
}

impl OverlaySettings {
    /// The same with every value inside its range (a file edited by hand, the API).
    pub fn checked(mut self) -> Result<Self, String> {
        self.hotkey = match self.hotkey.trim() {
            "" => String::new(),
            text => Hotkey::parse(text)
                .ok_or_else(|| format!("the overlay's key combination is not valid: {text}"))?
                .to_string(),
        };
        let within = |v: f32, range: std::ops::RangeInclusive<f32>, other: f32| {
            if v.is_finite() {
                v.clamp(*range.start(), *range.end())
            } else {
                other
            }
        };
        for e in [&mut self.warnings, &mut self.scan, &mut self.panel] {
            e.x = within(e.x, 0.0..=1.0, 0.5);
            e.y = within(e.y, 0.0..=1.0, 0.5);
            e.scale = within(e.scale, OVERLAY_SCALE, 1.0);
            e.opacity = within(e.opacity, OVERLAY_OPACITY, 0.9);
        }
        Ok(self)
    }
}

/// A key combination: a letter, a digit or F1 to F24, with Ctrl, Alt or Shift. Only an F key
/// may stand alone: a letter would be taken from every program, the game's chat too.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hotkey {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub key: HotkeyKey,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotkeyKey {
    /// `A` to `Z`, `0` to `9`.
    Char(char),
    /// F1 to F24.
    F(u8),
}

impl Hotkey {
    pub fn parse(text: &str) -> Option<Self> {
        let (mut ctrl, mut alt, mut shift, mut key) = (false, false, false, None);
        for part in text.split('+') {
            let part = part.trim().to_ascii_uppercase();
            match part.as_str() {
                "CTRL" => ctrl = true,
                "ALT" => alt = true,
                "SHIFT" => shift = true,
                _ if key.is_some() => return None,
                _ => key = Some(HotkeyKey::parse(&part)?),
            }
        }
        let key = key?;
        // Shift alone still types a letter.
        (ctrl || alt || matches!(key, HotkeyKey::F(_))).then_some(Self {
            ctrl,
            alt,
            shift,
            key,
        })
    }
}

impl HotkeyKey {
    fn parse(part: &str) -> Option<Self> {
        let mut chars = part.chars();
        match (chars.next()?, chars.as_str()) {
            (c, "") if c.is_ascii_alphanumeric() => Some(Self::Char(c)),
            ('F', n) => n.parse().ok().filter(|n| (1..=24).contains(n)).map(Self::F),
            _ => None,
        }
    }
}

impl std::fmt::Display for Hotkey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for (on, name) in [
            (self.ctrl, "Ctrl+"),
            (self.alt, "Alt+"),
            (self.shift, "Shift+"),
        ] {
            if on {
                f.write_str(name)?;
            }
        }
        match self.key {
            HotkeyKey::Char(c) => write!(f, "{c}"),
            HotkeyKey::F(n) => write!(f, "F{n}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_combinations() {
        let same = |t: &str| Hotkey::parse(t).map(|k| k.to_string());
        assert_eq!(same("ctrl + alt+o").as_deref(), Some("Ctrl+Alt+O"));
        assert_eq!(same("Shift+F11").as_deref(), Some("Shift+F11"));
        assert_eq!(same("F24").as_deref(), Some("F24"));
        for bad in [
            "", "O", "Shift+O", "Ctrl", "Ctrl+A+B", "Ctrl+F25", "Ctrl+Ж", "Ctrl+",
        ] {
            assert_eq!(same(bad), None, "{bad}");
        }
        assert!(Hotkey::parse(&OverlaySettings::default().hotkey).is_some());
    }

    #[test]
    fn values_out_of_range_are_brought_back() {
        let mut s = OverlaySettings::default();
        s.warnings.x = f32::NAN;
        s.scan.y = 7.0;
        s.panel.scale = 100.0;
        s.panel.opacity = 0.0;
        let s = s.checked().unwrap();
        assert_eq!((s.warnings.x, s.scan.y), (0.5, 1.0));
        assert_eq!((s.panel.scale, s.panel.opacity), (3.0, 0.2));
        let s = OverlaySettings {
            hotkey: "O".into(),
            ..Default::default()
        };
        assert!(s.checked().is_err());
    }
}
