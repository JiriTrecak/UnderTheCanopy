//! Single lighting and post terms switched off, to measure what each adds to a picture
//! (D121): `canopy shot --without <term,…>`. Captures only: play never switches a term
//! off. Most terms are switched off in the [`Environment`] a shot renders with; the few
//! the frame uniform cannot zero alone are shader switches ([`Term::apply`]'s result,
//! `counts.y` of the frame uniform; the shaders read them as `AUDIT_*`, `crate::shader`).

use crate::Environment;
use glam::Vec3;

/// Shader switch: no sky reflections.
pub const NO_REFLECTIONS: u32 = 1;
/// Shader switch: no sky light on surfaces (the reflections stay).
pub const NO_ENVIRONMENT: u32 = 2;
/// Shader switch: no point lights (scenery, spells, effects, marks).
pub const NO_POINT_LIGHTS: u32 = 4;
/// Switch: no water: the scene is drawn as if dry, in one forward pass (what the water
/// costs).
pub const NO_WATER: u32 = 8;
/// Shader switch: no specular at all, neither the sun's highlights nor reflections: diffuse
/// light only, as Unreal renders its reflection captures.
pub const NO_SPECULAR: u32 = 16;
/// Shader switch: no screen-space ambient occlusion.
pub const NO_OCCLUSION: u32 = 32;
/// Shader switch: the screen-space ambient occlusion itself as the picture (a measuring
/// view, not a term switched off).
pub const SHOW_OCCLUSION: u32 = 64;
/// Shader switch: no baked light (the bounce a lightmap or the probe volume holds).
pub const NO_BAKED_LIGHT: u32 = 128;
/// Shader switch: the sky seen whole everywhere (no baked sky occlusion or bent normal).
pub const NO_SKY_OCCLUSION: u32 = 256;
/// Shader switch: every surface's base colour as the picture, unlit and untoned (a
/// measuring view: the sRGB of the albedo itself, to compare two maps' materials).
pub const SHOW_ALBEDO: u32 = 512;

/// A term of the light and the finish.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Term {
    /// The sun's direct light.
    Sun,
    /// The sky light on surfaces.
    Environment,
    /// The sky light's reflections.
    Reflections,
    /// Every specular term (highlights and reflections).
    Specular,
    /// The screen-space ambient occlusion.
    Occlusion,
    /// Not a term: shows the screen-space ambient occlusion in place of the lit surfaces.
    ShowOcclusion,
    /// Not a term: shows the surfaces' base colour, unlit and untoned.
    ShowAlbedo,
    /// The light bake's bounce (the ground's light and the probes).
    BakedLight,
    /// The baked sky occlusion: without it every surface sees the whole sky.
    SkyOcclusion,
    /// Scenery, spell, effect and mark lights.
    PointLights,
    /// Distance and height fog.
    Fog,
    /// The weather's snow, rain and fireflies.
    Motes,
    Bloom,
    Vignette,
    /// The water.
    Water,
}

/// Every term by its name in `--without`.
pub const TERMS: &[(&str, Term)] = &[
    ("sun", Term::Sun),
    ("environment", Term::Environment),
    ("reflections", Term::Reflections),
    ("specular", Term::Specular),
    ("occlusion", Term::Occlusion),
    ("all-but-occlusion", Term::ShowOcclusion),
    ("all-but-albedo", Term::ShowAlbedo),
    ("baked-light", Term::BakedLight),
    ("sky-occlusion", Term::SkyOcclusion),
    ("point-lights", Term::PointLights),
    ("fog", Term::Fog),
    ("motes", Term::Motes),
    ("bloom", Term::Bloom),
    ("vignette", Term::Vignette),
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
        match self {
            Term::Sun => l.sun = Vec3::ZERO,
            Term::Environment => return NO_ENVIRONMENT,
            Term::Reflections => return NO_REFLECTIONS,
            Term::Specular => return NO_SPECULAR,
            Term::Occlusion => return NO_OCCLUSION,
            Term::ShowOcclusion => return SHOW_OCCLUSION,
            Term::ShowAlbedo => return SHOW_ALBEDO,
            Term::BakedLight => return NO_BAKED_LIGHT,
            Term::SkyOcclusion => return NO_SKY_OCCLUSION,
            Term::PointLights => return NO_POINT_LIGHTS,
            Term::Fog => l.fog = Default::default(),
            Term::Motes => environment.motes.clear(),
            Term::Bloom => environment.bloom.strength = 0.0,
            Term::Vignette => l.vignette = 0.0,
            Term::Water => return NO_WATER,
        }
        0
    }
}
