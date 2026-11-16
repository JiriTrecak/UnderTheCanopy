//! Single lighting and post terms switched off, to measure what each adds to a picture
//! (D121): `canopy shot --without <term,…>`. Captures only: play never switches a term
//! off. Most terms are switched off in the [`Environment`] a shot renders with; the few
//! the frame uniform cannot zero alone are shader switches ([`Term::apply`]'s result,
//! `counts.y` of the frame uniform).

use crate::{Environment, environment::bake_grade};
use glam::Vec3;

/// Shader switch: no environment reflections.
pub const NO_REFLECTIONS: u32 = 1;
/// Shader switch: no environment irradiance (the reflections stay).
pub const NO_ENVIRONMENT: u32 = 2;
/// Shader switch: no frame shade.
pub const NO_FRAME_SHADE: u32 = 4;
/// Shader switch: no point lights (scenery, spells, effects, marks).
pub const NO_POINT_LIGHTS: u32 = 8;
/// Switch: no water: neither its surface nor anything seen through it (what the water
/// costs, D171).
pub const NO_WATER: u32 = 16;
/// Shader switch (the Unreal model): no specular at all, neither the sun's highlights nor
/// reflections: diffuse light only, as Unreal renders its reflection captures.
pub const NO_SPECULAR: u32 = 32;
/// Shader switch (the Unreal model): no screen-space ambient occlusion.
pub const NO_OCCLUSION: u32 = 64;
/// Shader switch (the Unreal model): the screen-space ambient occlusion itself as the
/// picture (a measuring view, not a term switched off).
pub const SHOW_OCCLUSION: u32 = 128;
/// The sun's baked shadows give way to the live shadow map (`Surface.static_shadow`).
pub const NO_BAKED_SHADOW: u32 = 256;

/// A term of the light and the finish.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Term {
    /// The sun's direct light.
    Sun,
    /// The flat ambient.
    Ambient,
    /// The sky's hemisphere fill.
    Hemisphere,
    /// The environment's irradiance on surfaces.
    Environment,
    /// The environment's reflections.
    Reflections,
    /// Every specular term under the Unreal model (highlights and reflections).
    Specular,
    /// The screen-space ambient occlusion under the Unreal model.
    Occlusion,
    /// Not a term: shows the screen-space ambient occlusion in place of the lit surfaces.
    ShowOcclusion,
    /// The sun's baked shadows on lightmapped surfaces: without them the live shadow map
    /// shades those too (as Unreal does inside a stationary light's dynamic shadow distance).
    BakedShadow,
    /// The terrain's ambient probe (flat white without it).
    GroundProbe,
    /// The canopy's dappled shade.
    Canopy,
    /// The canopy shade's share on the sky's light.
    CanopySky,
    /// The canopy's moving cloud shadow on the sun.
    CloudShadow,
    /// The canyons' shade on the ambient light.
    CanyonShade,
    /// Scenery, spell, effect and mark lights.
    PointLights,
    /// The atmosphere's unit light.
    UnitLight,
    /// The map frame's painted shade.
    FrameShade,
    /// The distance haze over the surroundings.
    Haze,
    /// The volumetric haze and light shafts.
    Shafts,
    /// Distance and height fog.
    Fog,
    /// Dust, leaves, snow, rain and fireflies.
    Motes,
    Bloom,
    /// The highlight shoulder (values clip at 1 without it).
    Shoulder,
    Contrast,
    Saturation,
    /// Split toning.
    Split,
    Vignette,
    /// Screen-space contact shading.
    Contact,
    /// Rime on scenery.
    Frost,
    /// The water's surface and everything seen through it.
    Water,
}

/// Every term by its name in `--without`.
pub const TERMS: &[(&str, Term)] = &[
    ("sun", Term::Sun),
    ("ambient", Term::Ambient),
    ("hemisphere", Term::Hemisphere),
    ("environment", Term::Environment),
    ("reflections", Term::Reflections),
    ("specular", Term::Specular),
    ("occlusion", Term::Occlusion),
    ("all-but-occlusion", Term::ShowOcclusion),
    ("baked-shadow", Term::BakedShadow),
    ("probe", Term::GroundProbe),
    ("canopy", Term::Canopy),
    ("canopy-sky", Term::CanopySky),
    ("cloud-shadow", Term::CloudShadow),
    ("canyon-shade", Term::CanyonShade),
    ("point-lights", Term::PointLights),
    ("unit-light", Term::UnitLight),
    ("frame-shade", Term::FrameShade),
    ("haze", Term::Haze),
    ("shafts", Term::Shafts),
    ("fog", Term::Fog),
    ("motes", Term::Motes),
    ("bloom", Term::Bloom),
    ("shoulder", Term::Shoulder),
    ("contrast", Term::Contrast),
    ("saturation", Term::Saturation),
    ("split", Term::Split),
    ("vignette", Term::Vignette),
    ("contact", Term::Contact),
    ("frost", Term::Frost),
    ("water", Term::Water),
];

/// The terms of a comma-separated list of names.
pub fn parse(list: &str) -> Result<Vec<Term>, String> {
    list.split(',')
        .filter(|n| !n.trim().is_empty())
        .map(|name| {
            TERMS
                .iter()
                .find(|(n, _)| *n == name.trim())
                .map(|(_, t)| *t)
                .ok_or_else(|| {
                    let names: Vec<&str> = TERMS.iter().map(|(n, _)| *n).collect();
                    format!("unknown term {name:?} (one of {})", names.join(", "))
                })
        })
        .collect()
}

impl Term {
    /// Switches this term off in `environment`; returns the shader switches it needs
    /// besides.
    pub fn apply(self, environment: &mut Environment) -> u32 {
        let l = &mut environment.lighting;
        let mut regrade = false;
        match self {
            Term::Sun => l.sun = Vec3::ZERO,
            Term::Ambient => l.ambient = Vec3::ZERO,
            Term::Hemisphere => l.sky = Vec3::ZERO,
            Term::Environment => return NO_ENVIRONMENT,
            Term::Reflections => return NO_REFLECTIONS,
            Term::Specular => return NO_SPECULAR,
            Term::Occlusion => return NO_OCCLUSION,
            Term::ShowOcclusion => return SHOW_OCCLUSION,
            Term::BakedShadow => return NO_BAKED_SHADOW,
            Term::GroundProbe => l.ground_probe = [Vec3::ONE; 3],
            Term::Canopy => l.canopy.strength = 0.0,
            Term::CanopySky => l.canopy.sky_shade = 0.0,
            Term::CloudShadow => l.canopy.cloud_shadow = 0.0,
            Term::CanyonShade => l.canyon_shade = 0.0,
            Term::PointLights => return NO_POINT_LIGHTS,
            Term::UnitLight => l.units = None,
            Term::FrameShade => return NO_FRAME_SHADE,
            Term::Haze => environment.haze.1 = [1e6, 2e6],
            Term::Shafts => environment.post.atmosphere.enabled = false,
            Term::Fog => l.fog = Default::default(),
            Term::Motes => environment.motes = None,
            Term::Bloom => environment.post.bloom.strength = 0.0,
            Term::Shoulder => l.grade.highlight_shoulder = 0.0,
            Term::Contrast => {
                l.grade.contrast = 1.0;
                regrade = true;
            }
            Term::Saturation => {
                l.grade.saturation = 1.0;
                regrade = true;
            }
            Term::Split => {
                l.grade.split_strength = 0.0;
                regrade = true;
            }
            Term::Vignette => l.grade.vignette = 0.0,
            Term::Contact => environment.post.contact.strength = 0.0,
            Term::Frost => l.frost = 0.0,
            Term::Water => return NO_WATER,
        }
        if regrade {
            environment.grade = bake_grade(&environment.lighting.grade);
        }
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_term_parses_by_its_name() {
        let names: Vec<&str> = TERMS.iter().map(|(n, _)| *n).collect();
        let terms = parse(&names.join(",")).unwrap();
        assert_eq!(terms.len(), TERMS.len());
        assert!(parse("sun,moon").is_err());
    }
}
