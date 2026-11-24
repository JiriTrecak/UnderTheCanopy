//! The environment the renderer lights a world with, resolved from its look
//! (`canopy_content::look`: a biome under an atmosphere): the values the shaders light with
//! ([`Lighting`]), the colour grade's volume and the weather's motes.
//!
//! There is one lighting model (docs/renderer.md, the lighting model, D182): Unreal's
//! default lit shading under one directional sun in lux and one sky light, a fixed exposure
//! and the AgX tone curve. An atmosphere's light holds its inputs as authored; nothing here
//! derives them from an hour or a palette. The sky light's harmonics alone are derived, from
//! its upper and lower colours, when the atmosphere gives none.

use canopy_content::look::{BiomeConfig, Cascades, FinishLook, FogOfWarLook, GradeLut, Light};
use glam::Vec3;

/// A map's weather motes ([`crate::motes`]): how many of each are drawn.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Motes {
    /// Snowflakes falling round the view (a map's snow).
    pub snow: u32,
    /// Raindrops streaking down round the view (a map's rain).
    pub rain: u32,
    /// Fireflies drifting low over the ground round the view (an enchanted forest).
    pub fireflies: u32,
}

/// A map's weather (`landscape.environment.weather`): what drifts through the air. It never
/// changes the light.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Weather {
    #[default]
    Clear,
    Rain,
    Snow,
    /// Fireflies drifting low over the ground (D92).
    EnchantedForest,
}

impl Weather {
    /// The motes this weather draws.
    pub fn motes(self) -> Motes {
        match self {
            Weather::Clear => Motes::default(),
            Weather::Snow => Motes {
                snow: 9000,
                ..Motes::default()
            },
            Weather::Rain => Motes {
                rain: 12000,
                ..Motes::default()
            },
            Weather::EnchantedForest => Motes {
                fireflies: 280,
                ..Motes::default()
            },
        }
    }
}

// --- Resolved values -----------------------------------------------------------------

/// What the shaders light with: an atmosphere's [`Light`] as the passes take it.
#[derive(Debug, Clone, PartialEq)]
pub struct Lighting {
    /// Unit vector towards the sun.
    pub sun_direction: Vec3,
    /// Linear irradiance of the sun (colour × intensity, lux).
    pub sun: Vec3,
    /// The sun's colour and intensity separately (`sun = sun_color · sun_intensity`).
    pub sun_color: Vec3,
    pub sun_intensity: f32,
    /// The sky light's upper and lower hemispheres' radiance, times its intensity.
    pub sky: Vec3,
    pub lower: Vec3,
    /// Background colour behind the world (linear, may exceed 1): the sky's.
    pub background: Vec3,
    /// The sky light's radiance as spherical harmonics (y up), times its intensity.
    pub environment: [Vec3; 9],
    /// The average brightness reflections are normalised by ([`Light::reflection_average`]);
    /// 0: none.
    pub reflection_average: f32,
    /// Unreal's screen-space ambient occlusion ([`Light::ambient_occlusion`]).
    pub occlusion: Option<crate::occlusion::Settings>,
    /// Metres over a giant's base above which it casts no shadow
    /// ([`Light::shadow_ceiling`]).
    pub shadow_ceiling: f32,
    /// Scene light times this before the tone curve.
    pub exposure: f32,
    /// The stationary sun's dynamic shadow distance, metres: the cascades' reach.
    pub dynamic_shadow_distance: f32,
    /// Unreal's shadow cascades for the sun.
    pub cascades: Cascades,
    /// The fog of war's look; none: ground out of sight is shown as in sight.
    pub fog_of_war: Option<FogOfWarLook>,
    /// The passes after the tone mapper; none without.
    pub finish: Option<FinishLook>,
    /// Unreal's natural vignette, 0–1.
    pub vignette: f32,
    /// The world fog (none unless the atmosphere or the map sets one).
    pub fog: crate::world_fog::WorldFog,
}

/// Hours wrapped to 0–24.
pub fn wrap_hour(hour: f32) -> f32 {
    if hour.is_finite() {
        hour.rem_euclid(24.0)
    } else {
        0.0
    }
}

impl Lighting {
    /// A look's light.
    pub fn resolve(biome: &BiomeConfig) -> Self {
        Self::of(&biome.light, biome.fog.as_ref())
    }

    /// The sun and the sky light as Unreal takes them, under `fog`.
    pub fn of(u: &Light, fog: Option<&canopy_content::look::Fog>) -> Self {
        let color = Vec3::from_array(u.sun_color);
        let sky = Vec3::from_array(u.sky_color) * u.sky_intensity;
        let lower = Vec3::from_array(u.lower_color) * u.sky_intensity;
        // The sky light as the environment's harmonics: its light and its reflections.
        let environment = match u.sky_sh {
            Some(sh) => sh.map(|c| Vec3::from_array(c) * u.sky_intensity),
            None => sky_harmonics(sky, lower),
        };
        Self {
            sun_direction: Vec3::from_array(u.sun_direction).normalize_or(Vec3::Y),
            sun: color * u.sun_intensity,
            sun_color: color,
            sun_intensity: u.sun_intensity,
            sky,
            lower,
            background: sky,
            environment,
            reflection_average: u.reflection_average.unwrap_or(0.0).max(0.0),
            occlusion: u.ambient_occlusion,
            shadow_ceiling: u.shadow_ceiling,
            exposure: u.exposure.max(1e-6),
            dynamic_shadow_distance: u.dynamic_shadow_distance.max(1.0),
            cascades: u.shadow_cascades,
            fog_of_war: u.fog_of_war,
            finish: u.finish,
            vignette: u.vignette,
            fog: crate::world_fog::WorldFog::of(fog),
        }
    }
}

/// A sky of radiance `up` over a ground of radiance `down` as order-2 spherical harmonics
/// (y up): the constant and the up-down terms.
pub fn sky_harmonics(up: Vec3, down: Vec3) -> [Vec3; 9] {
    let mut e = [Vec3::ZERO; 9];
    e[0] = (up + down) * 0.5 * (4.0 * std::f32::consts::PI).sqrt();
    e[1] = (up - down) * 0.5 * 0.488_603 * 2.0 * std::f32::consts::PI;
    e
}

// --- Colour grade --------------------------------------------------------------------

/// Edge length of the baked grade volume.
pub const GRADE_SIZE: u32 = 32;

/// Bakes the light's look-up table (the identity without one) into a [`GRADE_SIZE`]³ RGBA8
/// volume (red fastest): the post pass looks it up with the tone curve's display-encoded
/// colour.
pub fn bake_grade(lut: Option<&GradeLut>) -> Vec<u8> {
    let n = GRADE_SIZE;
    let mut out = Vec::with_capacity((n * n * n * 4) as usize);
    for b in 0..n {
        for g in 0..n {
            for r in 0..n {
                let c = Vec3::new(r as f32, g as f32, b as f32) / (n - 1) as f32;
                let c = match lut {
                    Some(lut) => c.lerp(lut.sample(c), lut.intensity),
                    None => c,
                }
                .clamp(Vec3::ZERO, Vec3::ONE);
                out.extend(c.to_array().map(|v| (v * 255.0).round() as u8));
                out.push(255);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn light() -> Light {
        serde_json::from_str(
            r#"{"sunDirection": [0.6, 0.5, -0.2], "sunColor": [1, 0.8, 0.6],
                "sunIntensity": 10, "skyColor": [0.3, 0.4, 0.7], "skyIntensity": 1,
                "lowerColor": [0.2, 0.15, 0.1], "exposure": 1}"#,
        )
        .unwrap()
    }

    #[test]
    fn the_sky_light_is_its_upper_colour_over_its_lower() {
        let lit = Lighting::of(&light(), None);
        let e = lit.environment;
        // Radiance along +y and −y from the constant and the up-down terms.
        let along = |y: f32| e[0] * 0.282_095 + e[1] * 0.488_603 * y;
        let up = along(1.0) / (2.0 * std::f32::consts::PI);
        assert!((along(1.0) - along(-1.0)).dot(Vec3::ONE) > 0.0);
        assert!(up.x > 0.0 && lit.sky.distance(lit.background) < 1e-6);
        assert!(lit.sun.distance(Vec3::new(10.0, 8.0, 6.0)) < 1e-4);
    }

    #[test]
    fn a_grade_without_a_table_is_the_identity() {
        let volume = bake_grade(None);
        assert_eq!(volume.len(), (GRADE_SIZE.pow(3) * 4) as usize);
        for (i, texel) in volume.chunks_exact(4).enumerate() {
            let i = i as u32;
            let expect =
                [i % 32, (i / 32) % 32, i / 1024].map(|v| (v as f32 / 31.0 * 255.0).round() as u8);
            assert_eq!(&texel[..3], &expect);
        }
    }
}
