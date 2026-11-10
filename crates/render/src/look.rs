//! A map's look (D118): a **biome**, what the world is made of, under an **atmosphere**,
//! how it feels, with the map's choices over them.
//!
//! - A biome (`landscape/biomes/<id>.json`, its id the file's name) holds the ground
//!   layers, the water, the floor and forest beyond the map, ground cover, motes, the
//!   block recipe, ambience, and `atmosphere`: the id of its default atmosphere. It may
//!   start as a copy of another biome (`"base": "<biome id>"`) and change only some
//!   fields (objects merge field by field, lists replace, `null` removes), which is how
//!   a data-only biome borrows another's ground generator (`blocks`).
//! - An atmosphere (`landscape/atmospheres/*.json`, id `atmosphere.<name>` inside) holds
//!   the light over the day (a daylight profile, the sun, ambient and fill tints and
//!   strengths), the canopy's dappled shade, the grade, bloom, contact shading, the
//!   volumetric haze and light shafts (`shafts`), the distance haze over the
//!   surroundings (`haze`), the world fog ([`crate::world_fog`]) and a default weather.
//!   Atmospheres are reusable across biomes and layer across packages like other content.
//!
//! Precedence, each over the one before: the biome's default atmosphere → the map's
//! chosen atmosphere (`landscape.environment.atmosphere`, as Warcraft III's custom light
//! environment) → the map's hour and weather (D83; the map's weather replaces the
//! atmosphere's default) → the map's overrides of single fields
//! (`landscape.environment.light`, `grade`, `fog`: merged field by field over the
//! atmosphere, so `{"fog": {"distance": {"color": "#202820"}}}` changes only that
//! colour). An overridden field is final; the hour's palettes and the weather's toning
//! still scale the light the fields describe, as they scale the atmosphere's own. The
//! hour and the weather never change the fog. Later, mission scripts at runtime.

use crate::{
    environment::{
        Ambience, Atmosphere, BiomeConfig, BiomeLight, BlockLook, Bloom, Canopy, ConfigError,
        Contact, DetailSet, ForestConfig, Grade, GrassKind, GroundCover, Hex, LightingConfig,
        Motes, Surroundings, TerrainLayers, read,
    },
    world_fog::Fog,
};
use serde::Deserialize;
use serde_json::Value;
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

/// The base package's atmospheres, relative to the data folder.
pub const ATMOSPHERES_FOLDER: &str = "base/landscape/atmospheres";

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
    #[serde(default)]
    pub shallow_water: Option<String>,
    pub surroundings: SurroundingsFile,
    pub ground_cover: GroundCover,
    #[serde(default)]
    pub motes: Option<Motes>,
    #[serde(default)]
    pub blocks: Option<BlockLook>,
    #[serde(default)]
    pub grass: Vec<GrassKind>,
    /// The ground detail sets it offers (D133): in the file each is a set's id
    /// (`landscape/details/<id>.json` beside the biomes) or a set written out.
    #[serde(default)]
    pub details: Vec<DetailSet>,
    #[serde(default)]
    pub ambience: Option<Ambience>,
}

/// The ground and forest beyond the map's halo.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SurroundingsFile {
    pub floor_texture: String,
    pub floor_color: Hex,
    pub forest: Option<ForestConfig>,
}

/// An atmosphere file: how a place feels.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AtmosphereConfig {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    /// A profile of `config/lighting.json`'s daylight, or its own keys (D124).
    pub daylight: crate::environment::DaylightChoice,
    pub light: BiomeLight,
    pub canopy: Canopy,
    pub grade: Grade,
    /// Disabled (D121) unless given: see [`Bloom`].
    #[serde(default)]
    pub bloom: Option<Bloom>,
    pub contact: Contact,
    /// Volumetric haze and light shafts in canopy openings.
    pub shafts: Atmosphere,
    /// Distance haze over the floor and forest beyond the map.
    pub haze: Haze,
    #[serde(default)]
    pub fog: Option<Fog>,
    /// The weather of maps that set none (a map's `weather.kind`).
    #[serde(default)]
    pub weather: Option<String>,
}

/// Distance haze towards `color` from `start` to `end` metres.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Haze {
    pub color: Hex,
    pub start: f32,
    pub end: f32,
}

/// The look a biome file and an atmosphere make.
pub fn compose(biome: BiomeFile, atmosphere: AtmosphereConfig) -> BiomeConfig {
    BiomeConfig {
        name: biome.name,
        description: biome.description,
        preview: biome.preview,
        daylight: atmosphere.daylight,
        light: atmosphere.light,
        canopy: atmosphere.canopy,
        grade: atmosphere.grade,
        bloom: atmosphere.bloom.unwrap_or(Bloom::OFF),
        contact: atmosphere.contact,
        atmosphere: atmosphere.shafts,
        terrain: biome.terrain,
        water: biome.water,
        shallow_water: biome.shallow_water,
        surroundings: Surroundings {
            floor_texture: biome.surroundings.floor_texture,
            floor_color: biome.surroundings.floor_color,
            haze_color: atmosphere.haze.color,
            haze_start: atmosphere.haze.start,
            haze_end: atmosphere.haze.end,
            forest: biome.surroundings.forest,
        },
        ground_cover: biome.ground_cover,
        motes: biome.motes,
        blocks: biome.blocks,
        grass: biome.grass,
        details: biome.details,
        ambience: biome.ambience,
        fog: atmosphere.fog,
        atmosphere_id: atmosphere.id,
        weather: atmosphere.weather,
    }
}

/// Where looks come from: biome files by id, atmosphere documents (already layered
/// across packages) by id with the file that last authored each.
#[derive(Debug, Clone, Default)]
pub struct Sources {
    pub biomes: BTreeMap<String, PathBuf>,
    pub atmospheres: BTreeMap<String, (String, Value)>,
}

impl Sources {
    /// The base package's biomes and atmospheres under the data folder.
    pub fn base(data: &Path) -> Self {
        let folder = data.join(crate::environment::BIOMES_FOLDER);
        let biomes = std::fs::read_dir(&folder)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| {
                let path = e.path();
                let id = path.file_stem()?.to_str()?.to_owned();
                (path.extension()? == "json").then_some((id, path))
            })
            .collect();
        Self {
            biomes,
            atmospheres: scan_atmospheres(&data.join(ATMOSPHERES_FOLDER)),
        }
    }
}

/// The atmosphere files in `folder` (and below) by their id.
pub fn scan_atmospheres(folder: &Path) -> BTreeMap<String, (String, Value)> {
    let mut out = BTreeMap::new();
    let mut dirs = vec![folder.to_path_buf()];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                dirs.push(path);
            } else if path.extension().is_some_and(|e| e == "json")
                && let Ok(value) = read::<Value>(&path)
                && let Some(id) = value.get("id").and_then(Value::as_str)
            {
                out.insert(id.to_owned(), (path.display().to_string(), value));
            }
        }
    }
    out
}

/// Layers `top` over `base` as packages layer documents: objects merge field by field,
/// anything else (lists included) replaces, `null` removes.
pub fn merge(base: &mut Value, top: Value) {
    match (base, top) {
        (Value::Object(base), Value::Object(top)) => {
            for (key, value) in top {
                if value.is_null() {
                    base.remove(&key);
                } else if let Some(slot) = base.get_mut(&key) {
                    merge(slot, value);
                } else {
                    base.insert(key, value);
                }
            }
        }
        (slot, value) => *slot = value,
    }
}

/// Most biomes in a chain of `base`s.
const MAX_BIOME_BASES: usize = 8;

/// A biome file's document with the biomes it is `base`d on merged under it.
pub fn biome_document(sources: &Sources, biome: &str) -> Result<Value, ConfigError> {
    let file = |id: &str| {
        sources.biomes.get(id).cloned().ok_or_else(|| ConfigError {
            file: format!("landscape/biomes/{id}.json"),
            message: format!("no biome {id:?} in the packages"),
        })
    };
    let first = file(biome)?;
    let error = |message: String| ConfigError {
        file: first.display().to_string(),
        message,
    };
    let mut folders = vec![first.parent().map(Path::to_path_buf).unwrap_or_default()];
    let mut chain = vec![read::<Value>(&first)?];
    while let Some(base) = chain
        .last_mut()
        .and_then(Value::as_object_mut)
        .and_then(|o| o.remove("base"))
    {
        let id = base
            .as_str()
            .ok_or_else(|| error("base must be a biome id".into()))?
            .to_owned();
        if chain.len() > MAX_BIOME_BASES {
            return Err(error(format!(
                "more than {MAX_BIOME_BASES} bases (a cycle?) at {id}"
            )));
        }
        let path = file(&id)?;
        folders.push(path.parent().map(Path::to_path_buf).unwrap_or_default());
        chain.push(read(&path)?);
    }
    let mut document = chain.pop().unwrap_or_default();
    while let Some(top) = chain.pop() {
        merge(&mut document, top);
    }
    // Kit manifests sit beside the biomes (`landscape/kits/`) of the biomes in the chain.
    let kit_folders: Vec<PathBuf> = folders
        .iter()
        .filter_map(|f| f.parent().map(|p| p.join(KITS_FOLDER)))
        .collect();
    resolve_kits(&mut document, &kit_folders).map_err(error)?;
    let detail_folders: Vec<PathBuf> = folders
        .iter()
        .filter_map(|f| f.parent().map(|p| p.join(DETAILS_FOLDER)))
        .collect();
    resolve_details(&mut document, &detail_folders).map_err(error)?;
    Ok(document)
}

/// The folder beside `biomes/` that holds ground detail sets (D133).
const DETAILS_FOLDER: &str = "details";

/// Replaces every set id in a biome's `details` with its set file's document, its `id`
/// the file's name.
fn resolve_details(document: &mut Value, folders: &[PathBuf]) -> Result<(), String> {
    let Some(Value::Array(sets)) = document.get_mut("details") else {
        return Ok(());
    };
    for set in sets.iter_mut() {
        let Some(id) = set.as_str().map(str::to_owned) else {
            continue;
        };
        let file = folders
            .iter()
            .map(|f| f.join(format!("{id}.json")))
            .find(|p| p.is_file())
            .ok_or_else(|| format!("no detail set {id:?} in landscape/details"))?;
        let mut found: Value = read(&file).map_err(|e| e.message)?;
        let Some(fields) = found.as_object_mut() else {
            return Err(format!("{}: expected an object", file.display()));
        };
        fields.insert("id".into(), Value::String(id));
        *set = found;
    }
    Ok(())
}

/// The folder beside `biomes/` that holds cliff kit manifests.
const KITS_FOLDER: &str = "kits";

/// Gives every kit of a biome's walls (`blocks.kit`, `blocks.walls[n].kit`) that names a
/// `manifest` its manifest's pieces when it lists none, and its rock the manifest's `top`
/// colour when it sets none.
fn resolve_kits(document: &mut Value, folders: &[PathBuf]) -> Result<(), String> {
    let Some(blocks) = document.get_mut("blocks") else {
        return Ok(());
    };
    if let Some(kit) = blocks.get_mut("kit") {
        resolve_kit(kit, folders)?;
    }
    if let Some(Value::Array(walls)) = blocks.get_mut("walls") {
        for kit in walls.iter_mut().filter_map(|w| w.get_mut("kit")) {
            resolve_kit(kit, folders)?;
        }
    }
    Ok(())
}

fn resolve_kit(kit: &mut Value, folders: &[PathBuf]) -> Result<(), String> {
    let Some(id) = kit.get("manifest").and_then(Value::as_str) else {
        return Ok(());
    };
    let listed = kit
        .get("pieces")
        .and_then(Value::as_array)
        .is_some_and(|a| !a.is_empty());
    let file = folders
        .iter()
        .map(|f| f.join(format!("{id}.json")))
        .find(|p| p.is_file())
        .ok_or_else(|| format!("no cliff kit manifest {id:?} in landscape/kits"))?;
    let manifest: Value = read(&file).map_err(|e| e.message)?;
    if !listed {
        kit["pieces"] = manifest
            .get("pieces")
            .cloned()
            .ok_or_else(|| format!("{}: no pieces", file.display()))?;
    }
    if let Some(Value::Object(rock)) = kit.get_mut("rock") {
        for key in ["top", "face"] {
            if let Some(value) = manifest.get(key) {
                rock.entry(key).or_insert_with(|| value.clone());
            }
        }
    }
    Ok(())
}

/// An atmosphere's document with the atmospheres it derives from (`"base": "<id>"`,
/// D124: only its differences) merged under it, and its file.
pub fn atmosphere_document(sources: &Sources, id: &str) -> Result<(String, Value), String> {
    let find = |id: &str| {
        sources
            .atmospheres
            .get(id)
            .cloned()
            .ok_or_else(|| format!("unknown atmosphere {id:?}"))
    };
    let (label, first) = find(id)?;
    let mut chain = vec![first];
    while let Some(base) = chain
        .last_mut()
        .and_then(Value::as_object_mut)
        .and_then(|o| o.remove("base"))
    {
        let base = base
            .as_str()
            .ok_or_else(|| format!("{label}: base must be an atmosphere id"))?
            .to_owned();
        if chain.len() > MAX_BIOME_BASES {
            return Err(format!(
                "{label}: more than {MAX_BIOME_BASES} bases (a cycle?) at {base}"
            ));
        }
        chain.push(find(&base)?.1);
    }
    let mut document = chain.pop().unwrap_or_default();
    while let Some(top) = chain.pop() {
        merge(&mut document, top);
    }
    Ok((label, document))
}

/// The fields of an atmosphere a map may override (`landscape.environment`).
pub const OVERRIDES: [&str; 3] = ["light", "grade", "fog"];

/// Reads and checks the look of `biome` under `atmosphere` (the biome's default when
/// `None`), with `overrides` (an object of [`OVERRIDES`]) merged over the atmosphere.
pub fn load(
    sources: &Sources,
    biome: &str,
    atmosphere: Option<&str>,
    overrides: Option<&Value>,
    lighting: &LightingConfig,
) -> Result<BiomeConfig, ConfigError> {
    let _span = tracing::info_span!("look_load", biome).entered();
    let biome_label = sources
        .biomes
        .get(biome)
        .map_or_else(|| biome.to_owned(), |p| p.display().to_string());
    let biome_file: BiomeFile =
        serde_json::from_value(biome_document(sources, biome)?).map_err(|e| ConfigError {
            file: biome_label.clone(),
            message: e.to_string(),
        })?;
    let id = atmosphere.unwrap_or(&biome_file.atmosphere).to_owned();
    let (mut label, mut document) =
        atmosphere_document(sources, &id).map_err(|message| ConfigError {
            file: biome_label.clone(),
            message,
        })?;
    if let Some(overrides) = overrides.and_then(Value::as_object) {
        let picked: serde_json::Map<String, Value> = overrides
            .iter()
            .filter(|(k, _)| OVERRIDES.contains(&k.as_str()))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        if !picked.is_empty() {
            merge(&mut document, Value::Object(picked));
            label.push_str(" with the map's overrides");
        }
    }
    let atmosphere: AtmosphereConfig =
        serde_json::from_value(document).map_err(|e| ConfigError {
            file: label.clone(),
            message: e.to_string(),
        })?;
    let look = compose(biome_file, atmosphere);
    look.validate(lighting).map_err(|message| ConfigError {
        file: format!("{biome_label} under {label}"),
        message,
    })?;
    Ok(look)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_biome_names_its_detail_sets_by_their_files() {
        let folder =
            std::env::temp_dir().join(format!("canopy-look-details-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let set = json!({
            "name": "Test", "albedo": "t/albedo.png", "cells": 2,
            "pieces": [{"name": "slab", "group": "stones", "cell": [0, 0], "size": [0.5, 1]}],
        });
        std::fs::write(folder.join("test.json"), set.to_string()).unwrap();
        let mut written = set.clone();
        written["id"] = json!("own");
        let mut document = json!({"details": ["test", written]});
        resolve_details(&mut document, std::slice::from_ref(&folder)).unwrap();
        let sets: Vec<DetailSet> = serde_json::from_value(document["details"].clone()).unwrap();
        assert_eq!(
            sets.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(),
            ["test", "own"]
        );
        assert_eq!(sets[0].pieces[0].span, [1, 1]);
        assert_eq!(sets[0].relief, None);
        let mut missing = json!({"details": ["absent"]});
        let error = resolve_details(&mut missing, std::slice::from_ref(&folder)).unwrap_err();
        let _ = std::fs::remove_dir_all(&folder);
        assert!(error.contains("absent"), "{error}");
        // A biome without details needs no folder.
        assert!(resolve_details(&mut json!({}), &[]).is_ok());
    }

    #[test]
    fn overrides_merge_field_by_field() {
        let mut atmosphere = json!({
            "light": {"sunTint": "#ffffff", "sunStrength": 1.5},
            "fog": {"distance": {"color": "#3c463c", "start": 0, "end": 100}},
            "haze": {"color": "#000000", "start": 1, "end": 2},
        });
        merge(
            &mut atmosphere,
            json!({
                "light": {"sunStrength": 0.5},
                "fog": {"distance": {"color": "#202820"}, "height": null},
            }),
        );
        assert_eq!(
            atmosphere,
            json!({
                "light": {"sunTint": "#ffffff", "sunStrength": 0.5},
                "fog": {"distance": {"color": "#202820", "start": 0, "end": 100}},
                "haze": {"color": "#000000", "start": 1, "end": 2},
            })
        );
    }
}
