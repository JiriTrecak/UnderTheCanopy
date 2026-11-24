//! Assets as packages store them (docs/packages.md, D53): one folder per asset holding
//! `asset.json` and its files (`assets/`), placeable scenery (`scenery/`) and water
//! profiles (`landscape/water/`).
//!
//! These documents are the truth. From them [`index`] derives what the game and the cooker
//! read — the render assets ([`RenderAsset`]), the model index ([`PublishedModel`]) and the
//! landscape catalogue ([`LandscapeAsset`]) — and names every runtime file by its pack
//! entry, `<asset id>/<file>`, wherever the asset's folder sits.

use super::{
    AuthoringId, Blocker, Deck, FileRole, Files, IMAGE_FORMATS, Light, SceneryCategory,
    SceneryEffect, SceneryType,
    landscape::{
        AssetKind, GroundTexture, Harvesting, LandscapeAsset, TerrainImages, WaterProfile,
    },
    models::{
        Capabilities, ModelTransform, PublishedLod, PublishedModel, PublishedTextures, TextureSlots,
    },
};
use crate::{
    collections::{ASSETS, SCENERY, WATER},
    error::Error,
    game::RenderAsset,
    load::elements,
    package::Package,
};
use serde::{Deserialize, Serialize};
use serde_with::skip_serializing_none;
use std::collections::BTreeMap;

/// The file that makes a folder an asset.
pub const ASSET_FILE: &str = "asset.json";

/// `asset.json`: what an asset is and how to read its files.
#[skip_serializing_none]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AssetDefinition {
    pub id: AuthoringId,
    pub name: String,
    pub kind: AssetKind,
    #[serde(default)]
    pub tags: Vec<String>,
    /// The race a model belongs to (team colour expected).
    pub race: Option<String>,
    /// The asset's files, each `<role>[_<index>].<format>` in its folder.
    pub resources: Vec<AssetFile>,
    /// How a model's geometry is oriented and scaled when cooked.
    pub transform: Option<ModelTransform>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub materials: Vec<serde_json::Value>,
    pub capabilities: Option<Capabilities>,
    /// Textures a model's materials take from another asset (a kit's texture set) instead
    /// of the images its geometry embeds.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub textures: Vec<TextureBinding>,
    /// Hand-made levels of detail of a model, finest first: drawn instead of the levels
    /// the cooker would make.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lods: Vec<AuthoredLod>,
    /// How a model is shown wherever it is used.
    pub display: Option<Display>,
    /// Building shading for structures; props otherwise.
    pub shading: Option<AssetShading>,
    /// A ground texture's projection, atlas and channels.
    pub terrain: Option<GroundTexture>,
    pub model_class: Option<String>,
    /// An audio clip's length in seconds (written when it is picked): a spoken line stays
    /// at least this long (D97).
    pub seconds: Option<f64>,
    pub license: Option<String>,
}

impl AssetDefinition {
    /// The files the game reads, in listed order: every file but the working sources.
    pub fn runtime_files(&self) -> impl Iterator<Item = &AssetFile> {
        self.resources.iter().filter(|f| !f.is_source())
    }

    /// The pack entry of one of its files: `<asset id>/<file name>`.
    pub fn entry(&self, file: &AssetFile) -> String {
        format!("{}/{}", self.id, file.name())
    }

    /// The pack entry of its runtime file `role` number `index` (1-based).
    pub fn entry_of(&self, role: FileRole, index: u32) -> Option<String> {
        self.runtime_files()
            .find(|f| f.role == role && f.index == index)
            .map(|f| self.entry(f))
    }

    /// The pack entry of its first runtime image, whatever its role.
    pub fn image(&self) -> Option<String> {
        self.runtime_files()
            .find(|f| f.is_image())
            .map(|f| self.entry(f))
    }

    /// How the cooker treats its models: `building` for building shading, else its kind.
    pub fn profile(&self) -> String {
        match (self.shading, self.kind) {
            (Some(AssetShading::Building), _) => "building".to_string(),
            (_, kind) => kind_name(kind),
        }
    }
}

/// Textures of a model's material from another asset: each slot names an image of
/// `asset` by its file stem (`albedo`, `normal_2`).
#[skip_serializing_none]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TextureBinding {
    /// The asset holding the images: a `texture` asset (a kit's texture set).
    pub asset: AuthoringId,
    /// The glTF material it textures; absent, every material without a binding of its
    /// own.
    pub material: Option<String>,
    pub base_color: Option<String>,
    pub normal: Option<String>,
    /// glTF layout: g = roughness, b = metalness.
    pub metallic_roughness: Option<String>,
    pub occlusion: Option<String>,
    pub emissive: Option<String>,
    /// A layered rock's overlay mask (metallic, roughness, occlusion, blend height).
    pub overlay_mask: Option<String>,
}

impl TextureBinding {
    fn slots(&self) -> TextureSlots {
        TextureSlots {
            base_color: self.base_color.clone(),
            normal: self.normal.clone(),
            metallic_roughness: self.metallic_roughness.clone(),
            occlusion: self.occlusion.clone(),
            emissive: self.emissive.clone(),
            overlay_mask: self.overlay_mask.clone(),
        }
    }
}

/// A hand-made level of detail: a further `geometry` file of the asset.
#[skip_serializing_none]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AuthoredLod {
    /// Index of the `geometry` file (2 or more).
    pub geometry: u32,
    /// Drawn while the model covers less than this share of the view's height (0–1);
    /// without it, by its deviation from the full model, measured when cooked, like a
    /// cooked level. Every level sets it or none does.
    pub screen_size: Option<f64>,
}

/// The most hand-made levels a model may have (the renderer draws five in all).
pub const MAX_AUTHORED_LODS: usize = 4;

/// A file of an asset.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AssetFile {
    pub role: FileRole,
    /// 1-based.
    pub index: u32,
    pub format: String,
    /// How an image's colour channels are encoded, when not by its role.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color_space: Option<String>,
}

impl AssetFile {
    /// The file name: `<role>.<format>`, or `<role>_<index>.<format>` after the first.
    pub fn name(&self) -> String {
        let role = self.role.name();
        match self.index {
            1 => format!("{role}.{}", self.format),
            index => format!("{role}_{index}.{}", self.format),
        }
    }

    /// Whether it is an image (by its format).
    pub fn is_image(&self) -> bool {
        IMAGE_FORMATS.contains(&self.format.as_str())
    }

    /// Working sources and authoring records: kept with the asset, never cooked or shipped.
    pub fn is_source(&self) -> bool {
        matches!(
            self.role,
            FileRole::Source
                | FileRole::Recipe
                | FileRole::Build
                | FileRole::Generation
                | FileRole::Reference
        )
    }
}

/// How a model is shown: scale, whether it is an animated character, health bar height,
/// a glow of its own and, when the automatic framing misses its face, what its close
/// dialogue portrait shows. A definition may override the health bar height and the character for its own
/// use (the placeholder model stands in for many).
#[skip_serializing_none]
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Display {
    pub scale: Option<f64>,
    /// An animated character: gameplay states drive its clips (gaits, attacks, casts,
    /// work poses).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub character: bool,
    pub health_height: Option<f64>,
    pub portrait: Option<crate::game::PortraitFrame>,
    /// Light the model gives off where its colour says (old deposit glow).
    pub glow: Option<ModelGlow>,
}

/// A colour-keyed glow added to a model's emission (old deposit glow): `color ·
/// strength · Π smoothstep(from, to, weights · albedo)` over its three terms.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModelGlow {
    /// Linear colour.
    pub color: [f32; 3],
    /// 0–8.
    pub strength: f32,
    pub terms: [GlowTerm; 3],
}

/// One term of a [`ModelGlow`]: how far the albedo weighed by `weights` lies from `from`
/// to `to` (it ends after it starts).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GlowTerm {
    pub weights: [f32; 3],
    pub from: f32,
    pub to: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum AssetShading {
    Building,
}

/// A placeable piece of scenery (`scenery/`): a model with its placement rules.
#[skip_serializing_none]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SceneryDefinition {
    /// `scenery.<name>`.
    pub id: AuthoringId,
    pub name: String,
    pub category: SceneryCategory,
    #[serde(rename = "type")]
    pub kind: SceneryType,
    /// The model asset.
    pub model: AuthoringId,
    /// Retired pieces keep gameplay geometry but cannot be placed as new art.
    pub editor_hidden: Option<bool>,
    pub deck: Option<Deck>,
    /// The light it always gives.
    pub light: Option<Light>,
    /// Looping effects it plays while on screen.
    pub effects: Option<Vec<SceneryEffect>>,
    pub blocker: Option<Blocker>,
    pub blockers: Option<Vec<Blocker>>,
    /// Placed on playable ground, it becomes this resource.
    pub harvesting: Option<SceneryHarvesting>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SceneryHarvesting {
    pub definition: AuthoringId,
}

/// `landscape/water/`: the look of a body of water.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WaterFile {
    pub id: AuthoringId,
    pub name: String,
    pub water: WaterProfile,
}

/// Everything the game reads about assets, built from the packages.
#[derive(Debug, Clone, Default)]
pub struct AssetIndex {
    /// Sorted by id.
    pub assets: Vec<AssetDefinition>,
    /// Sorted by model, then id: the pieces of one model sit together.
    pub scenery: Vec<SceneryDefinition>,
    /// How each asset and piece of scenery is drawn, in asset order.
    pub render: Vec<RenderAsset>,
    pub models: Vec<PublishedModel>,
    pub catalogue: Vec<LandscapeAsset>,
    /// Pack entry → the file on disk.
    pub sources: BTreeMap<String, std::path::PathBuf>,
}

/// Asset `id` of `assets`, which are sorted by id.
pub fn find<'a>(assets: &'a [AssetDefinition], id: &str) -> Option<&'a AssetDefinition> {
    assets
        .binary_search_by(|a| a.id.as_str().cmp(id))
        .ok()
        .map(|i| &assets[i])
}

impl AssetIndex {
    /// Asset `id`.
    pub fn asset(&self, id: &str) -> Option<&AssetDefinition> {
        find(&self.assets, id)
    }

    /// The pack entry of asset `id`'s runtime file `role` number `index` (1-based).
    pub fn file(&self, id: &str, role: FileRole, index: u32) -> Option<String> {
        self.asset(id)?.entry_of(role, index)
    }
}

fn kind_name(kind: AssetKind) -> String {
    serde_json::to_value(kind)
        .ok()
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_default()
}

/// Reads the assets, scenery and landscape files of `packages` (layered) and builds the
/// registries. `files` decides whether every file an asset lists must exist on disk.
pub fn index(packages: &[Package], files: Files, errors: &mut Vec<Error>) -> AssetIndex {
    let mut paths = BTreeMap::new();
    let mut out = AssetIndex::default();
    // Asset folders: the latest package's folder that has a file provides it.
    let layers = crate::package::Layers::build(&ASSETS, packages, errors);
    let mut folders: BTreeMap<String, Vec<std::path::PathBuf>> = BTreeMap::new();
    for layered in layers.elements.values() {
        let top = layered.top();
        let file = packages[top.package].label(&format!("{}/{ASSET_FILE}", top.path));
        match crate::error::parse::<AssetDefinition>(layered.value.clone(), &file, "") {
            Ok(asset) => {
                folders.insert(
                    asset.id.to_string(),
                    layered
                        .contributions
                        .iter()
                        .rev()
                        .map(|c| packages[c.package].root.join(&c.path))
                        .collect(),
                );
                paths.insert(asset.id.to_string(), file);
                out.assets.push(asset);
            }
            Err(e) => errors.push(e),
        }
    }
    for element in elements(&SCENERY, packages, &mut paths, errors) {
        if let Some(scenery) = element.parse::<SceneryDefinition>(errors) {
            out.scenery.push(scenery);
        }
    }
    out.scenery
        .sort_by(|a, b| a.model.cmp(&b.model).then(a.id.cmp(&b.id)));
    let water: Vec<WaterFile> = elements(&WATER, packages, &mut paths, errors)
        .into_iter()
        .filter_map(|e| e.parse(errors))
        .collect();
    let assets: BTreeMap<&str, &AssetDefinition> =
        out.assets.iter().map(|a| (a.id.as_str(), a)).collect();
    for asset in &out.assets {
        let id = asset.id.as_str();
        let label = paths.get(id).cloned().unwrap_or_default();
        if let Some(p) = asset.display.as_ref().and_then(|d| d.portrait) {
            let finite = p.focus.iter().all(|v| v.is_finite());
            let turn = p.turn.is_none_or(|t| (-180.0..=180.0).contains(&t));
            if !finite || !turn || !p.size.is_finite() || p.size <= 0.0 {
                errors.push(Error::new(
                    &label,
                    "display.portrait",
                    "a portrait frames a finite focus with a positive size, turned -180 to 180 degrees",
                ));
            }
        }
        if let Some(g) = asset.display.as_ref().and_then(|d| d.glow)
            && (!(0.0..=8.0).contains(&g.strength) || g.terms.iter().any(|t| t.to <= t.from))
        {
            errors.push(Error::new(
                &label,
                "display.glow",
                "a glow's strength is 0 to 8 and every term ends after it starts",
            ));
        }
        for file in &asset.resources {
            let name = file.name();
            let found = folders[id]
                .iter()
                .map(|f| f.join(&name))
                .find(|p| p.is_file());
            match found {
                Some(path) => {
                    if !file.is_source() {
                        out.sources.insert(asset.entry(file), path);
                    }
                }
                None if files == Files::Check => {
                    errors.push(Error::new(&label, "resources", format!("missing {name}")));
                }
                None => {}
            }
        }
        check_kit(asset, &assets, &label, errors);
    }

    // A hand-made level of detail cooks into its model, not as a geometry of its own.
    let geometry = |a: &AssetDefinition| {
        a.resources
            .iter()
            .filter(|f| f.format == "glb" && !f.is_source() && lod_of(a, f).is_none())
            .map(|f| a.entry(f))
            .collect::<Vec<_>>()
    };
    let mut scenery_of: BTreeMap<&str, Vec<&SceneryDefinition>> = BTreeMap::new();
    for s in &out.scenery {
        match assets.get(s.model.as_str()) {
            Some(model) if !geometry(model).is_empty() => {
                scenery_of.entry(s.model.as_str()).or_default().push(s);
            }
            _ => errors.push(Error::new(
                paths.get(s.id.as_str()).map_or("scenery", String::as_str),
                "model",
                format!("{} is not a model asset", s.model),
            )),
        }
    }

    for asset in &out.assets {
        let id = asset.id.as_str();
        let geometry = geometry(asset);
        let image = asset
            .runtime_files()
            .find(|f| f.role == FileRole::Image)
            .map(|f| asset.entry(f));
        let display = asset.display.clone().unwrap_or_default();
        let bound = scenery_of.get(id).cloned().unwrap_or_default();
        let mut render = Vec::new();
        if let Some(file) = geometry.first() {
            render.push(RenderAsset {
                id: crate::Id::new(id).unwrap_or_else(|_| crate::Id::new("invalid").unwrap()),
                file: Some(file.clone()),
                scale: display.scale,
                character: display.character,
                health_height: display.health_height,
                portrait: display.portrait,
                ..RenderAsset::empty()
            });
            // A placed piece of scenery is drawn as its prototype; felled, as its model.
            for s in &bound {
                render.push(RenderAsset {
                    id: crate::Id::new(s.id.as_str())
                        .unwrap_or_else(|_| crate::Id::new("invalid").unwrap()),
                    file: Some(file.clone()),
                    scale: display.scale,
                    harvest_animation: Some(file.clone()),
                    scenery_asset: Some(s.id.to_string()),
                    ..RenderAsset::empty()
                });
            }
        } else if let Some(image) = image.as_ref().filter(|_| asset.kind == AssetKind::Icon) {
            // Icons are what definitions, commands and spells show.
            render.push(RenderAsset {
                id: crate::Id::new(id).unwrap_or_else(|_| crate::Id::new("invalid").unwrap()),
                image: Some(image.clone()),
                ..RenderAsset::empty()
            });
        }
        out.render.extend(render);
        if !geometry.is_empty() {
            let capabilities = asset.capabilities.clone();
            out.models.push(PublishedModel {
                id: asset.id.clone(),
                transform: asset
                    .transform
                    .clone()
                    .unwrap_or_else(ModelTransform::identity),
                ground_contact: capabilities
                    .as_ref()
                    .and_then(|c| c.ground_contact.as_ref())
                    .map(|g| g.mode),
                canopy: capabilities.as_ref().and_then(|c| c.canopy),
                capabilities,
                geometry: geometry.clone(),
                scenery: bound.iter().map(|s| s.id.clone()).collect(),
                lods: asset
                    .lods
                    .iter()
                    .filter_map(|lod| {
                        let file = asset.resources.iter().find(|f| {
                            f.role == FileRole::Geometry
                                && f.index == lod.geometry
                                && f.format == "glb"
                        })?;
                        Some(PublishedLod {
                            geometry: asset.entry(file),
                            screen_size: lod.screen_size,
                        })
                    })
                    .collect(),
                textures: asset
                    .textures
                    .iter()
                    .filter_map(|binding| {
                        let kit = assets.get(binding.asset.as_str())?;
                        Some(PublishedTextures {
                            material: binding.material.clone(),
                            slots: binding
                                .slots()
                                .map(|stem| image_file(kit, stem).map(|f| kit.entry(f))),
                        })
                    })
                    .collect(),
            });
        }
        // The landscape catalogue: models (by asset and by scenery id), ground textures.
        let clearance = asset
            .capabilities
            .as_ref()
            .and_then(|c| c.vegetation_clearance)
            .unwrap_or(0.0);
        let scale = asset.transform.as_ref().map_or(1.0, |t| t.scale);
        let landscape = |key: &AuthoringId, scenery: Option<&SceneryDefinition>| LandscapeAsset {
            id: key.clone(),
            name: asset.name.clone(),
            kind: asset.kind,
            scenery: scenery.map(|s| s.id.clone()),
            scale,
            clearance,
            harvesting: scenery.and_then(|s| {
                s.harvesting.as_ref().map(|h| Harvesting {
                    definition: h.definition.clone(),
                    asset: s.id.to_string(),
                })
            }),
            water: None,
            terrain: None,
            terrain_images: None,
        };
        if !geometry.is_empty() {
            out.catalogue
                .push(landscape(&asset.id, bound.first().copied()));
            for s in &bound {
                out.catalogue.push(landscape(&s.id, Some(s)));
            }
        }
        if let Some(terrain) = &asset.terrain {
            let image = |role: FileRole| asset.entry_of(role, 1);
            out.catalogue.push(LandscapeAsset {
                terrain: Some(terrain.clone()),
                terrain_images: Some(TerrainImages {
                    albedo: image(FileRole::Albedo),
                    normal: image(FileRole::Normal),
                    occlusion: image(FileRole::Occlusion),
                    roughness: image(FileRole::Roughness),
                    metalness: image(FileRole::Metalness),
                    thumbnail: image(FileRole::Image),
                }),
                ..landscape(&asset.id, None)
            });
        }
    }
    for w in water {
        let label = paths.get(w.id.as_str()).cloned().unwrap_or_default();
        // The ripples' normal map is a runtime file of an asset (`<asset id>/<file>`).
        let ripples = &w.water.unreal.ripples;
        let resolves = ripples.rsplit_once('/').is_some_and(|(id, name)| {
            assets.get(id).is_some_and(|a| {
                a.resources
                    .iter()
                    .any(|f| !f.is_source() && f.name() == name)
            })
        });
        if !resolves {
            errors.push(Error::new(
                &label,
                "water.unreal.ripples",
                format!("{ripples} is not a file of an asset"),
            ));
        }
        out.catalogue.push(LandscapeAsset {
            id: w.id,
            name: w.name,
            kind: AssetKind::WaterProfile,
            scenery: None,
            scale: 1.0,
            clearance: 0.0,
            harvesting: None,
            water: Some(w.water),
            terrain: None,
            terrain_images: None,
        });
    }
    out.catalogue.sort_by(|a, b| a.id.cmp(&b.id));
    super::models::validate(&out, errors);
    out
}

/// The hand-made level of detail a file of `asset` is, if it is one.
fn lod_of<'a>(asset: &'a AssetDefinition, file: &AssetFile) -> Option<&'a AuthoredLod> {
    (file.role == FileRole::Geometry && file.index >= 2)
        .then(|| asset.lods.iter().find(|l| l.geometry == file.index))
        .flatten()
}

/// The runtime image of `asset` whose file stem is `stem` (`albedo_2`).
fn image_file<'a>(asset: &'a AssetDefinition, stem: &str) -> Option<&'a AssetFile> {
    asset
        .runtime_files()
        .find(|f| f.is_image() && f.name().rsplit_once('.').is_some_and(|(s, _)| s == stem))
}

/// A model's texture bindings name images of texture assets, at most one binding per
/// material; its levels of detail are further geometry files, each once, with screen
/// sizes on every level or none, shrinking level by level.
fn check_kit(
    asset: &AssetDefinition,
    assets: &BTreeMap<&str, &AssetDefinition>,
    label: &str,
    errors: &mut Vec<Error>,
) {
    let has_geometry = asset
        .resources
        .iter()
        .any(|f| f.role == FileRole::Geometry && f.format == "glb");
    if !asset.textures.is_empty() && !has_geometry {
        errors.push(Error::new(label, "textures", "only a model binds textures"));
    }
    let mut materials = std::collections::BTreeSet::new();
    for (i, binding) in asset.textures.iter().enumerate() {
        let at = format!("textures[{i}]");
        if !materials.insert(binding.material.clone()) {
            let which = binding.material.as_deref().unwrap_or("every material");
            errors.push(Error::new(label, &at, format!("{which} is bound twice")));
        }
        let Some(kit) = assets.get(binding.asset.as_str()) else {
            errors.push(Error::new(
                label,
                &at,
                format!("unknown asset {}", binding.asset),
            ));
            continue;
        };
        if kit.kind != AssetKind::Texture {
            errors.push(Error::new(
                label,
                &at,
                format!("{} is not a texture asset", binding.asset),
            ));
        }
        let slots = binding.slots();
        if slots.iter().next().is_none() {
            errors.push(Error::new(label, &at, "binds no texture"));
        }
        for (slot, stem) in slots.iter() {
            if image_file(kit, stem).is_none() {
                errors.push(Error::new(
                    label,
                    format!("{at}.{slot}"),
                    format!("{} has no image {stem}", binding.asset),
                ));
            }
        }
    }
    if asset.lods.is_empty() {
        return;
    }
    if asset.lods.len() > MAX_AUTHORED_LODS {
        errors.push(Error::new(
            label,
            "lods",
            format!("at most {MAX_AUTHORED_LODS} levels of detail"),
        ));
    }
    let mut seen = std::collections::BTreeSet::new();
    for (i, lod) in asset.lods.iter().enumerate() {
        let at = format!("lods[{i}]");
        let file = asset
            .resources
            .iter()
            .find(|f| f.role == FileRole::Geometry && f.index == lod.geometry);
        if lod.geometry < 2 || file.is_none_or(|f| f.format != "glb") {
            errors.push(Error::new(
                label,
                &at,
                format!(
                    "geometry {} is not a further glb geometry file (index 2 or more)",
                    lod.geometry
                ),
            ));
        }
        if !seen.insert(lod.geometry) {
            errors.push(Error::new(label, &at, "geometry listed twice"));
        }
        if lod
            .screen_size
            .is_some_and(|s| !s.is_finite() || s <= 0.0 || s > 1.0)
        {
            errors.push(Error::new(
                label,
                format!("{at}.screenSize"),
                "a share of the view's height, above 0 and at most 1",
            ));
        }
    }
    let sizes: Vec<f64> = asset.lods.iter().filter_map(|l| l.screen_size).collect();
    if !sizes.is_empty() && sizes.len() != asset.lods.len() {
        errors.push(Error::new(
            label,
            "lods",
            "every level sets screenSize or none does",
        ));
    } else if sizes.windows(2).any(|w| w[1] >= w[0]) {
        errors.push(Error::new(
            label,
            "lods",
            "screenSize shrinks from each level to the next",
        ));
    }
}
