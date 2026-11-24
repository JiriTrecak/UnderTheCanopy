//! glTF models to pack models: the authored transform, pivot and soil offset folded in,
//! node hierarchy flattened, primitives merged per material, streams quantised, clips
//! baked to model-space skinning matrices, and material conventions turned into numbers.
//!
//! [`cook`] runs the phases in order, each in its module: reading the glb ([`scene`]),
//! the joint palette, clips and sockets ([`skeleton`]), materials and their textures
//! ([`materials`]), the merged streams ([`streams`]), the rules a model must keep
//! ([`checks`]), its bounds ([`bounds`]), levels of detail and the shadow stream
//! ([`levels`]), and the blob ([`write`]).

mod bounds;
mod checks;
mod levels;
mod materials;
mod scene;
mod skeleton;
mod streams;
mod write;

use crate::{
    anim::{self, Animation},
    diag::Diagnostics,
    math::Mat4,
    texture::{Select, TextureParams},
};
use canopy_assets::{Blocker, BlockerShape, GroundContact, Prototype, Wind, WindMode};
use canopy_content::assets::models::{self, PublishedModel, TextureSlots};
use scene::GlbScene;
use serde_json::Value;
use std::collections::BTreeMap;

/// What the cooker knows about a glb besides its bytes.
#[derive(Debug, Clone)]
pub struct ModelSource<'a> {
    /// Pack entry name: the glb path relative to the data folder.
    pub name: &'a str,
    /// Published asset record id.
    pub asset: &'a str,
    /// The record's publication profile (`building`, `prop`, …).
    pub profile: &'a str,
    /// Whether the record belongs to a faction (player-owned art).
    pub faction: bool,
    /// The model's entry in its asset's `asset.json`.
    pub published: Option<&'a PublishedModel>,
    /// Hand-made levels of detail, finest first.
    pub lods: &'a [LodSource],
    /// The images the asset's texture bindings name, by pack entry.
    pub images: &'a BTreeMap<String, Vec<u8>>,
}

/// A hand-made level of detail: a glb of the same model, coarser.
#[derive(Debug, Clone)]
pub struct LodSource {
    /// Pack entry name of its glb.
    pub name: String,
    pub glb: Vec<u8>,
    /// Drawn below this share of the view's height (else by measured deviation).
    pub screen_size: Option<f32>,
}

impl ModelSource<'_> {
    fn capabilities(&self) -> Option<&models::Capabilities> {
        self.published?.capabilities.as_ref()
    }

    /// The images bound to material `material`: its own binding, else the asset's binding
    /// for every material.
    fn textures_of(&self, material: &str) -> Option<&TextureSlots> {
        let bindings = &self.published?.textures;
        bindings
            .iter()
            .find(|b| b.material.as_deref() == Some(material))
            .or_else(|| bindings.iter().find(|b| b.material.is_none()))
            .map(|b| &b.slots)
    }
}

/// An embedded image a material samples; the caller cooks it through the texture cache.
#[derive(Debug, Clone)]
pub struct TextureRequest {
    pub name: String,
    pub bytes: Vec<u8>,
    pub select: Select,
    pub params: TextureParams,
}

pub struct CookedModel {
    pub blob: Vec<u8>,
    pub textures: Vec<TextureRequest>,
}

/// The authored transform (the asset's `transform`) and the soil line folded into one
/// matrix from source space to model space.
struct Frame {
    fold: Mat4,
    unfold: Mat4,
    scale: f64,
    /// How far the model was raised to stand on its lowest point (terrain contact).
    soil: f64,
    ground: GroundContact,
}

impl Frame {
    fn of(source: &ModelSource, source_bounds: (crate::math::Vec3, crate::math::Vec3)) -> Self {
        let transform = source.published.map(|p| &p.transform);
        let scale = transform.map_or(1.0, |t| t.scale);
        let pivot = transform.map_or([0.0; 3], |t| t.pivot);
        let contact = source
            .capabilities()
            .and_then(|c| c.ground_contact.as_ref())
            .map(|g| g.mode);
        let ground = match contact {
            Some(models::GroundContactMode::Pivot) => GroundContact::Pivot,
            Some(models::GroundContactMode::Terrain) => GroundContact::Terrain,
            Some(models::GroundContactMode::Water) => GroundContact::Water,
            Some(models::GroundContactMode::Free) | None => GroundContact::Free,
        };
        let soil = if ground == GroundContact::Terrain {
            -source_bounds.0[1]
        } else {
            0.0
        };
        let turn = match transform.map(|t| t.forward) {
            Some(models::Forward::MinusZ) => std::f64::consts::PI,
            _ => 0.0,
        };
        let fold = Mat4::rotation_y(turn)
            * Mat4::scale([scale; 3])
            * Mat4::translation([-pivot[0], -pivot[1] + soil, -pivot[2]]);
        Self {
            fold,
            unfold: fold.inverse(),
            scale,
            soil,
            ground,
        }
    }
}

pub fn cook(source: &ModelSource, glb: &[u8], diags: &mut Diagnostics) -> Option<CookedModel> {
    let mut scene = GlbScene::read(glb, None, diags)?;
    let mut prims = std::mem::take(&mut scene.prims);
    let animations = animations(&scene, diags);
    let document = scene.document();
    let mut levels = Vec::with_capacity(source.lods.len());
    for lod in source.lods {
        levels.push(scene::read_level(lod, document, &scene.nodes, diags)?);
    }
    let source_bounds = bounds::of(prims.iter().flat_map(|p| p.rest_positions.iter().copied()));
    let frame = Frame::of(source, source_bounds);
    let animated = !animations.is_empty();
    let palette = if animated {
        skeleton::palette(&mut prims, &mut levels, &scene.rest, diags)?
    } else {
        Vec::new()
    };
    let (wind, plant_height) = wind(source, &scene, frame.scale, diags);
    let skinned = animated && prims.iter().any(|p| p.skin.is_some());
    let (materials, textures) = materials::cook_used(
        source,
        document,
        scene.blob(),
        &prims,
        &levels,
        skinned,
        diags,
    );
    let pose = streams::Pose {
        animated,
        fold: frame.fold,
        sway_height: (source_bounds.1[1] - source_bounds.0[1]).max(0.1),
        sway: wind.is_some(),
    };
    let merged = streams::merge(&prims, &levels, &materials, &scene.rest, &pose, diags);
    let rig = skeleton::rig(source, &scene, &palette, &animations, &frame, diags);
    let rest_bounds = bounds::of(merged.stream.positions.iter().copied());
    let height = rest_bounds.1[1] - rest_bounds.0[1];
    let ragdoll = (skinned && matches!(source.profile, "unit" | "creature"))
        .then(|| skeleton::ragdoll(&rig, &prims, &merged.stream, height))
        .flatten();
    if frame.ground == GroundContact::Pivot {
        checks::stands_on_its_pivot(rest_bounds, diags);
        if skinned {
            checks::clips_stay_in_place(&rig, palette.len(), height, diags);
        }
    }
    let culling = bounds::culling(
        rest_bounds,
        &merged.stream,
        &rig,
        palette.len(),
        wind.as_ref(),
    );
    let states = skeleton::states(source, &animations, diags);
    if !animations.is_empty() && states.is_empty() {
        diags.warn("has clips but declares no animation states (capabilities.animations)");
    }
    let blob = write::write(write::Model {
        source,
        nodes: &scene.nodes,
        palette: &palette,
        merged,
        levels: &levels,
        materials: materials.into_iter().map(|(_, m)| m).collect(),
        rig,
        animated,
        ragdoll,
        rest_bounds,
        culling,
        states,
        wind,
        plant_height,
        frame: &frame,
    });
    Some(CookedModel { blob, textures })
}

/// The glb's clips that animate anything; problems reading them are warnings.
fn animations(scene: &GlbScene, diags: &mut Diagnostics) -> Vec<Animation> {
    let mut notes = Vec::new();
    let animations = anim::animations(scene.document(), scene.blob(), &mut notes)
        .into_iter()
        .filter(|a| !a.channels.is_empty())
        .collect();
    for note in notes {
        diags.warn(note);
    }
    animations
}

/// The model's sway and plant height: the old game sways only models whose nodes carry
/// `foliageWind`; the asset's wind capability gives the mode.
fn wind(
    source: &ModelSource,
    scene: &GlbScene,
    scale: f64,
    diags: &mut Diagnostics,
) -> (Option<Wind>, Option<f32>) {
    let node_extras: Vec<Value> = scene
        .document()
        .nodes()
        .map(|n| scene::extras(n.extras()))
        .collect();
    let foliage_wind = scene
        .order
        .iter()
        .find_map(|&i| node_extras[i].get("foliageWind").cloned());
    let plant_height = scene
        .order
        .iter()
        .find_map(|&i| node_extras[i].get("plantHeight").and_then(Value::as_f64))
        .map(|h| (h * scale) as f32);
    let wind_capability = source.capabilities().and_then(|c| c.wind.as_ref());
    let wind = match (&foliage_wind, wind_capability) {
        (None, None) => None,
        (sway, capability) => {
            if sway.is_none() {
                diags.warn(
                    "capabilities.wind is declared but no node carries foliageWind: cooked without a sway amplitude",
                );
            }
            let number = |key: &str| {
                sway.as_ref()
                    .and_then(|w| w.get(key))
                    .and_then(Value::as_f64)
            };
            Some(Wind {
                amplitude: (number("amplitude").unwrap_or(0.0) * scale) as f32,
                speed: number("speed").unwrap_or(0.0) as f32,
                mode: capability.map(|c| match c.mode {
                    models::WindMode::Tree => WindMode::Tree,
                    models::WindMode::Foliage => WindMode::Foliage,
                    models::WindMode::Grass => WindMode::Grass,
                }),
                strength: capability.map_or(0.0, |c| c.strength as f32),
                stiffness: capability.map_or(0.0, |c| c.stiffness as f32),
            })
        }
    };
    (wind, plant_height)
}

fn prototype(source: &ModelSource) -> Prototype {
    let caps = source.published.and_then(|p| p.capabilities.as_ref());
    Prototype {
        dimensions: caps
            .and_then(|c| c.dimensions.as_ref())
            .map(|d| [d.radius as f32, d.height as f32, d.formation_spacing as f32]),
        blocker: caps.and_then(|c| c.blocker.as_ref()).map(|b| Blocker {
            shape: match b.shape {
                models::ModelBlockerShape::Box => BlockerShape::Box,
                models::ModelBlockerShape::Ellipse => BlockerShape::Ellipse,
            },
            width: b.size[0] as f32,
            depth: b.size[1] as f32,
            x: b.offset[0] as f32,
            z: b.offset[1] as f32,
            yaw: 0.0,
        }),
        vegetation_clearance: caps.and_then(|c| c.vegetation_clearance).unwrap_or(0.0) as f32,
    }
}
