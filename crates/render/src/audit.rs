//! Single lighting and post terms switched off, to measure what each adds to a picture
//! (D121): `canopy shot --without <term,…>`. Captures only: play never switches a term
//! off. Most terms are switched off in the [`Environment`] a shot renders with; the few
//! the frame uniform cannot zero alone are shader switches ([`Term::apply`]'s result,
//! `counts.y` of the frame uniform).

use crate::Environment;
use glam::Vec3;

/// Shader switch: no sky reflections.
pub const NO_REFLECTIONS: u32 = 1;
/// Shader switch: no sky light on surfaces (the reflections stay).
pub const NO_ENVIRONMENT: u32 = 2;
/// Shader switch: no frame shade.
pub const NO_FRAME_SHADE: u32 = 4;
/// Shader switch: no point lights (scenery, spells, effects, marks).
pub const NO_POINT_LIGHTS: u32 = 8;
/// Switch: no water: the scene is drawn as if dry, in one forward pass (what the water
/// costs).
pub const NO_WATER: u32 = 16;
/// Shader switch: no specular at all, neither the sun's highlights nor reflections: diffuse
/// light only, as Unreal renders its reflection captures.
pub const NO_SPECULAR: u32 = 32;
/// Shader switch: no screen-space ambient occlusion.
pub const NO_OCCLUSION: u32 = 64;
/// Shader switch: the screen-space ambient occlusion itself as the picture (a measuring
/// view, not a term switched off).
pub const SHOW_OCCLUSION: u32 = 128;
/// The sun's baked shadows give way to the live shadow map (`Surface.static_shadow`).
pub const NO_BAKED_SHADOW: u32 = 256;
/// Shader switch: no baked light (the bounce a lightmap or the probe volume holds).
pub const NO_BAKED_LIGHT: u32 = 512;
/// Shader switch: the sky seen whole everywhere (no baked sky occlusion or bent normal).
pub const NO_SKY_OCCLUSION: u32 = 1024;
/// Shader switch: placed models ignore their own lightmaps and take the probe volume's
/// light, as units do (D186: what per-mesh lightmaps add).
pub const NO_MESH_LIGHTMAPS: u32 = 2048;
/// Not a capture switch: the renderer's own light bake (D186) lights the world in place of
/// an imported one (the landscape's lightmaps and the placed models' are passed by).
pub const OWN_BAKE: u32 = 4096;
/// Shader switch: every surface's base colour as the picture, unlit and untoned (a
/// measuring view: the sRGB of the albedo itself, to compare two maps' materials).
pub const SHOW_ALBEDO: u32 = 8192;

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
    /// The sun's baked shadows on lightmapped surfaces: without them the live shadow map
    /// shades those too (as Unreal does inside a stationary light's dynamic shadow distance).
    BakedShadow,
    /// The baked light (bounce) of lightmaps and the probe volume.
    BakedLight,
    /// The baked sky occlusion: without it every surface sees the whole sky.
    SkyOcclusion,
    /// Placed models' own lightmaps: without them they take the probe volume's light.
    MeshLightmaps,
    /// Scenery, spell, effect and mark lights.
    PointLights,
    /// The map frame's painted shade.
    FrameShade,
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
    ("baked-shadow", Term::BakedShadow),
    ("baked-light", Term::BakedLight),
    ("sky-occlusion", Term::SkyOcclusion),
    ("mesh-lightmaps", Term::MeshLightmaps),
    ("point-lights", Term::PointLights),
    ("frame-shade", Term::FrameShade),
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
            Term::BakedShadow => return NO_BAKED_SHADOW,
            Term::BakedLight => return NO_BAKED_LIGHT,
            Term::SkyOcclusion => return NO_SKY_OCCLUSION,
            Term::MeshLightmaps => return NO_MESH_LIGHTMAPS,
            Term::PointLights => return NO_POINT_LIGHTS,
            Term::FrameShade => return NO_FRAME_SHADE,
            Term::Fog => l.fog = Default::default(),
            Term::Motes => environment.motes = None,
            Term::Bloom => environment.bloom.strength = 0.0,
            Term::Vignette => l.vignette = 0.0,
            Term::Water => return NO_WATER,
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
