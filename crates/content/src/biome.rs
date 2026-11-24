//! Biomes (D118): what a map's world is made of: its ground layers, water, ground cover,
//! edge recipe, grass, detail sets, ambience and default atmosphere. A biome is
//! `landscape/biomes/<id>.json` (the id its file's name) and layers across packages like
//! every collection; `"base": "<biome id>"` starts it as a copy of another biome.
//!
//! The loader hands every biome on resolved: its bases merged, the detail sets it names
//! by id (`landscape/details/<id>.json`, D133) written out with their ids, and each kit
//! of its walls that names a `manifest` (`landscape/kits/<id>.json`) given its rocks.
//! The renderer reads these documents (`canopy_render::look`) and checks their ranges;
//! it never reads the package folders itself.

use crate::{
    collections::{BIOMES, DETAILS, KITS},
    error::Error,
    load::elements,
    package::Package,
};
use serde_json::Value;
use std::collections::BTreeMap;

/// The biomes of `packages`, resolved, by id; their files are recorded in `files`. Each
/// names an atmosphere of `atmospheres`.
pub(crate) fn read(
    packages: &[Package],
    atmospheres: &BTreeMap<String, Value>,
    files: &mut BTreeMap<String, String>,
    errors: &mut Vec<Error>,
) -> BTreeMap<String, Value> {
    let mut labels = BTreeMap::new();
    let by_id = |collection, labels: &mut BTreeMap<String, String>, errors: &mut Vec<Error>| {
        elements(collection, packages, labels, errors)
            .into_iter()
            .map(|e| (e.id, e.value))
            .collect::<BTreeMap<_, _>>()
    };
    let details = by_id(&DETAILS, &mut labels, errors);
    let kits = by_id(&KITS, &mut labels, errors);
    let mut out = BTreeMap::new();
    for mut element in elements(&BIOMES, packages, &mut labels, errors) {
        let file = element.file.clone();
        files.insert(biome_key(&element.id), file.clone());
        match element.value.get("atmosphere").and_then(Value::as_str) {
            Some(a) if !atmospheres.contains_key(a) => {
                errors.push(Error::new(
                    &file,
                    "atmosphere",
                    format!("unknown atmosphere {a}"),
                ));
            }
            Some(_) => {}
            None => errors.push(Error::new(&file, "atmosphere", "names no atmosphere")),
        }
        let resolved = resolve_details(&mut element.value, &details)
            .and_then(|()| resolve_kits(&mut element.value, &kits));
        if let Err(message) = resolved {
            errors.push(Error::new(&file, "", message));
        }
        out.insert(element.id, element.value);
    }
    out
}

/// The documents looks are made from, without the rest of the content: what tools that
/// load no [`crate::Content`] show (a menu backdrop, an editor stage).
#[derive(Debug, Clone, Default)]
pub struct Looks {
    /// Resolved biomes by id ([`read`]).
    pub biomes: BTreeMap<String, Value>,
    /// Resolved atmospheres by id.
    pub atmospheres: BTreeMap<String, Value>,
    /// Weathers by id.
    pub weathers: BTreeMap<String, crate::look::WeatherFile>,
    /// The file of each, by atmosphere id and [`biome_key`].
    pub files: BTreeMap<String, String>,
    /// The rules' default biome (`rules/game.json` `defaultBiome`).
    pub default_biome: String,
}

impl Looks {
    /// The base package's, in the data folder `data`.
    pub fn base(data: &std::path::Path) -> Result<Self, crate::Errors> {
        let base =
            Package::open(&data.join(crate::BASE_DIR)).map_err(|e| crate::Errors(vec![e]))?;
        let packages = std::slice::from_ref(&base);
        let mut errors = Vec::new();
        let mut files = BTreeMap::new();
        let weathers = crate::look::weather::read(packages, &mut files, &mut errors);
        let atmospheres = crate::atmosphere::read(packages, &mut files, &mut errors);
        let biomes = read(packages, &atmospheres, &mut files, &mut errors);
        let rules = "rules/game.json";
        let default_biome = base
            .read_text(rules)
            .ok()
            .and_then(|text| serde_json::from_str::<Value>(&text).ok())
            .and_then(|rules| rules.get("defaultBiome")?.as_str().map(str::to_owned));
        match default_biome {
            Some(default_biome) if errors.is_empty() => Ok(Self {
                biomes,
                atmospheres,
                weathers,
                files,
                default_biome,
            }),
            None => Err(crate::Errors(vec![Error::new(
                &base.label(rules),
                "defaultBiome",
                "missing",
            )])),
            Some(_) => Err(crate::Errors(errors)),
        }
    }
}

/// The key of biome `id` in [`crate::Content::files`] (biome ids are bare names).
pub fn biome_key(id: &str) -> String {
    format!("{}/{id}", BIOMES.dir)
}

/// Replaces every set id in a biome's `details` with that set's document, its `id` the
/// set's.
fn resolve_details(biome: &mut Value, details: &BTreeMap<String, Value>) -> Result<(), String> {
    let Some(Value::Array(sets)) = biome.get_mut("details") else {
        return Ok(());
    };
    for set in sets.iter_mut() {
        let Some(id) = set.as_str().map(str::to_owned) else {
            continue;
        };
        let mut found = details
            .get(&id)
            .cloned()
            .ok_or_else(|| format!("no detail set {id:?} in {}", DETAILS.dir))?;
        let Some(fields) = found.as_object_mut() else {
            return Err(format!("detail set {id}: expected an object"));
        };
        fields.insert("id".into(), Value::String(id));
        *set = found;
    }
    Ok(())
}

/// Gives every kit of a biome's walls (`blocks.kit`, `blocks.walls[n].kit`) that names a
/// `manifest` its manifest's rocks, and its rock the manifest's `face` grade when it sets
/// none.
fn resolve_kits(biome: &mut Value, kits: &BTreeMap<String, Value>) -> Result<(), String> {
    let Some(blocks) = biome.get_mut("blocks") else {
        return Ok(());
    };
    if let Some(kit) = blocks.get_mut("kit") {
        resolve_kit(kit, kits)?;
    }
    if let Some(Value::Array(walls)) = blocks.get_mut("walls") {
        for kit in walls.iter_mut().filter_map(|w| w.get_mut("kit")) {
            resolve_kit(kit, kits)?;
        }
    }
    Ok(())
}

fn resolve_kit(kit: &mut Value, kits: &BTreeMap<String, Value>) -> Result<(), String> {
    let Some(id) = kit
        .get("manifest")
        .and_then(Value::as_str)
        .map(str::to_owned)
    else {
        return Ok(());
    };
    let manifest = kits
        .get(&id)
        .ok_or_else(|| format!("no edge kit manifest {id:?} in {}", KITS.dir))?;
    if kit.get("rocks").is_none() {
        kit["rocks"] = manifest
            .get("rocks")
            .cloned()
            .ok_or_else(|| format!("edge kit manifest {id}: no rocks"))?;
    }
    if let (Some(Value::Object(rock)), Some(face)) = (kit.get_mut("rock"), manifest.get("face")) {
        rock.entry("face").or_insert_with(|| face.clone());
    }
    Ok(())
}

/// The ids of the detail sets resolved biome `biome` offers.
pub fn detail_sets(biome: &Value) -> impl Iterator<Item = &str> {
    biome["details"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|set| set.get("id").and_then(Value::as_str))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn details_and_kits_are_written_out() {
        let details = BTreeMap::from([(
            "stones".to_string(),
            json!({"name": "Stones", "pieces": []}),
        )]);
        let kits = BTreeMap::from([(
            "rocks".to_string(),
            json!({"rocks": [{"model": "asset.rock"}], "face": "#ffffff"}),
        )]);
        let mut biome = json!({
            "details": ["stones", {"id": "own", "pieces": []}],
            "blocks": {
                "kit": {"manifest": "rocks", "rock": {"face": "#000000"}},
                "walls": [{"kit": {"manifest": "rocks", "rock": {}}}],
            },
        });
        resolve_details(&mut biome, &details).unwrap();
        resolve_kits(&mut biome, &kits).unwrap();
        assert_eq!(detail_sets(&biome).collect::<Vec<_>>(), ["stones", "own"]);
        let kit = &biome["blocks"]["kit"];
        assert_eq!(kit["rocks"][0]["model"], "asset.rock");
        assert_eq!(
            kit["rock"],
            json!({"face": "#000000"}),
            "the biome's own grade wins"
        );
        let wall = &biome["blocks"]["walls"][0]["kit"];
        assert_eq!(
            wall["rock"],
            json!({"face": "#ffffff"}),
            "else the manifest's"
        );
        let mut missing = json!({"details": ["absent"]});
        let error = resolve_details(&mut missing, &details).unwrap_err();
        assert!(error.contains("absent"), "{error}");
    }
}
