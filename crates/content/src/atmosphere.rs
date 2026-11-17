//! Atmospheres (D118): how a place feels, apart from what it is made of (its biome).
//! `landscape/atmospheres/*.json`, id `atmosphere.<name>`, layered across packages like
//! other content. A biome names its default atmosphere; a map may choose another and
//! override its fog (`map::look`). The renderer reads the same documents
//! (`canopy_render::look`, which also checks the ranges when a look loads); this type gives
//! them their schema and the content check.
//!
//! An atmosphere holds the inputs of the one lighting model (docs/renderer.md, D182):
//! Unreal's directional sun in lux, its sky light, a fixed exposure and what follows the
//! tone curve, with bloom, the world fog and a default weather.

use crate::map::WeatherKind;
use serde::{Deserialize, Serialize};
use serde_with::skip_serializing_none;

/// An atmosphere: its light, bloom, fog and default weather.
#[skip_serializing_none]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AtmosphereFile {
    /// `atmosphere.<name>`.
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    /// The atmosphere it derives from (D124): this file holds only its differences,
    /// merged over the base's document (objects field by field, `null` removes).
    pub base: Option<String>,
    pub light: Light,
    /// Bloom of highlights (added before the exposure); none when absent.
    pub bloom: Option<Bloom>,
    /// Distance and height fog over the whole world; none when absent.
    pub fog: Option<Fog>,
    /// The weather of maps that set none.
    pub weather: Option<WeatherKind>,
}

/// Most atmospheres in a chain of `base`s.
const MAX_BASES: usize = 8;

/// The document of atmosphere `id` among `raw` (by id, as written) with the atmospheres
/// it derives from merged under it, without `base`.
pub fn resolve(
    raw: &std::collections::BTreeMap<String, serde_json::Value>,
    id: &str,
) -> Result<serde_json::Value, String> {
    let find = |id: &str| {
        raw.get(id)
            .cloned()
            .ok_or_else(|| format!("unknown atmosphere {id}"))
    };
    let mut chain = vec![find(id)?];
    while let Some(base) = chain
        .last_mut()
        .and_then(serde_json::Value::as_object_mut)
        .and_then(|o| o.remove("base"))
    {
        let base = base
            .as_str()
            .ok_or("base must be an atmosphere id")?
            .to_owned();
        if chain.len() > MAX_BASES {
            return Err(format!("more than {MAX_BASES} bases (a cycle?) at {base}"));
        }
        chain.push(find(&base)?);
    }
    let mut document = chain.pop().unwrap_or_default();
    while let Some(top) = chain.pop() {
        crate::package::layer::merge(&mut document, &top);
    }
    Ok(document)
}

/// The light of a place, as Unreal lights a scene: one directional sun in lux, one sky light
/// (an upper and a lower hemisphere), a fixed exposure; colours linear.
#[skip_serializing_none]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Light {
    /// Unit vector towards the sun, in the world's frame (y up).
    pub sun_direction: [f64; 3],
    /// The sun's linear colour (its light colour times its temperature's).
    pub sun_color: [f64; 3],
    /// Lux.
    pub sun_intensity: f64,
    /// The sky light's linear radiance as an upward face sees it.
    pub sky_color: [f64; 3],
    pub sky_intensity: f64,
    /// The lower hemisphere's linear radiance (Unreal's `LowerHemisphereColor`).
    pub lower_color: [f64; 3],
    /// The sky light as 9 spherical-harmonic coefficients (rgb each), before
    /// `skyIntensity`; absent, the sky is `skyColor` over `lowerColor`.
    pub sky_sh: Option<Vec<[f64; 3]>>,
    /// Scene light times this before the tone curve (Unreal's manual exposure).
    pub exposure: f64,
    /// The average brightness reflections are normalised by (Unreal's reflection captures' and
    /// sky light's, composited): reflections scale with a surface's indirect light over this.
    pub reflection_average: Option<f64>,
    /// Unreal's screen-space ambient occlusion, with its post-process settings.
    pub ambient_occlusion: Option<AmbientOcclusion>,
    /// The stationary sun's dynamic shadow distance, metres (140 when absent): inside it
    /// every surface takes the live shadow cascades, beyond it lightmapped ones their baked
    /// shadow.
    pub dynamic_shadow_distance: Option<f64>,
    /// The sun's live shadows as Unreal's two cascades, out to `dynamicShadowDistance`
    /// (2048 texels, exponent 3, transition 0.1 when absent).
    pub shadow_cascades: Option<ShadowCascades>,
    /// How ground out of sight is shown; absent, it shows as in sight.
    pub fog_of_war: Option<FogOfWar>,
    /// What follows the tone mapper: Unreal's FXAA, then a luma sharpen.
    pub finish: Option<Finish>,
    /// Metres over a giant's base above which it casts no shadow (D64; 30 when absent).
    pub shadow_ceiling: Option<f64>,
    /// Unreal's natural (cos⁴) vignette, 0–1 (none when absent).
    pub vignette: Option<f64>,
    /// A colour look-up table on the tone curve's display-encoded output, as Unreal's
    /// `ColorGradingLUT`; the identity when absent.
    pub lut: Option<GradeLut>,
}

/// Unreal's cascaded shadow maps for its directional light: two cascades, the split at
/// 1 / (1 + `exponent`) of the dynamic shadow distance.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ShadowCascades {
    /// Texels across each cascade's map (a power of two, 512 to 4096).
    pub resolution: u32,
    /// Unreal's `CascadeDistributionExponent`.
    pub exponent: f64,
    /// The share of the near cascade's length it crosses into the far one over
    /// (`CascadeTransitionFraction` x `r.Shadow.CSM.TransitionScale`).
    pub transition: f64,
}

/// The passes after the tone mapper: Unreal's FXAA (its console variant) on the display
/// colour, then a luma sharpen held back where neighbouring depths differ.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Finish {
    pub sharpen_intensity: f64,
    pub sharpen_clamp: f64,
    pub sharpen_relaxation: f64,
    /// Centimetres of depth between neighbours at which the sharpening is still whole.
    pub sharpen_depth_threshold: f64,
}

/// A fog of war on the scene's light: out of sight it becomes
/// saturate(0.8 x light + 0.1) x `color`, a quarter desaturated, before the tone mapper.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FogOfWar {
    pub color: [f64; 3],
    /// Metres between the 16 rings the sight's edge is blurred over.
    pub ring: f64,
    /// Metres one repeat of the edge's drifting noise covers.
    pub noise_tile: f64,
    /// The fog's strength multiplier and sum: the scene's own share
    /// is saturate(multiplier x the display-encoded sight + sum), so a sum above 0 lets the
    /// scene through everywhere.
    pub strength_multiplier: f64,
    pub strength_sum: f64,
}

/// Unreal's ambient occlusion settings (its post-process volume's names).
#[skip_serializing_none]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AmbientOcclusion {
    pub intensity: f64,
    pub radius: f64,
    pub power: f64,
    pub bias: f64,
    pub fade_distance: f64,
    pub fade_radius: f64,
    pub mip_blend: f64,
    pub mip_scale: f64,
    pub mip_threshold: f64,
    /// Unreal's quality, 0 to 100 (the volume's, capped by the player's setting): above 70
    /// three levels with six directions, else two with three at the picture's own level.
    /// 100 when absent.
    pub quality: Option<f64>,
}

/// A 16³ colour look-up table: `rgb` is 4096 `rrggbb` entries, red fastest, then green,
/// then blue; `intensity` 0–1 blends it over the identity.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GradeLut {
    pub intensity: f64,
    pub rgb: String,
}

/// Bloom of highlights over `threshold` (linear light), added before the exposure.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Bloom {
    pub strength: f64,
    pub threshold: f64,
    pub knee: f64,
    pub radius: f64,
}

/// Distance fog, height fog, either or both.
#[skip_serializing_none]
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Fog {
    pub distance: Option<DistanceFog>,
    pub height: Option<HeightFog>,
    /// How surfaces mix with it: `display` (display values, as Warcraft III, the
    /// default: a fogged dark place stays dark) or `linear` (in light, which lifts dark
    /// places).
    pub blend: Option<FogBlend>,
}

/// How surfaces mix with the fog.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum FogBlend {
    Linear,
    #[default]
    Display,
}

/// How distance fog thickens (Warcraft III's styles).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum FogStyle {
    /// From none at `start` to full at `end`.
    #[default]
    Linear,
    /// Thick near, a long tail: `1 − exp(−density · x)`.
    Exponential,
    /// Clear near, then a wall: `1 − exp(−(density · x)²)`.
    ExponentialSquared,
}

/// Where distance fog counts from.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum FogOrigin {
    /// The eye, as Warcraft III does: zooming out fogs more of the view.
    Eye,
    /// The camera's focus (the default): distances count past the eye's distance to
    /// what it looks at, so the view fogs the same at every zoom.
    #[default]
    Focus,
}

/// Fog by distance from the eye.
#[skip_serializing_none]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DistanceFog {
    /// Linear when absent.
    pub style: Option<FogStyle>,
    /// `focus` when absent.
    pub from: Option<FogOrigin>,
    /// `#rrggbb`.
    pub color: String,
    /// Metres from the eye where it begins (0 when absent).
    pub start: Option<f64>,
    /// Linear: metres from the eye where it is full.
    pub end: Option<f64>,
    /// Exponential styles: thickness per metre past `start` (about 3 / the distance of
    /// 95% fog for exponential, 1.7 / it for exponential squared).
    pub density: Option<f64>,
    /// Most fog, 0–1 (1 when absent): what the farthest ground and the sky take.
    pub max: Option<f64>,
}

/// Fog lying low: densest at and below `top`, thinning upward.
#[skip_serializing_none]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HeightFog {
    /// `#rrggbb`; the distance fog's colour when absent.
    pub color: Option<String>,
    /// World height (metres) at and below which it is densest; cliff level n stands at
    /// 3n metres.
    pub top: f64,
    /// Metres above `top` over which its density falls to a third.
    pub falloff: f64,
    /// Thickness per metre of view where densest.
    pub density: f64,
    /// Most fog, 0–1 (1 when absent).
    pub max: Option<f64>,
}

/// Whether `text` is `#rrggbb`.
pub fn is_hex_color(text: &str) -> bool {
    text.strip_prefix('#')
        .is_some_and(|h| h.len() == 6 && h.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// Collected problems: (location, message).
#[derive(Debug, Default)]
pub(crate) struct Check {
    pub problems: Vec<(String, String)>,
}

impl Check {
    pub fn color(&mut self, at: &str, color: Option<&str>) {
        if let Some(c) = color.filter(|c| !is_hex_color(c)) {
            self.problems
                .push((at.to_string(), format!("{c:?} is not #rrggbb")));
        }
    }

    pub fn range(&mut self, at: &str, value: Option<f64>, min: f64, max: f64) {
        if let Some(v) = value.filter(|v| !(v.is_finite() && (min..=max).contains(v))) {
            self.problems.push((
                at.to_string(),
                format!("must be within {min}–{max}, got {v}"),
            ));
        }
    }
}

impl Check {
    /// A linear colour: finite components within 0–`max`.
    pub fn linear(&mut self, at: &str, color: [f64; 3], max: f64) {
        if color
            .iter()
            .any(|v| !(v.is_finite() && (0.0..=max).contains(v)))
        {
            self.problems
                .push((at.to_string(), format!("components must be within 0–{max}")));
        }
    }
}

impl AtmosphereFile {
    /// What the types cannot say: the light's ranges, the fog's colours, ranges and shape.
    pub fn problems(&self) -> Vec<(String, String)> {
        let mut c = Check::default();
        let l = &self.light;
        let length = l.sun_direction.iter().map(|v| v * v).sum::<f64>().sqrt();
        if !(length.is_finite() && length > 1e-3) {
            c.problems.push((
                "light.sunDirection".into(),
                "must point somewhere (not zero)".into(),
            ));
        }
        c.linear("light.sunColor", l.sun_color, 64.0);
        c.linear("light.skyColor", l.sky_color, 64.0);
        c.linear("light.lowerColor", l.lower_color, 64.0);
        c.range("light.sunIntensity", Some(l.sun_intensity), 0.0, 200_000.0);
        c.range("light.skyIntensity", Some(l.sky_intensity), 0.0, 100_000.0);
        c.range("light.exposure", Some(l.exposure), 1e-6, 1000.0);
        if let Some(sh) = &l.sky_sh
            && sh.len() != 9
        {
            c.problems.push((
                "light.skySh".into(),
                format!("needs 9 coefficients, has {}", sh.len()),
            ));
        }
        c.range("light.reflectionAverage", l.reflection_average, 0.0, 1000.0);
        if let Some(o) = &l.ambient_occlusion {
            let at = |field: &str| format!("light.ambientOcclusion.{field}");
            c.range(&at("intensity"), Some(o.intensity), 0.0, 1.0);
            c.range(&at("radius"), Some(o.radius), 0.1, 500.0);
            c.range(&at("power"), Some(o.power), 0.1, 8.0);
            c.range(&at("bias"), Some(o.bias), 0.0, 10.0);
            c.range(&at("fadeDistance"), Some(o.fade_distance), 0.0, 100_000.0);
            c.range(&at("fadeRadius"), Some(o.fade_radius), 0.0, 100_000.0);
            c.range(&at("mipBlend"), Some(o.mip_blend), 0.0, 1.0);
            c.range(&at("mipScale"), Some(o.mip_scale), 0.5, 4.0);
            c.range(&at("mipThreshold"), Some(o.mip_threshold), 0.0, 0.1);
            c.range(&at("quality"), o.quality, 0.0, 100.0);
        }
        c.range(
            "light.dynamicShadowDistance",
            l.dynamic_shadow_distance,
            10.0,
            2000.0,
        );
        if let Some(s) = &l.shadow_cascades {
            if !(s.resolution.is_power_of_two() && (512..=4096).contains(&s.resolution)) {
                c.problems.push((
                    "light.shadowCascades.resolution".into(),
                    "must be a power of two in 512–4096".into(),
                ));
            }
            c.range("light.shadowCascades.exponent", Some(s.exponent), 1.0, 8.0);
            c.range(
                "light.shadowCascades.transition",
                Some(s.transition),
                0.0,
                0.5,
            );
        }
        if let Some(f) = &l.fog_of_war {
            let at = |field: &str| format!("light.fogOfWar.{field}");
            c.linear(&at("color"), f.color, 4.0);
            c.range(&at("ring"), Some(f.ring), 0.0, 10.0);
            c.range(&at("noiseTile"), Some(f.noise_tile), 0.01, 1000.0);
            c.range(
                &at("strengthMultiplier"),
                Some(f.strength_multiplier),
                0.0,
                10.0,
            );
            c.range(&at("strengthSum"), Some(f.strength_sum), -1.0, 1.0);
        }
        if let Some(f) = &l.finish {
            let at = |field: &str| format!("light.finish.{field}");
            c.range(
                &at("sharpenIntensity"),
                Some(f.sharpen_intensity),
                0.0,
                10.0,
            );
            c.range(&at("sharpenClamp"), Some(f.sharpen_clamp), 0.0, 1.0);
            c.range(
                &at("sharpenRelaxation"),
                Some(f.sharpen_relaxation),
                0.0,
                1.0,
            );
            c.range(
                &at("sharpenDepthThreshold"),
                Some(f.sharpen_depth_threshold),
                0.0,
                1000.0,
            );
        }
        c.range("light.shadowCeiling", l.shadow_ceiling, 5.0, 500.0);
        c.range("light.vignette", l.vignette, 0.0, 1.0);
        if let Some(lut) = &l.lut {
            c.range("light.lut.intensity", Some(lut.intensity), 0.0, 1.0);
            let hex = lut.rgb.bytes().all(|b| b.is_ascii_hexdigit());
            if lut.rgb.len() != 4096 * 6 || !hex {
                c.problems
                    .push(("light.lut.rgb".into(), "must be 4096 rrggbb entries".into()));
            }
        }
        if let Some(b) = &self.bloom {
            c.range("bloom.strength", Some(b.strength), 0.0, 8.0);
            c.range("bloom.threshold", Some(b.threshold), 0.0, 8.0);
            c.range("bloom.knee", Some(b.knee), 0.0, 2.0);
            c.range("bloom.radius", Some(b.radius), 0.0, 8.0);
        }
        if let Some(f) = &self.fog {
            if let Some(d) = &f.distance {
                c.color("fog.distance.color", Some(&d.color));
                c.range("fog.distance.max", d.max, 0.0, 1.0);
                if d.style.unwrap_or_default() == FogStyle::Linear
                    && d.end.is_none_or(|end| end <= d.start.unwrap_or(0.0))
                {
                    c.problems.push((
                        "fog.distance.end".into(),
                        "linear fog must end after it starts".into(),
                    ));
                }
            }
            if let Some(h) = &f.height {
                c.color("fog.height.color", h.color.as_deref());
                c.range("fog.height.falloff", Some(h.falloff), 0.1, 1000.0);
                c.range("fog.height.max", h.max, 0.0, 1.0);
                if h.color.is_none() && f.distance.is_none() {
                    c.problems.push((
                        "fog.height.color".into(),
                        "height fog needs a colour when there is no distance fog".into(),
                    ));
                }
            }
        }
        c.problems
    }
}
