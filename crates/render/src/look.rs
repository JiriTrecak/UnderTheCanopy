//! A map's look (D118) as the renderer reads it: a **biome**, what the world is made of,
//! under an **atmosphere**, how it is lit, composed into one [`BiomeConfig`] and checked.
//!
//! The documents arrive resolved: canopy-content layers both across packages, merges
//! their `base`s and writes out a biome's detail sets and kit manifests
//! (`canopy_content::biome`); canopy-scene picks the atmosphere (the map's choice over the
//! biome's default) and merges the map's fog over it. This module only gives them their
//! render types:
//!
//! - a biome holds the ground layers, the water, ground cover, the block recipe, grass,
//!   detail sets, ambience and its default atmosphere's id;
//! - an atmosphere holds the light ([`crate::environment::Light`]: the sun, the sky
//!   light, the exposure and what follows the tone curve), bloom, the world fog
//!   ([`crate::world_fog`]) and a default weather.

use crate::{
    environment::{
        Ambience, BiomeConfig, BlockLook, Bloom, ConfigError, DetailSet, GrassKind, GroundCover,
        Light, TerrainLayers,
    },
    world_fog::Fog,
};
use serde::Deserialize;
use serde_json::Value;

/// A biome file: what the world is made of.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BiomeFile {
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub preview: Option<String>,
    /// Its default atmosphere's id.
    pub atmosphere: String,
    pub terrain: TerrainLayers,
    pub water: String,
    pub ground_cover: GroundCover,
    #[serde(default)]
    pub blocks: Option<BlockLook>,
    #[serde(default)]
    pub grass: Vec<GrassKind>,
    /// The ground detail sets it offers (D133), written out with their ids.
    #[serde(default)]
    pub details: Vec<DetailSet>,
    #[serde(default)]
    pub ambience: Option<Ambience>,
}

/// An atmosphere file: how a place is lit.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AtmosphereConfig {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    pub light: Light,
    /// No bloom unless given.
    #[serde(default)]
    pub bloom: Option<Bloom>,
    #[serde(default)]
    pub fog: Option<Fog>,
    /// The weather of maps that set none (a map's `weather.kind`).
    #[serde(default)]
    pub weather: Option<String>,
}

/// The look a biome file and an atmosphere make.
pub fn compose(biome: BiomeFile, atmosphere: AtmosphereConfig) -> BiomeConfig {
    BiomeConfig {
        name: biome.name,
        description: biome.description,
        preview: biome.preview,
        light: atmosphere.light,
        bloom: atmosphere.bloom.unwrap_or(Bloom::OFF),
        terrain: biome.terrain,
        water: biome.water,
        ground_cover: biome.ground_cover,
        blocks: biome.blocks,
        grass: biome.grass,
        details: biome.details,
        ambience: biome.ambience,
        fog: atmosphere.fog,
        atmosphere_id: atmosphere.id,
        weather: atmosphere.weather,
    }
}

/// Reads and checks the look of `biome` (a resolved biome document, its file
/// `biome_file`) under `atmosphere` (a resolved atmosphere document with the map's
/// overrides merged, its file `atmosphere_file`). The documents come resolved from the
/// content's packages (`canopy_content::biome`); the renderer reads no package folders.
pub fn load(
    biome_file: &str,
    biome: Value,
    atmosphere_file: &str,
    atmosphere: Value,
) -> Result<BiomeConfig, ConfigError> {
    let _span = tracing::info_span!("look_load", biome = biome_file).entered();
    let biome: BiomeFile = serde_json::from_value(biome).map_err(|e| ConfigError {
        file: biome_file.to_owned(),
        message: e.to_string(),
    })?;
    let atmosphere: AtmosphereConfig =
        serde_json::from_value(atmosphere).map_err(|e| ConfigError {
            file: atmosphere_file.to_owned(),
            message: e.to_string(),
        })?;
    let look = compose(biome, atmosphere);
    look.validate().map_err(|message| ConfigError {
        file: format!("{biome_file} under {atmosphere_file}"),
        message,
    })?;
    Ok(look)
}
