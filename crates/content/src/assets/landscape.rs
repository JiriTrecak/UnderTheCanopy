//! The landscape catalogue the map scene is generated from, built from packages
//! ([`super::package`]): placeable models and scenery, ground textures and water profiles.

use super::{AuthoringId, Manifest, ResourceRef, output_paths};
use crate::{
    error::Error,
    game::{Definition, Kind},
};
use serde::{Deserialize, Serialize};
use serde_with::skip_serializing_none;
use std::collections::BTreeSet;

/// One published asset that takes part in landscape generation.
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
    /// The record's render asset with a `sceneryAsset`; empty when it has none.
    pub asset: String,
}

/// Published image paths of a ground texture (`Partial<Record<…, string>>`).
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

/// Appearance of a body of water; course and elevation belong to map instances. Its
/// designer's handles are `calm`, the colours, `clarity` and `reflectionStrength`; the rest
/// are fine fields under them (D171).
#[skip_serializing_none]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WaterProfile {
    /// How still the water lies, 0 still to 1 wild: its swells' height and its small
    /// waves' strength (both as written below at 0.5), the wind's patches of ripples on
    /// the open water, and how much its reflections waver and break up. Absent: the fine
    /// fields as written, no wind.
    #[schemars(range(min = 0.0, max = 1.0))]
    pub calm: Option<f64>,
    /// `#rrggbb`: the tint of clear, shallow water, and the hue what lies under the water
    /// keeps longest as it sinks.
    #[schemars(extend("format" = "color"))]
    pub shallow_color: String,
    /// `#rrggbb`: the water's body where it is deep: nothing under it shows there.
    #[schemars(extend("format" = "color"))]
    pub deep_color: String,
    /// How far down the eye sees, in metres of water (low: murky; the bed by the banks
    /// shows through about this much water).
    #[schemars(range(min = 0.2, max = 8.0))]
    pub clarity: f64,
    /// The small waves' size (higher: smaller waves).
    #[schemars(range(min = 0.02, max = 1.0))]
    pub ripple_scale: f64,
    /// The small waves' height, at `calm` 0.5.
    #[schemars(range(min = 0.0, max = 0.3))]
    pub ripple_strength: f64,
    /// Foam along banks and at the foot of rock standing in the water, on swell crests
    /// and on painted flow (0 none).
    #[schemars(range(min = 0.0, max = 1.0))]
    pub foam_strength: f64,
    /// How strongly the water mirrors the sky and its banks (it mirrors more at a slant).
    #[schemars(range(min = 0.0, max = 4.0))]
    pub reflection_strength: f64,
    /// The light the waves gather on the bed (0 none).
    #[schemars(range(min = 0.0, max = 1.0))]
    pub caustic_strength: f64,
    /// `#rrggbb`: the colour of that light (absent: sunlight tinted by the shallow colour).
    #[schemars(extend("format" = "color"))]
    pub caustic_color: Option<String>,
    /// Cloudy patches drifting on the surface, pale with the sky they reflect (0 none).
    #[schemars(range(min = 0.0, max = 1.0))]
    pub cloud_strength: f64,
    /// How fast painted currents carry the waves.
    #[schemars(range(min = 0.0, max = 4.0))]
    pub flow_speed: f64,
    /// The sun's sparkle: glints on the ripples where the surface mirrors the sun, so
    /// the band moves with the camera and the hour (0 none).
    #[schemars(range(min = 0.0, max = 1.0))]
    pub glint: Option<f64>,
    /// `#rrggbb`: the foam's colour (pale by default); a dark or rusty one reads as scum
    /// clinging to the rock at the waterline.
    #[schemars(extend("format" = "color"))]
    pub foam_color: Option<String>,
    /// Bright specks floating on the surface (0 or absent: none, 1 many).
    #[schemars(range(min = 0.0, max = 1.0))]
    pub motes: Option<f64>,
    pub waves: Option<WaterWaves>,
    /// Frozen water: an ice shelf along the shore and floes drifting near it.
    pub ice: Option<WaterIce>,
    /// The sky the water reflects; without one it reflects the shared woodland sky.
    pub sky: Option<WaterSky>,
    /// `#rrggbb`: the colour banks and walls show in the water's reflection (a dark
    /// earth by default).
    #[schemars(extend("format" = "color"))]
    pub bank_color: Option<String>,
    /// Darker patches in the water's body, broad blotches where it reads deeper (0 or
    /// absent: none, 1 strong).
    #[schemars(range(min = 0.0, max = 1.0))]
    pub patches: Option<f64>,
    /// Under the Unreal lighting model: Unreal's Single Layer Water in place of the look
    /// above (D182, under trial). The surface only reflects; under it what lies behind is
    /// refracted, dimmed through the water's depth and lit by the sun scattered in it.
    pub unreal: Option<UnrealWater>,
}

/// Unreal's Single Layer Water (D182, under trial), in metres.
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
}

/// The sky a water reflects: a gradient from its horizon to its zenith with drifting
/// clouds, lit by the hour's daylight.
#[skip_serializing_none]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WaterSky {
    /// `#rrggbb`: the sky straight up.
    #[schemars(extend("format" = "color"))]
    pub zenith: String,
    /// `#rrggbb`: the sky at the horizon.
    #[schemars(extend("format" = "color"))]
    pub horizon: String,
    /// How cloudy (0 clear, 1 overcast).
    #[schemars(range(min = 0.0, max = 1.0))]
    pub clouds: f64,
}

/// The ice of frozen water.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WaterIce {
    /// How far the shelf reaches out from the shore (metres).
    pub width: f64,
    /// How many floes drift beyond it (0 none, 1 many).
    pub floes: f64,
    /// How strongly the ice shows its cracks (0–1).
    pub cracks: f64,
    /// `#rrggbb`: the ice's colour.
    pub color: String,
}

/// Visual swells that fade with water depth; they never alter navigation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WaterWaves {
    /// Metres from trough to crest in open water, at `calm` 0.5.
    #[schemars(range(min = 0.0, max = 1.0))]
    pub height: f64,
    /// Metres from crest to crest.
    #[schemars(range(min = 0.5, max = 60.0))]
    pub length: f64,
    #[schemars(range(min = 0.0, max = 4.0))]
    pub speed: f64,
    /// The depth (metres) where the swells start to grow, and where they are whole.
    pub depth_start: f64,
    pub depth_end: f64,
    /// The share of their height the swells keep in the shallows.
    #[schemars(range(min = 0.0, max = 1.0))]
    pub shallow_strength: f64,
    /// How far shore foam reaches out (metres).
    pub shore_width: f64,
    /// Foam on the swells' crests (0 none).
    #[schemars(range(min = 0.0, max = 1.0))]
    pub crest_strength: f64,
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

/// Landscape rules against the published records and the resolved definitions
/// ([`crate::Content`]'s `manifest` and `definitions`): scenery and terrain images resolve;
/// harvestable models name a resource definition and its render asset.
pub fn validate(
    assets: &[LandscapeAsset],
    manifest: &Manifest,
    definitions: &[Definition],
    errors: &mut Vec<Error>,
) {
    let render: BTreeSet<String> = manifest
        .records
        .iter()
        .flat_map(|r| &r.render)
        .map(|a| a.id.to_string())
        .collect();
    let resources: BTreeSet<&str> = definitions
        .iter()
        .filter(|d| d.kind == Kind::Resource)
        .map(|d| d.id.as_str())
        .collect();
    let scenery: BTreeSet<&str> = super::scenery(manifest).map(|s| s.id.as_str()).collect();
    let outputs = output_paths(manifest);
    for asset in assets {
        let location = asset.id.to_string();
        let mut fail = |message: String| errors.push(Error::new("landscape", &location, message));
        if let Some(id) = &asset.scenery
            && !scenery.contains(id.as_str())
        {
            fail(format!("unknown scenery {id}"));
        }
        for path in asset.terrain_images.iter().flat_map(TerrainImages::paths) {
            if !outputs.contains(path.as_str()) {
                fail(format!("terrain image {path} is not a published output"));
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
            if !render.contains(&harvesting.asset) {
                fail(format!(
                    "harvesting needs a render asset ({:?})",
                    harvesting.asset
                ));
            }
        }
    }
}
