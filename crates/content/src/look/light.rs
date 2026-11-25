//! An atmosphere's light (docs/renderer.md, the lighting model, D182): the sun, the sky
//! light, the exposure and what follows the tone curve, bloom and the ambient occlusion's
//! settings, as authored; the renderer resolves them into what its shaders take.

use glam::Vec3;
use serde::Deserialize;

/// An atmosphere's light (docs/renderer.md, the lighting model, D182): one directional
/// light, one sky light, a fixed exposure; their units as Unreal takes them (lux for the sun,
/// radiance for the sky), colours linear.
#[derive(Debug, Clone, PartialEq, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Light {
    /// Unit vector towards the sun, in the world's frame.
    pub sun_direction: [f32; 3],
    /// The sun's linear colour (its light colour times its temperature's).
    pub sun_color: [f32; 3],
    /// The sun's illuminance (Unreal's directional `Intensity`, lux).
    pub sun_intensity: f32,
    /// The sky light's linear radiance (its upper hemisphere, as an upward face sees it).
    pub sky_color: [f32; 3],
    pub sky_intensity: f32,
    /// The lower hemisphere's linear radiance (Unreal's `LowerHemisphereColor`).
    pub lower_color: [f32; 3],
    /// The sky light's radiance as 9 spherical-harmonic coefficients in the world's frame
    /// (lighting.wgsl `environment_irradiance`), before `sky_intensity`; without them the
    /// sky is the upper colour over the lower.
    #[serde(default)]
    pub sky_sh: Option<[[f32; 3]; 9]>,
    /// Scene-referred light times this before the tone curve (Unreal's exposure).
    pub exposure: f32,
    /// The average brightness Unreal's reflection environment normalises reflections by (its
    /// reflection captures' and sky light's, composited): reflections are scaled by a
    /// surface's indirect irradiance over this, so they dim where little light arrives.
    /// None: reflections as they are.
    #[serde(default)]
    pub reflection_average: Option<f32>,
    /// Unreal's screen-space ambient occlusion with its post-process settings; none without.
    #[serde(default)]
    pub ambient_occlusion: Option<AmbientOcclusion>,
    /// The stationary sun's dynamic shadow distance, metres (Unreal's
    /// `DynamicShadowDistanceStationaryLight`): inside it every surface takes the live shadow
    /// cascades, as Unreal's shade the whole scene there; beyond it lightmapped surfaces
    /// take their baked shadow, faded in over the last tenth.
    #[serde(default = "default_shadow_distance")]
    pub dynamic_shadow_distance: f32,
    /// The sun's live shadows as Unreal's cascades, out to `dynamic_shadow_distance`.
    #[serde(default)]
    pub shadow_cascades: Cascades,
    /// How ground out of sight is shown; none: as in sight.
    #[serde(default)]
    pub fog_of_war: Option<FogOfWarLook>,
    /// What follows the tone mapper: Unreal's FXAA, then a luma sharpen; none: the tone
    /// mapper's picture as it is.
    #[serde(default)]
    pub finish: Option<FinishLook>,
    /// Metres over its base above which a giant (scenery with the `canopy` capability)
    /// casts no shadow (D64): its crown or cap above stays in view but leaves the playable
    /// ground in the map's own light; its stalk or bole below keeps its long shadow.
    #[serde(default = "default_shadow_ceiling")]
    pub shadow_ceiling: f32,
    /// Unreal's natural (cos⁴) vignette, 0–1.
    #[serde(default)]
    pub vignette: f32,
    /// A 16³ look-up table blended over the identity on the tone curve's display-encoded
    /// output, as Unreal's `ColorGradingLUT`.
    #[serde(default)]
    pub lut: Option<GradeLut>,
}

/// The dynamic shadow distance of an atmosphere that sets none, metres.
pub const DEFAULT_SHADOW_DISTANCE: f32 = 140.0;
/// The giants' shadow ceiling of an atmosphere that sets none, metres (D64).
pub const DEFAULT_SHADOW_CEILING: f32 = 30.0;

fn default_shadow_distance() -> f32 {
    DEFAULT_SHADOW_DISTANCE
}

fn default_shadow_ceiling() -> f32 {
    DEFAULT_SHADOW_CEILING
}

impl Light {
    /// What makes the light unreadable: values out of their ranges.
    pub fn check(&self) -> Result<(), String> {
        let range = |name: &str, value: f32, min: f32, max: f32| {
            if value.is_finite() && (min..=max).contains(&value) {
                Ok(())
            } else {
                Err(format!(
                    "light.{name} must be within {min}–{max}, got {value}"
                ))
            }
        };
        let colour =
            |name: &str, c: [f32; 3]| c.iter().try_for_each(|&v| range(name, v, 0.0, 64.0));
        if Vec3::from_array(self.sun_direction).length() <= 1e-3 {
            return Err("light.sunDirection must point somewhere".into());
        }
        colour("sunColor", self.sun_color)?;
        colour("skyColor", self.sky_color)?;
        colour("lowerColor", self.lower_color)?;
        range("sunIntensity", self.sun_intensity, 0.0, 200_000.0)?;
        range("skyIntensity", self.sky_intensity, 0.0, 100_000.0)?;
        range("exposure", self.exposure, 1e-6, 1000.0)?;
        range(
            "dynamicShadowDistance",
            self.dynamic_shadow_distance,
            10.0,
            2000.0,
        )?;
        let c = &self.shadow_cascades;
        if !(c.resolution.is_power_of_two() && (512..=4096).contains(&c.resolution)) {
            return Err(
                "light.shadowCascades.resolution must be a power of two in 512–4096".into(),
            );
        }
        range("shadowCascades.exponent", c.exponent, 1.0, 8.0)?;
        range("shadowCascades.transition", c.transition, 0.0, 0.5)?;
        range("shadowCeiling", self.shadow_ceiling, 5.0, 500.0)?;
        range("vignette", self.vignette, 0.0, 1.0)?;
        if let Some(o) = &self.ambient_occlusion {
            range("ambientOcclusion.quality", o.quality, 0.0, 100.0)?;
            range("ambientOcclusion.intensity", o.intensity, 0.0, 1.0)?;
        }
        if let Some(lut) = &self.lut
            && lut.rgb.len() != GradeLut::SIZE.pow(3) * 6
        {
            return Err("light.lut.rgb must hold 4096 rrggbb entries".into());
        }
        Ok(())
    }
}

/// Unreal's cascaded shadow maps for its directional light (the renderer's `shadow::cascades`): two
/// cascades, the split at 1 / (1 + `exponent`) of the dynamic shadow distance.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Cascades {
    /// Texels across each cascade's map.
    pub resolution: u32,
    /// Unreal's `CascadeDistributionExponent`.
    pub exponent: f32,
    /// The share of the near cascade's length it crosses into the far one over.
    pub transition: f32,
}

impl Default for Cascades {
    /// Unreal's defaults for a stationary sun (its exponent and transition), at 2048 texels.
    fn default() -> Self {
        Self {
            resolution: 2048,
            exponent: 3.0,
            transition: 0.1,
        }
    }
}

/// The passes after the tone mapper (`shaders/finish.wgsl`): Unreal's FXAA on the display
/// colour, then a luma sharpen.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FinishLook {
    pub sharpen_intensity: f32,
    pub sharpen_clamp: f32,
    pub sharpen_relaxation: f32,
    /// Centimetres of depth between neighbours at which the sharpening is still whole.
    pub sharpen_depth_threshold: f32,
}

/// The fog of war (a post-process material before the tone mapper): out of sight the scene's
/// light becomes saturate(0.8 x light + 0.1) x `color`, a quarter desaturated.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FogOfWarLook {
    pub color: [f32; 3],
    /// Metres between the 16 rings the sight's edge is blurred over.
    pub ring: f32,
    /// Metres one repeat of the edge's drifting noise covers.
    pub noise_tile: f32,
    /// The fog's strength multiplier and sum: the scene's own share
    /// is saturate(multiplier x the display-encoded sight + sum).
    pub strength_multiplier: f32,
    pub strength_sum: f32,
}

/// Bloom of highlights over `threshold` (linear light), added before the exposure. An
/// atmosphere without `bloom` has none.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Bloom {
    pub strength: f32,
    pub threshold: f32,
    pub knee: f32,
    pub radius: f32,
}

impl Bloom {
    /// No bloom.
    pub const OFF: Self = Self {
        strength: 0.0,
        threshold: 1.0,
        knee: 0.1,
        radius: 1.0,
    };
}

#[derive(Debug, Clone, PartialEq, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GradeLut {
    pub intensity: f32,
    /// 4096 `rrggbb` entries, red fastest.
    pub rgb: String,
}

impl GradeLut {
    const SIZE: usize = 16;

    /// The table at `c` (0–1 each), trilinear.
    pub fn sample(&self, c: Vec3) -> Vec3 {
        let n = Self::SIZE;
        let bytes = self.rgb.as_bytes();
        let at = |r: usize, g: usize, b: usize| {
            let i = ((b * n + g) * n + r) * 6;
            let ch = |k: usize| {
                std::str::from_utf8(bytes.get(i + k..i + k + 2).unwrap_or(b"00"))
                    .ok()
                    .and_then(|h| u8::from_str_radix(h, 16).ok())
                    .unwrap_or(0) as f32
                    / 255.0
            };
            Vec3::new(ch(0), ch(2), ch(4))
        };
        let p = c.clamp(Vec3::ZERO, Vec3::ONE) * (n - 1) as f32;
        let i = p.floor().min(Vec3::splat((n - 2) as f32));
        let f = p - i;
        let (r, g, b) = (i.x as usize, i.y as usize, i.z as usize);
        let mut out = Vec3::ZERO;
        for (db, wb) in [(0, 1.0 - f.z), (1, f.z)] {
            for (dg, wg) in [(0, 1.0 - f.y), (1, f.y)] {
                for (dr, wr) in [(0, 1.0 - f.x), (1, f.x)] {
                    out += at(r + dr, g + dg, b + db) * (wr * wg * wb);
                }
            }
        }
        out
    }
}

/// Unreal's ambient occlusion settings (its post-process volume's), as the occlusion passes
/// take them. Its quality picks the levels and the sample set: above 70 three levels (quarter,
/// half, the picture's own), else two; above 75 six directions at the picture's own level,
/// else three (the lower levels always take six).
#[derive(Debug, Clone, Copy, PartialEq, serde::Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AmbientOcclusion {
    pub intensity: f32,
    /// Its radius, in the 400ths of the depth Unreal counts it in.
    pub radius: f32,
    pub power: f32,
    pub bias: f32,
    /// Centimetres.
    pub fade_distance: f32,
    pub fade_radius: f32,
    pub mip_blend: f32,
    pub mip_scale: f32,
    pub mip_threshold: f32,
    /// Unreal's quality, 0 to 100 (the volume's; the player's setting caps it). 100 when
    /// absent.
    #[serde(default = "full_quality")]
    pub quality: f32,
}

fn full_quality() -> f32 {
    100.0
}
