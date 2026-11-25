//! World fog (D118): distance fog in Warcraft III's three styles and height fog that fills
//! low ground, as an atmosphere or a map authors it; the renderer resolves it
//! (`canopy_render::world_fog`).

use super::Hex;
use serde::Deserialize;

/// A biome's or a map's fog: distance fog, height fog, either or both.
#[derive(Debug, Clone, Copy, PartialEq, Default, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Fog {
    #[serde(default)]
    pub distance: Option<DistanceFog>,
    #[serde(default)]
    pub height: Option<HeightFog>,
    /// How surfaces mix with the fog (display values when absent, D121).
    #[serde(default)]
    pub blend: FogBlend,
}

/// How a surface's colour mixes with the fog's.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum FogBlend {
    /// In linear light, as light scatters: a little dark fog over black lifts it a lot
    /// (a quarter of `#3c463c` over black shows as `#1a1c1a`), which washes dark places
    /// out (D120). Kept as an option.
    Linear,
    /// In display values, as Warcraft III mixes it (the default, D121): black takes the
    /// fog's share of the fog's displayed colour (a quarter of `#3c463c` shows as
    /// `#0f120f`), so a fogged dark place stays dark while distant ground still sinks
    /// into the fog's colour.
    #[default]
    Display,
}

/// How distance fog thickens with distance (Warcraft III's fog styles).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum FogStyle {
    /// From none at `start` to full at `end`.
    #[default]
    Linear,
    /// `1 − exp(−density · x)`: thick near, a long tail.
    Exponential,
    /// `1 − exp(−(density · x)²)`: clear near, then a wall.
    ExponentialSquared,
}

/// Where distance fog counts its distances from.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum FogOrigin {
    /// The eye, as Warcraft III does: zooming out fogs more of the view.
    Eye,
    /// The camera's focus (the default): `start` and `end` count from the eye's distance
    /// to what it looks at, so the view at its focus fogs the same at every zoom.
    #[default]
    Focus,
}

/// Fog by distance from the eye.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DistanceFog {
    #[serde(default)]
    pub style: FogStyle,
    #[serde(default)]
    pub from: FogOrigin,
    pub color: Hex,
    /// Metres from the eye where the fog begins.
    #[serde(default)]
    pub start: f32,
    /// Linear: metres from the eye where the fog is full.
    #[serde(default)]
    pub end: f32,
    /// Exponential styles: thickness per metre past `start` (about 3 / the distance
    /// where it reaches 95% for exponential, 1.7 / it for exponential squared).
    #[serde(default)]
    pub density: f32,
    /// Most fog (0–1): what the farthest surfaces and the sky take.
    #[serde(default = "one")]
    pub max: f32,
}

/// Fog lying low: densest at and below `top`, thinning upward.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HeightFog {
    /// Its colour; the distance fog's when absent.
    #[serde(default)]
    pub color: Option<Hex>,
    /// World height (metres) at and below which it is densest. Ground at cliff level n
    /// stands at 3n metres.
    pub top: f32,
    /// Metres above `top` over which its density falls to a third.
    pub falloff: f32,
    /// Thickness per metre of view where densest.
    pub density: f32,
    /// Most fog (0–1).
    #[serde(default = "one")]
    pub max: f32,
}

fn one() -> f32 {
    1.0
}

impl Fog {
    pub fn validate(&self) -> Result<(), String> {
        let range = |name: &str, value: f32, min: f32, max: f32| {
            if value.is_finite() && (min..=max).contains(&value) {
                Ok(())
            } else {
                Err(format!(
                    "fog.{name} must be within {min}–{max}, got {value}"
                ))
            }
        };
        if let Some(d) = &self.distance {
            range("distance.start", d.start, 0.0, 100_000.0)?;
            range("distance.max", d.max, 0.0, 1.0)?;
            match d.style {
                FogStyle::Linear => {
                    if !(d.end.is_finite() && d.end > d.start) {
                        return Err("fog.distance: linear fog must end after it starts".into());
                    }
                }
                FogStyle::Exponential | FogStyle::ExponentialSquared => {
                    range("distance.density", d.density, 0.0, 10.0)?;
                }
            }
        }
        if let Some(h) = &self.height {
            range("height.top", h.top, -1000.0, 1000.0)?;
            range("height.falloff", h.falloff, 0.1, 1000.0)?;
            range("height.density", h.density, 0.0, 10.0)?;
            range("height.max", h.max, 0.0, 1.0)?;
            if h.color.is_none() && self.distance.is_none() {
                return Err("fog.height needs a colour when there is no distance fog".into());
            }
        }
        Ok(())
    }
}
