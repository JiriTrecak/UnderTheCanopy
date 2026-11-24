//! The landscape catalogue the map scene is generated from, built from packages
//! ([`super::package`]): placeable models and scenery, ground textures and water profiles.

use super::{
    AuthoringId, ResourceRef,
    package::{AssetDefinition, SceneryDefinition},
};
use crate::{
    error::Error,
    game::{Definition, Kind, RenderAsset},
};
use serde::{Deserialize, Serialize};
use serde_with::skip_serializing_none;
use std::collections::BTreeSet;

/// One asset or piece of scenery that takes part in landscape generation.
#[skip_serializing_none]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LandscapeAsset {
    pub id: AuthoringId,
    pub name: String,
    pub kind: AssetKind,
    /// The first scenery binding of the asset.
    pub scenery: Option<AuthoringId>,
    pub scale: f64,
    /// Vegetation clearance; 0 when the asset declares none.
    pub clearance: f64,
    pub harvesting: Option<Harvesting>,
    pub water: Option<WaterProfile>,
    pub terrain: Option<GroundTexture>,
    pub terrain_images: Option<TerrainImages>,
}

/// `ASSET_KINDS`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum AssetKind {
    Unit,
    Creature,
    Building,
    Tree,
    Foliage,
    Prop,
    Bridge,
    TerrainMaterial,
    WaterProfile,
    Icon,
    Interface,
    Texture,
    Audio,
    Map,
    Data,
}

/// A harvestable model: generated instances become `definition` with render asset `asset`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Harvesting {
    pub definition: AuthoringId,
    /// The render asset of the piece of scenery (its `sceneryAsset`).
    pub asset: String,
}

/// Pack entries of a ground texture's images.
#[skip_serializing_none]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TerrainImages {
    pub albedo: Option<String>,
    pub normal: Option<String>,
    pub occlusion: Option<String>,
    pub roughness: Option<String>,
    pub metalness: Option<String>,
    pub thumbnail: Option<String>,
}

impl TerrainImages {
    pub fn paths(&self) -> impl Iterator<Item = &String> {
        [
            &self.albedo,
            &self.normal,
            &self.occlusion,
            &self.roughness,
            &self.metalness,
            &self.thumbnail,
        ]
        .into_iter()
        .flatten()
    }
}

/// Appearance of a body of water (D182): Unreal's Single Layer Water; course and elevation
/// belong to map instances. The surface only reflects; under it what lies behind is
/// refracted, dimmed through the water's depth and lit by the sun scattered in it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WaterProfile {
    pub unreal: UnrealWater,
}

/// Unreal's Single Layer Water (D182), in metres.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UnrealWater {
    /// Light absorbed per metre of water, linear red, green, blue.
    pub absorption: [f64; 3],
    /// Light scattered per metre of water.
    pub scattering: [f64; 3],
    /// How much of the scattered sun keeps going forwards (−1 to 1).
    #[schemars(range(min = -1.0, max = 1.0))]
    pub anisotropy: f64,
    /// The refraction index near, far, and the metres of depth it moves between them over.
    #[schemars(range(min = 1.0, max = 2.0))]
    pub refraction_near: f64,
    #[schemars(range(min = 1.0, max = 2.0))]
    pub refraction_far: f64,
    pub refraction_distance: f64,
    #[schemars(range(min = 0.0, max = 1.0))]
    pub roughness: f64,
    /// The roughness towards grazing.
    #[schemars(range(min = 0.0, max = 1.0))]
    pub fresnel_roughness: f64,
    /// Unreal's specular (0.5: 4 % reflected head on).
    #[schemars(range(min = 0.0, max = 1.0))]
    pub specular: f64,
    /// The ripples' normal map: `<asset id>/<file>`.
    pub ripples: String,
    /// The ripples' tile near and far, metres, where far starts and how far it comes in over.
    pub ripple_near: f64,
    pub ripple_far: f64,
    pub ripple_far_start: f64,
    pub ripple_far_length: f64,
    /// The ripples' strength near the eye; the distant normal's strength head on and at a
    /// slant, and the power of that slant.
    pub ripple_strength: f64,
    pub distant_strength: [f64; 2],
    pub distant_power: f64,
    /// How fast the ripples drift.
    pub ripple_speed: f64,
    /// How far the normals bend towards the view's forward axis (0–1).
    #[schemars(range(min = 0.0, max = 1.0))]
    pub bend: f64,
    /// Light the water gives off itself, brightest at its banks and fading with depth
    /// (D195); none when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub glow: Option<WaterGlow>,
}

/// The light a water gives off (D195): its colour at the bank, fading to a third over
/// every `depth` metres of water under the surface, so shallows glow and deep water stays
/// dark.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WaterGlow {
    /// `#rrggbb`.
    pub color: String,
    /// Its brightness (a multiplier of the colour).
    #[schemars(range(min = 0.0, max = 16.0))]
    pub intensity: f64,
    /// Metres of water it falls to a third over.
    #[schemars(range(min = 0.05, max = 20.0))]
    pub depth: f64,
}

/// A ground material. Atlas tiles count row-major from the top-left; corner bits are
/// NW=1, NE=2, SW=4, SE=8.
#[skip_serializing_none]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GroundTexture {
    pub tile_world_size: f64,
    pub projection: Option<Projection>,
    pub reflectance: f64,
    pub shading: Option<Shading>,
    pub source_ids: Vec<String>,
    pub albedo: ResourceRef,
    pub normal: ResourceRef,
    pub occlusion: ResourceRef,
    pub roughness: ResourceRef,
    pub metalness: ResourceRef,
    pub thumbnail: ResourceRef,
    pub runtime: Option<RuntimeTextures>,
    pub atlas: Atlas,
}

/// Cliff overlays project vertically and never replace top paint.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "type", rename_all = "camelCase", deny_unknown_fields)]
pub enum Projection {
    #[serde(rename_all = "camelCase")]
    Cliff {
        vertical_world_size: f64,
        start_slope: f64,
        full_slope: f64,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum Shading {
    Physical,
    Painted,
}

/// Packed runtime textures (`data` resources).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RuntimeTextures {
    pub albedo_roughness: ResourceRef,
    pub normal_opacity: ResourceRef,
    pub occlusion_metalness: ResourceRef,
}

#[skip_serializing_none]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Atlas {
    pub columns: u32,
    pub rows: u32,
    pub full_tiles: Vec<u32>,
    /// 16 entries, one per corner mask; `None` has no tile.
    pub corners: Option<Vec<Option<u32>>>,
}

/// Landscape rules against the asset folders and the resolved definitions: scenery and
/// terrain images resolve; harvestable models name a resource definition and its render
/// asset.
pub fn validate(
    catalogue: &[LandscapeAsset],
    assets: &[AssetDefinition],
    scenery: &[SceneryDefinition],
    render: &[RenderAsset],
    definitions: &[Definition],
    errors: &mut Vec<Error>,
) {
    let render: BTreeSet<&str> = render.iter().map(|a| a.id.as_str()).collect();
    let resources: BTreeSet<&str> = definitions
        .iter()
        .filter(|d| d.kind == Kind::Resource)
        .map(|d| d.id.as_str())
        .collect();
    let scenery: BTreeSet<&str> = scenery.iter().map(|s| s.id.as_str()).collect();
    let outputs: BTreeSet<String> = assets
        .iter()
        .flat_map(|a| a.runtime_files().map(|f| a.entry(f)))
        .collect();
    for asset in catalogue {
        let location = asset.id.to_string();
        let mut fail = |message: String| errors.push(Error::new("landscape", &location, message));
        if let Some(id) = &asset.scenery
            && !scenery.contains(id.as_str())
        {
            fail(format!("unknown scenery {id}"));
        }
        for path in asset.terrain_images.iter().flat_map(TerrainImages::paths) {
            if !outputs.contains(path.as_str()) {
                fail(format!(
                    "terrain image {path} is not a runtime file of an asset"
                ));
            }
        }
        if asset.terrain.is_some() != asset.terrain_images.is_some() {
            fail("terrain and terrainImages come together".into());
        }
        if let Some(harvesting) = &asset.harvesting {
            if !resources.contains(harvesting.definition.as_str()) {
                fail(format!(
                    "harvesting needs a resource definition ({})",
                    harvesting.definition
                ));
            }
            if !render.contains(harvesting.asset.as_str()) {
                fail(format!(
                    "harvesting needs a render asset ({:?})",
                    harvesting.asset
                ));
            }
        }
    }
}
