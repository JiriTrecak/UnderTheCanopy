//! What scenery shows besides its model (D118): the light it gives, how that light
//! flickers, the looping effects it plays, and a placement's changes to them. All of it is
//! presentation: the simulation never reads it.

use super::{AuthoringId, Light};
use serde::{Deserialize, Serialize};
use serde_with::skip_serializing_none;

/// Most intensity a scenery light may have.
pub const LIGHT_INTENSITY_MAX: f64 = 64.0;
/// Longest range of a scenery light, in metres (before the placement's scale).
pub const LIGHT_RANGE_MAX: f64 = 48.0;
/// Longest offset of a light or effect from its model's origin or socket, in metres.
pub const OFFSET_MAX: f64 = 64.0;
/// Most looping effects one placement plays (its definition's and its own together).
pub const MAX_SCENERY_EFFECTS: usize = 4;

/// How a light wavers like a flame: its intensity dips by up to `amount` (0–1), about
/// `rate` times a second (0.1–30). Shown only, never simulated; each placement wavers on
/// its own.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LightFlicker {
    pub amount: f64,
    pub rate: f64,
}

/// How a scenery light fades with distance `d` up to its `range`.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum LightFalloff {
    /// `intensity · (1 − d / range)` in light: full at the centre, fading evenly to
    /// nothing at the range; broad, soft pools (D118's default until D121).
    Linear,
    /// `intensity · window(d) / d²`: the windowed inverse square of spells and effects.
    Physical,
    /// Warcraft III's lighting, scenery's default (D121): `intensity · colour · (1 − d /
    /// range) · N·L` in display values, so intensity 1 lights a surface facing it as
    /// brightly as its own colour, and the Warcraft lights on a surface together light
    /// it at most that brightly. A tight pool with a bright, yellower heart; the
    /// intensities of Warcraft's light records as they are.
    #[default]
    Warcraft,
}

/// A placement's change to its scenery's light: each field it gives replaces the
/// definition's (`intensity: 0` puts the light out). Without a definition light it adds
/// one, and then needs `color`, `intensity` and `range`.
#[skip_serializing_none]
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LightChange {
    pub x: Option<f64>,
    pub y: Option<f64>,
    pub z: Option<f64>,
    /// `#rrggbb`.
    pub color: Option<String>,
    pub intensity: Option<f64>,
    pub range: Option<f64>,
    pub falloff: Option<LightFalloff>,
    pub socket: Option<String>,
    pub flicker: Option<LightFlicker>,
}

impl LightChange {
    /// The light of a placement changing its scenery's `light` by `change`: `None` when
    /// neither gives a whole light.
    pub fn apply(change: Option<&LightChange>, light: Option<&Light>) -> Option<Light> {
        let Some(c) = change else {
            return light.cloned();
        };
        let base = match light {
            Some(l) => l.clone(),
            None => Light {
                x: 0.0,
                y: 0.0,
                z: 0.0,
                color: c.color.clone()?,
                intensity: c.intensity?,
                range: c.range?,
                falloff: None,
                socket: None,
                flicker: None,
            },
        };
        Some(Light {
            x: c.x.unwrap_or(base.x),
            y: c.y.unwrap_or(base.y),
            z: c.z.unwrap_or(base.z),
            color: c.color.clone().unwrap_or(base.color),
            intensity: c.intensity.unwrap_or(base.intensity),
            range: c.range.unwrap_or(base.range),
            falloff: c.falloff.or(base.falloff),
            socket: c.socket.clone().or(base.socket),
            flicker: c.flicker.or(base.flicker),
        })
    }
}

/// A looping effect a piece of scenery plays while it is on screen (a torch's flame, a
/// brazier's fire): `effect` from a model socket (or node), else the model's origin,
/// offset by `x, y, z` model metres.
#[skip_serializing_none]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SceneryEffect {
    /// An effect id (`effect.…`).
    pub effect: AuthoringId,
    pub socket: Option<String>,
    pub x: Option<f64>,
    pub y: Option<f64>,
    pub z: Option<f64>,
}

impl SceneryEffect {
    pub fn offset(&self) -> [f64; 3] {
        [
            self.x.unwrap_or(0.0),
            self.y.unwrap_or(0.0),
            self.z.unwrap_or(0.0),
        ]
    }
}

/// `#rrggbb` as sRGB bytes.
pub fn parse_hex_color(text: &str) -> Option<[u8; 3]> {
    let hex = text.strip_prefix('#')?;
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let byte = |i: usize| u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).ok();
    Some([byte(0)?, byte(1)?, byte(2)?])
}

/// `#rrggbb` as linear RGB.
pub fn linear_color(text: &str) -> Option<[f32; 3]> {
    parse_hex_color(text).map(|c| {
        c.map(|v| {
            let s = f32::from(v) / 255.0;
            if s <= 0.04045 {
                s / 12.92
            } else {
                ((s + 0.055) / 1.055).powf(2.4)
            }
        })
    })
}

/// What is wrong with a scenery light's values; `at` names it.
pub fn light_problems(light: &Light, at: &str) -> Vec<String> {
    let mut found = Vec::new();
    if parse_hex_color(&light.color).is_none() {
        found.push(format!("{at}.color: not #rrggbb"));
    }
    if !(0.0..=LIGHT_INTENSITY_MAX).contains(&light.intensity) {
        found.push(format!("{at}.intensity: 0 to {LIGHT_INTENSITY_MAX}"));
    }
    if !(light.range > 0.0 && light.range <= LIGHT_RANGE_MAX) {
        found.push(format!("{at}.range: above 0 and at most {LIGHT_RANGE_MAX}"));
    }
    if [light.x, light.y, light.z].iter().any(|v| !offset_ok(*v)) {
        found.push(format!("{at}: offsets at most {OFFSET_MAX} metres"));
    }
    if let Some(f) = &light.flicker {
        if !(0.0..=1.0).contains(&f.amount) {
            found.push(format!("{at}.flicker.amount: 0 to 1"));
        }
        if !(0.1..=30.0).contains(&f.rate) {
            found.push(format!("{at}.flicker.rate: 0.1 to 30"));
        }
    }
    if light.socket.as_ref().is_some_and(|s| s.is_empty()) {
        found.push(format!("{at}.socket: empty"));
    }
    found
}

/// A finite offset within [`OFFSET_MAX`].
fn offset_ok(v: f64) -> bool {
    (-OFFSET_MAX..=OFFSET_MAX).contains(&v)
}

/// What is wrong with a list of scenery effects; `at` names the list and `known` says
/// whether an effect id exists (`None`: not checked here).
pub fn effect_problems(
    effects: &[SceneryEffect],
    at: &str,
    known: Option<&dyn Fn(&str) -> bool>,
) -> Vec<String> {
    let mut found = Vec::new();
    if effects.len() > MAX_SCENERY_EFFECTS {
        found.push(format!("{at}: at most {MAX_SCENERY_EFFECTS} effects"));
    }
    for (i, e) in effects.iter().enumerate() {
        if known.is_some_and(|known| !known(e.effect.as_str())) {
            found.push(format!("{at}.{i}: unknown effect {}", e.effect));
        }
        if e.offset().iter().any(|v| !offset_ok(*v)) {
            found.push(format!("{at}.{i}: offsets at most {OFFSET_MAX} metres"));
        }
        if e.socket.as_ref().is_some_and(|s| s.is_empty()) {
            found.push(format!("{at}.{i}.socket: empty"));
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn torch() -> Light {
        Light {
            x: 0.0,
            y: 2.0,
            z: 0.0,
            color: "#ff8a35".into(),
            intensity: 4.0,
            range: 6.0,
            falloff: None,
            socket: Some("socket_flame".into()),
            flicker: Some(LightFlicker {
                amount: 0.3,
                rate: 6.0,
            }),
        }
    }

    #[test]
    fn placement_changes_replace_what_they_give() {
        let change = LightChange {
            color: Some("#4080ff".into()),
            range: Some(9.0),
            ..Default::default()
        };
        let light = LightChange::apply(Some(&change), Some(&torch())).unwrap();
        assert_eq!(light.color, "#4080ff");
        assert_eq!(light.range, 9.0);
        assert_eq!(light.intensity, 4.0);
        assert_eq!(light.socket.as_deref(), Some("socket_flame"));
        // No definition light: a whole light or none.
        assert_eq!(LightChange::apply(Some(&change), None), None);
        let whole = LightChange {
            intensity: Some(2.0),
            ..change
        };
        assert!(LightChange::apply(Some(&whole), None).is_some());
        assert_eq!(LightChange::apply(None, Some(&torch())), Some(torch()));
    }

    #[test]
    fn lights_and_effects_are_checked() {
        assert!(light_problems(&torch(), "light").is_empty());
        let bad = Light {
            color: "orange".into(),
            range: 0.0,
            flicker: Some(LightFlicker {
                amount: 2.0,
                rate: 0.0,
            }),
            ..torch()
        };
        assert_eq!(light_problems(&bad, "light").len(), 4);
        let effects = vec![SceneryEffect {
            effect: AuthoringId::new("effect.test.flame").unwrap(),
            socket: None,
            x: Some(100.0),
            y: None,
            z: None,
        }];
        let known = |id: &str| id == "effect.test.other";
        assert_eq!(effect_problems(&effects, "effects", Some(&known)).len(), 2);
        assert_eq!(effect_problems(&effects, "effects", None).len(), 1);
        assert_eq!(linear_color("#ffffff"), Some([1.0; 3]));
    }
}
