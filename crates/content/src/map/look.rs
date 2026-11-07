//! A map's own look over its atmosphere's (D118): the atmosphere it chooses and single
//! fields of fog, light and grade in `landscape.environment`, as Warcraft III maps set
//! their own fog and light. Each override is merged field by field over the atmosphere
//! (the renderer's `look` module; precedence there), so every field is optional here.

use crate::atmosphere::{FogOrigin, FogStyle};
use serde::{Deserialize, Serialize};
use serde_with::skip_serializing_none;

/// The map's fog fields over its atmosphere's.
#[skip_serializing_none]
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MapFog {
    /// Fog by distance from the eye.
    pub distance: Option<MapDistanceFog>,
    /// Fog lying low: densest at and below a height, thinning upward.
    pub height: Option<MapHeightFog>,
}

#[skip_serializing_none]
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MapDistanceFog {
    pub style: Option<FogStyle>,
    pub from: Option<FogOrigin>,
    /// `#rrggbb`.
    pub color: Option<String>,
    /// Metres from the eye where it begins.
    pub start: Option<f64>,
    /// Linear: metres from the eye where it is full.
    pub end: Option<f64>,
    /// Exponential styles: thickness per metre past `start`.
    pub density: Option<f64>,
    /// Most fog, 0–1 (0 turns it off).
    pub max: Option<f64>,
}

#[skip_serializing_none]
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MapHeightFog {
    /// `#rrggbb`.
    pub color: Option<String>,
    /// World height (metres) at and below which it is densest; cliff level n stands at
    /// 3n metres.
    pub top: Option<f64>,
    /// Metres above `top` over which its density falls to a third.
    pub falloff: Option<f64>,
    /// Thickness per metre of view where densest.
    pub density: Option<f64>,
    /// Most fog, 0–1 (0 turns it off).
    pub max: Option<f64>,
}

/// The atmosphere's light fields the map sets.
#[skip_serializing_none]
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MapLight {
    pub sun_tint: Option<String>,
    pub sun_strength: Option<f64>,
    /// Degrees the sun's orbit turns about the vertical.
    pub sun_direction: Option<f64>,
    /// The sun's elevation scale (60: the orbit as it is).
    pub sun_height: Option<f64>,
    pub ambient_tint: Option<String>,
    pub ambient_strength: Option<f64>,
    pub sky_tint: Option<String>,
    pub fill_strength: Option<f64>,
    pub shadow_softness: Option<f64>,
}

/// The atmosphere's grade fields the map sets.
#[skip_serializing_none]
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MapGrade {
    pub exposure: Option<f64>,
    pub contrast: Option<f64>,
    pub saturation: Option<f64>,
    pub shadow_tint: Option<String>,
    pub highlight_tint: Option<String>,
    pub split_strength: Option<f64>,
    pub shadow_lift: Option<f64>,
    pub vignette: Option<f64>,
}

/// Problems of a map's overrides, as (location under `landscape.environment`, message).
/// The whole look is checked again when it loads, with the atmosphere under it.
pub fn problems(
    fog: Option<&MapFog>,
    light: Option<&MapLight>,
    grade: Option<&MapGrade>,
) -> Vec<(String, String)> {
    use crate::atmosphere::Check;
    let mut c = Check::default();
    if let Some(f) = fog {
        if let Some(d) = &f.distance {
            c.color("fog.distance.color", d.color.as_deref());
            c.range("fog.distance.start", d.start, 0.0, 100_000.0);
            c.range("fog.distance.end", d.end, 0.0, 100_000.0);
            c.range("fog.distance.density", d.density, 0.0, 10.0);
            c.range("fog.distance.max", d.max, 0.0, 1.0);
        }
        if let Some(h) = &f.height {
            c.color("fog.height.color", h.color.as_deref());
            c.range("fog.height.top", h.top, -1000.0, 1000.0);
            c.range("fog.height.falloff", h.falloff, 0.1, 1000.0);
            c.range("fog.height.density", h.density, 0.0, 10.0);
            c.range("fog.height.max", h.max, 0.0, 1.0);
        }
    }
    if let Some(l) = light {
        c.color("light.sunTint", l.sun_tint.as_deref());
        c.color("light.ambientTint", l.ambient_tint.as_deref());
        c.color("light.skyTint", l.sky_tint.as_deref());
        c.range("light.sunStrength", l.sun_strength, 0.0, 3.0);
        c.range("light.sunDirection", l.sun_direction, -180.0, 180.0);
        c.range("light.sunHeight", l.sun_height, 15.0, 85.0);
        c.range("light.ambientStrength", l.ambient_strength, 0.0, 3.0);
        c.range("light.fillStrength", l.fill_strength, 0.0, 3.0);
        c.range("light.shadowSoftness", l.shadow_softness, 0.0, 8.0);
    }
    if let Some(g) = grade {
        c.color("grade.shadowTint", g.shadow_tint.as_deref());
        c.color("grade.highlightTint", g.highlight_tint.as_deref());
        c.range("grade.exposure", g.exposure, 0.25, 4.0);
        c.range("grade.contrast", g.contrast, 0.5, 2.0);
        c.range("grade.saturation", g.saturation, 0.0, 2.0);
        c.range("grade.splitStrength", g.split_strength, 0.0, 1.0);
        c.range("grade.shadowLift", g.shadow_lift, 0.0, 1.0);
        c.range("grade.vignette", g.vignette, 0.0, 1.0);
    }
    c.problems
}
