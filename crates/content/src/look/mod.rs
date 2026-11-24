//! A map's look (D118) as one set of types: a **biome**, what the world is made of
//! ([`biome`]), under an **atmosphere**, how it is lit ([`light`], [`fog`]), composed into
//! one [`biome::BiomeConfig`] and checked. The renderer, the scene and the editor read
//! these types; nothing else parses biome or atmosphere documents.
//!
//! The documents arrive resolved: [`crate::biome`] layers biomes across packages, merges
//! their `base`s and writes out their detail sets and kit manifests, and
//! [`crate::atmosphere`] does the same for atmospheres; the scene picks the atmosphere (the
//! map's choice over the biome's default) and merges the map's fog over it.

pub mod biome;
pub mod fog;
pub mod light;
pub mod weather;

pub use biome::*;
pub use fog::*;
pub use light::*;
pub use weather::*;

use crate::atmosphere::AtmosphereFile;
use glam::Vec3;
use serde::Deserialize;
use serde_json::Value;

/// A configuration problem: file and message.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{file}: {message}")]
pub struct ConfigError {
    pub file: String,
    pub message: String,
}

/// `#rrggbb`, sRGB.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hex(pub [u8; 3]);

impl<'de> Deserialize<'de> for Hex {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        parse_hex(&text).ok_or_else(|| serde::de::Error::custom(format!("{text:?} is not #rrggbb")))
    }
}

pub(crate) fn parse_hex(text: &str) -> Option<Hex> {
    let hex = text.strip_prefix('#')?;
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let byte = |i: usize| u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).ok();
    Some(Hex([byte(0)?, byte(1)?, byte(2)?]))
}

impl schemars::JsonSchema for Hex {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "Hex".into()
    }

    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({"type": "string", "pattern": "^#[0-9a-fA-F]{6}$"})
    }
}

impl Hex {
    /// Linear RGB.
    pub fn linear(self) -> Vec3 {
        Vec3::from_array(self.0.map(|c| canopy_colour::srgb8_to_linear(c) as f32))
    }

    /// Display (sRGB-encoded) RGB in 0–1.
    pub fn display(self) -> Vec3 {
        Vec3::from_array(self.0.map(|c| f32::from(c) / 255.0))
    }
}

/// A biome file: what the world is made of.
#[derive(Debug, Clone, PartialEq, Deserialize, schemars::JsonSchema)]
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

/// The look a biome file and an atmosphere make.
pub fn compose(biome: BiomeFile, atmosphere: AtmosphereFile) -> BiomeConfig {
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
    let atmosphere: AtmosphereFile =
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
