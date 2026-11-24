//! Loading the game's content from packages (docs/packages.md, D53): the base package
//! (`base/` in the data folder), and later campaigns, mods and a map layered on top.
//!
//! Every collection is layered across the packages ([`crate::package::layer`]), then the
//! documents are assembled into the typed [`Content`] the simulation reads. Errors name
//! the element's own file.

use crate::{
    abilities::{self, AbilityLibrary},
    assets::{
        self, FileRole,
        landscape::LandscapeAsset,
        package::{AssetDefinition, SceneryDefinition},
    },
    effects::{self, VisualEffect},
    error::{Error, Errors, parse},
    game::{Actions, Definition, Kind, RenderAsset, Rules},
    package::{Collection, Layers, Package, check_order},
    registry,
    text::{SOURCE_LANGUAGE, Text},
};
use serde_json::{Map, Value};
use std::{collections::BTreeMap, path::Path};

/// The base package's folder in the data folder.
pub const BASE_DIR: &str = "base";

/// Collections of game data, by package folder.
pub mod collections {
    use crate::package::{Collection, Form};

    pub const UNITS: Collection = Collection::files("units");
    pub const BUILDINGS: Collection = Collection::files("buildings");
    pub const ITEMS: Collection = Collection::files("items");
    pub const RESOURCES: Collection = Collection::files("resources");
    pub const BEHAVIORS: Collection = Collection::files("behaviors");
    pub const RACES: Collection = Collection::files("races");
    pub const RESEARCH: Collection = Collection::files("research");
    pub const LOOT_POOLS: Collection = Collection::files("loot-pools");
    pub const ABILITIES: Collection = Collection::files("abilities");
    pub const EFFECTS: Collection = Collection::files("effects");
    pub const SOUNDS: Collection = Collection::files("sounds");
    /// One-off rule documents, by name.
    pub const RULES: Collection = Collection {
        dir: "rules",
        form: Form::Singletons(&["game", "combat", "experience", "commands", "sounds"]),
    };
    /// Campaign packages nested in the base (`crate::campaign`); not layered as game data.
    pub const CAMPAIGNS: Collection = Collection {
        dir: "campaigns",
        form: Form::Packages(crate::package::CAMPAIGN_EXTENSION),
    };
}

use collections::*;

/// An element after layering: its id, the file that last authored it and its document.
pub(crate) struct Element {
    pub id: String,
    pub file: String,
    pub value: Value,
}

impl Element {
    /// Parses the document, reporting a mismatch against the element's file.
    pub fn parse<T: serde::de::DeserializeOwned>(self, errors: &mut Vec<Error>) -> Option<T> {
        parse(self.value, &self.file, "")
            .map_err(|e| errors.push(e))
            .ok()
    }
}

/// All gameplay content, resolved and validated. Maps are loaded separately.
#[derive(Debug, Clone)]
pub struct Content {
    /// Sorted by id.
    pub definitions: Vec<Definition>,
    pub rules: Rules,
    pub actions: Actions,
    /// Every asset as its folder authors it ([`assets::package`]), sorted by id.
    pub assets: Vec<AssetDefinition>,
    /// Every piece of placeable scenery as authored, sorted by model, then id.
    pub scenery: Vec<SceneryDefinition>,
    /// How every asset and piece of scenery is drawn, sorted by id; derived from `assets`
    /// and `scenery`.
    pub render_assets: Vec<RenderAsset>,
    /// How each definition is drawn: its model's render asset with the definition's
    /// presentation applied, by definition index.
    pub looks: Vec<RenderAsset>,
    /// Landscape catalogue, sorted by id: scenery, ground textures and water profiles the
    /// map scene is compiled from; derived from `assets`, `scenery` and the water files.
    pub landscape: Vec<LandscapeAsset>,
    /// Sorted by id.
    pub abilities: AbilityLibrary,
    /// Sorted by id.
    pub effects: Vec<VisualEffect>,
    /// Sound events (D97).
    pub sounds: crate::sounds::Sounds,
    /// Every player-facing string in the source language (D96); definitions' names and
    /// descriptions are filled from it.
    pub text: Text,
    /// The file that last authored each element, by element id (definitions, abilities,
    /// effects, races, research, loot pools, behaviour sets) and `rules/<name>`.
    pub files: BTreeMap<String, String>,
    /// Every biome of the packages (`landscape/biomes/<id>.json`, the id its file's
    /// name), by id: the file of the latest package that has it. The renderer reads them.
    pub biomes: BTreeMap<String, std::path::PathBuf>,
    /// Every atmosphere (D118, [`crate::atmosphere`]) by id, its document layered over
    /// the packages; its file is in `files`. The renderer reads them.
    pub atmospheres: BTreeMap<String, Value>,
    /// The Scatter brush's sets (D164, [`crate::scatter`]) by id.
    pub scatter: BTreeMap<String, crate::scatter::ScatterSet>,
    /// The Patch tool's recipes (D169, [`crate::patch`]) by id.
    pub patches: BTreeMap<String, crate::patch::PatchRecipe>,
    /// Script libraries (D205): `scripts/<folders>/<name>.lua` of every package by module
    /// name (`lanes.waves`), the latest package's file winning; map scripts `require` them.
    pub scripts: BTreeMap<String, String>,
    definition_index: BTreeMap<String, usize>,
    /// Render asset index by id.
    asset_index: BTreeMap<String, usize>,
    /// Indexes into `scenery` and `landscape` by id.
    scenery_index: BTreeMap<String, usize>,
    landscape_index: BTreeMap<String, usize>,
    /// Each asset's first runtime image ([`AssetDefinition::image`]) by asset id.
    images: BTreeMap<String, String>,
}

/// Where biomes live in a package.
pub const BIOMES_DIR: &str = "landscape/biomes";

/// Where script libraries live in a package (D205).
pub const SCRIPTS_DIR: &str = "scripts";

/// The script libraries of `packages` by module name: folders join with `.`, names are
/// lowercase letters, digits, `-` and `_`. A later package's library replaces an earlier one.
fn scripts(packages: &[Package], errors: &mut Vec<Error>) -> BTreeMap<String, String> {
    fn walk(
        package: &Package,
        dir: &str,
        module: &str,
        out: &mut BTreeMap<String, String>,
        errors: &mut Vec<Error>,
    ) {
        let mut entries = match package.entries(dir) {
            Ok(entries) => entries,
            Err(e) => {
                errors.push(Error::new(&package.label(dir), "", e.to_string()));
                return;
            }
        };
        entries.sort();
        for (name, is_dir) in entries {
            let path = format!("{dir}/{name}");
            let stem = if is_dir {
                Some(name.as_str())
            } else {
                name.strip_suffix(".lua")
            };
            let Some(stem) = stem.filter(|s| {
                !s.is_empty()
                    && s.chars().all(|c| {
                        c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_'
                    })
            }) else {
                errors.push(Error::new(
                    &package.label(&path),
                    "",
                    "only script libraries (<name>.lua, lowercase) belong here",
                ));
                continue;
            };
            let id = if module.is_empty() {
                stem.to_string()
            } else {
                format!("{module}.{stem}")
            };
            if is_dir {
                walk(package, &path, &id, out, errors);
                continue;
            }
            match package.read_text(&path) {
                Ok(source) => {
                    out.insert(id, source);
                }
                Err(e) => errors.push(Error::new(&package.label(&path), "", e.to_string())),
            }
        }
    }
    let mut out = BTreeMap::new();
    for package in packages {
        if package.is_dir(SCRIPTS_DIR) {
            walk(package, SCRIPTS_DIR, "", &mut out, errors);
        }
    }
    out
}

/// Where atmospheres live in a package.
pub const ATMOSPHERES: Collection = Collection::files("landscape/atmospheres");

/// The atmospheres of `packages`, checked, by id.
fn atmospheres(
    packages: &[Package],
    files: &mut BTreeMap<String, String>,
    errors: &mut Vec<Error>,
) -> BTreeMap<String, Value> {
    let mut out = BTreeMap::new();
    let elements = elements(&ATMOSPHERES, packages, files, errors);
    let raw: BTreeMap<String, Value> = elements
        .iter()
        .map(|e| (e.id.clone(), e.value.clone()))
        .collect();
    for element in elements {
        let (id, file) = (element.id.clone(), element.file.clone());
        // A derived atmosphere (D124) is checked and kept with its bases merged under it.
        let value = match crate::atmosphere::resolve(&raw, &id) {
            Ok(value) => value,
            Err(message) => {
                errors.push(Error::new(&file, "base", message));
                continue;
            }
        };
        let element = Element {
            value: value.clone(),
            ..element
        };
        if let Some(atmosphere) = element.parse::<crate::atmosphere::AtmosphereFile>(errors) {
            if !atmosphere.id.starts_with("atmosphere.") {
                errors.push(Error::new(&file, "id", "must be atmosphere.<name>"));
            }
            for (at, message) in atmosphere.problems() {
                errors.push(Error::new(&file, at, message));
            }
        }
        out.insert(id, value);
    }
    out
}

/// Each biome's atmosphere (or the biome it is based on) exists.
fn check_biomes(
    biomes: &BTreeMap<String, std::path::PathBuf>,
    atmospheres: &BTreeMap<String, Value>,
    errors: &mut Vec<Error>,
) {
    for (id, path) in biomes {
        let file = path.display().to_string();
        let document = match std::fs::read(path)
            .map_err(|e| e.to_string())
            .and_then(|b| serde_json::from_slice::<Value>(&b).map_err(|e| e.to_string()))
        {
            Ok(document) => document,
            Err(e) => {
                errors.push(Error::new(&file, "", e));
                continue;
            }
        };
        let text = |key: &str| document.get(key).and_then(Value::as_str);
        match (text("atmosphere"), text("base")) {
            (Some(a), _) if !atmospheres.contains_key(a) => {
                errors.push(Error::new(
                    &file,
                    "atmosphere",
                    format!("unknown atmosphere {a}"),
                ));
            }
            (None, Some(base)) if !biomes.contains_key(base) => {
                errors.push(Error::new(&file, "base", format!("unknown biome {base}")));
            }
            (None, None) => errors.push(Error::new(
                &file,
                "atmosphere",
                format!("biome {id} names no atmosphere"),
            )),
            _ => {}
        }
    }
}

/// The biome files of `packages` by id (the file's name), later packages first.
fn biome_files(
    packages: &[Package],
    errors: &mut Vec<Error>,
) -> BTreeMap<String, std::path::PathBuf> {
    let mut out = BTreeMap::new();
    for package in packages {
        if !package.is_dir(BIOMES_DIR) {
            continue;
        }
        match package.entries(BIOMES_DIR) {
            Ok(entries) => {
                for (name, is_dir) in entries {
                    match name.strip_suffix(".json") {
                        Some(id) if !is_dir => {
                            out.insert(id.to_string(), package.root.join(BIOMES_DIR).join(&name));
                        }
                        _ => errors.push(Error::new(
                            &package.label(&format!("{BIOMES_DIR}/{name}")),
                            "",
                            "only biome files (<id>.json) belong here",
                        )),
                    }
                }
            }
            Err(e) => errors.push(Error::new(&package.label(BIOMES_DIR), "", e.to_string())),
        }
    }
    out
}

/// Layers `collection` and returns its elements in id order, recording their files.
pub(crate) fn elements(
    collection: &Collection,
    packages: &[Package],
    files: &mut BTreeMap<String, String>,
    errors: &mut Vec<Error>,
) -> Vec<Element> {
    let layers = Layers::build(collection, packages, errors);
    layers
        .elements
        .into_values()
        .map(|layered| {
            let top = layered.top();
            let file = packages[top.package].label(&top.path);
            files.insert(layered.id.clone(), file.clone());
            Element {
                id: layered.id,
                file,
                value: layered.value,
            }
        })
        .collect()
}

/// Text fields an element takes from the library (D96): its name, and its description
/// when it has one.
const NAMED: &[&str] = &["name", "description"];
const NAME_ONLY: &[&str] = &["name"];

/// Fills `fields` of `value` from the text library under `key` (`<key>.name`, …). Text
/// written into the element itself is an error: it belongs in the library. A missing
/// name is an error; a missing description is left to the element's own rules.
fn fill(
    value: &mut Value,
    key: &str,
    fields: &[&str],
    text: &Text,
    file: &str,
    errors: &mut Vec<Error>,
) {
    let Some(object) = value.as_object_mut() else {
        return;
    };
    for field in fields {
        let entry = format!("{key}.{field}");
        if object.contains_key(*field) {
            errors.push(Error::new(
                file,
                *field,
                format!(
                    "text lives in the text library: move it to `{entry}` in text/{SOURCE_LANGUAGE}"
                ),
            ));
            continue;
        }
        match text.get(&entry) {
            Some(string) => {
                object.insert((*field).into(), Value::String(string.to_string()));
            }
            None if *field == "name" => errors.push(Error::new(
                file,
                *field,
                format!("no `{entry}` in text/{SOURCE_LANGUAGE}"),
            )),
            None => {}
        }
    }
}

/// The text library and how an element's id becomes its key.
type Naming<'a> = Option<(&'a Text, fn(&str) -> String)>;

/// A keyed rule map (`research`, `lootPools`, `races`): id → document without its id,
/// with its text filled under `key(id)` when given.
fn keyed(
    collection: &Collection,
    packages: &[Package],
    files: &mut BTreeMap<String, String>,
    errors: &mut Vec<Error>,
    text: Naming,
) -> Value {
    let mut map = Map::new();
    for element in elements(collection, packages, files, errors) {
        let mut value = element.value;
        if let Some((text, key)) = text {
            fill(
                &mut value,
                &key(&element.id),
                NAMED,
                text,
                &element.file,
                errors,
            );
        }
        if let Some(object) = value.as_object_mut() {
            object.remove("id");
        }
        map.insert(element.id, value);
    }
    Value::Object(map)
}

/// The documents of the game data before typing: definitions with their kind, behaviour
/// sets, and the rule and command documents assembled from their files.
struct Source {
    behavior_sets: Vec<Element>,
    definitions: Vec<Element>,
    rules: Value,
    actions: Value,
    abilities: Vec<Element>,
    effects: Vec<Element>,
    sounds: Vec<Element>,
}

fn read_source(
    packages: &[Package],
    text: &Text,
    files: &mut BTreeMap<String, String>,
    errors: &mut Vec<Error>,
) -> Source {
    let mut definitions = Vec::new();
    // Command card overrides live with their definition (`command`).
    let mut overrides = Map::new();
    for (collection, kind, verb) in [
        (UNITS, "unit", "produce"),
        (BUILDINGS, "building", "build"),
        (ITEMS, "item", "produce"),
        (RESOURCES, "resource", "produce"),
    ] {
        for mut element in elements(&collection, packages, files, errors) {
            fill(
                &mut element.value,
                &element.id,
                NAMED,
                text,
                &element.file,
                errors,
            );
            if let Some(object) = element.value.as_object_mut() {
                if let Some(command) = object.remove("command") {
                    overrides.insert(format!("{verb}:{}", element.id), command);
                }
                object.insert("kind".into(), Value::String(kind.into()));
            }
            definitions.push(element);
        }
    }
    definitions.sort_by(|a, b| a.id.cmp(&b.id));

    let mut rule_files: BTreeMap<String, Value> = BTreeMap::new();
    let mut rule_paths = BTreeMap::new();
    for element in elements(&RULES, packages, &mut rule_paths, errors) {
        files.insert(format!("rules/{}", element.id), element.file);
        rule_files.insert(element.id, element.value);
    }
    // Armour and damage types are named in the library (`armor.<type>.name`, …).
    if let Some(combat) = rule_files.get_mut("combat") {
        let file = files.get("rules/combat").cloned().unwrap_or_default();
        for (field, prefix) in [("armorTypes", "armor"), ("damageTypes", "damage")] {
            if let Some(Value::Object(types)) = combat.get_mut(field) {
                for (id, value) in types.iter_mut() {
                    fill(
                        value,
                        &format!("{prefix}.{id}"),
                        NAME_ONLY,
                        text,
                        &file,
                        errors,
                    );
                }
            }
        }
    }
    let mut rules = Map::new();
    for name in ["game", "combat"] {
        if let Some(Value::Object(fields)) = rule_files.remove(name) {
            rules.extend(fields);
        }
    }
    for name in ["experience", "sounds"] {
        if let Some(value) = rule_files.remove(name) {
            rules.insert(name.into(), value);
        }
    }
    rules.insert(
        "research".into(),
        keyed(
            &RESEARCH,
            packages,
            files,
            errors,
            Some((text, |id| id.to_string())),
        ),
    );
    rules.insert(
        "lootPools".into(),
        keyed(&LOOT_POOLS, packages, files, errors, None),
    );
    let races = keyed(
        &RACES,
        packages,
        files,
        errors,
        Some((text, |id| format!("race.{id}"))),
    );
    // The default race's starting setup is also the setup of seats and maps that name no
    // race (`Rules::starting_setup`).
    let default_race = rules
        .get("defaultRace")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if let Some(setup) = races.get(default_race).and_then(|r| r.get("startingSetup")) {
        rules.insert("startingSetup".into(), setup.clone());
    }
    rules.insert("races".into(), races);

    let mut actions = match rule_files.remove("commands") {
        Some(Value::Object(fields)) => fields,
        _ => Map::new(),
    };
    // Commands, categories and navigation entries are named in the library.
    let commands_file = files.get("rules/commands").cloned().unwrap_or_default();
    for (group, prefix) in [
        ("actions", "command."),
        ("categories", ""),
        ("navigation", "navigation."),
    ] {
        if let Some(Value::Object(entries)) = actions.get_mut(group) {
            for (id, value) in entries.iter_mut() {
                fill(
                    value,
                    &format!("{prefix}{id}"),
                    NAMED,
                    text,
                    &commands_file,
                    errors,
                );
            }
        }
    }
    actions.insert("overrides".into(), Value::Object(overrides));

    let mut abilities = elements(&ABILITIES, packages, files, errors);
    for element in &mut abilities {
        fill(
            &mut element.value,
            &element.id,
            NAMED,
            text,
            &element.file,
            errors,
        );
    }
    // A unit names its body class (D102); the rules give the class's radius and spacing.
    let sizes = rules
        .get("bodySizes")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    for element in &mut definitions {
        let Some(dims) = element
            .value
            .get_mut("dimensions")
            .and_then(Value::as_object_mut)
        else {
            continue;
        };
        let Some(size) = dims.get("size").and_then(Value::as_str).map(str::to_string) else {
            continue;
        };
        if dims.contains_key("radius") || dims.contains_key("formationSpacing") {
            errors.push(Error::new(
                &element.file,
                "dimensions",
                format!(
                    "{}: a body class gives the radius and spacing; remove them",
                    element.id
                ),
            ));
            continue;
        }
        match sizes.get(&size).and_then(Value::as_object) {
            Some(class) => {
                for key in ["radius", "formationSpacing"] {
                    if let Some(v) = class.get(key) {
                        dims.insert(key.into(), v.clone());
                    }
                }
            }
            None => errors.push(Error::new(
                &element.file,
                "dimensions",
                format!(
                    "{}: no body class `{size}` in the rules' bodySizes",
                    element.id
                ),
            )),
        }
    }
    Source {
        behavior_sets: elements(&BEHAVIORS, packages, files, errors),
        definitions,
        rules: Value::Object(rules),
        actions: Value::Object(actions),
        abilities,
        effects: elements(&EFFECTS, packages, files, errors),
        sounds: elements(&SOUNDS, packages, files, errors),
    }
}

/// A definition's look: `model` (its model's render asset, when there is one) with the
/// definition's presentation applied; an item (not a currency) without effects of its own
/// takes the rules' `itemEffects` (D90).
fn look(model: Option<&RenderAsset>, d: &Definition, rules: Option<&Rules>) -> RenderAsset {
    let mut look = model.cloned().unwrap_or_else(RenderAsset::empty);
    look.id = d.model.clone();
    if let Some(p) = &d.presentation {
        if p.character.is_some() {
            look.character = p.character.clone();
        }
        if p.health_height.is_some() {
            look.health_height = p.health_height;
        }
        look.projectile = p.projectile.clone();
        look.projectile_socket = p.projectile_socket.clone();
        look.impact_effect = p.impact_effect.clone();
        look.launch_effect = p.launch_effect.clone();
        look.cast_contact = p.cast_contact;
        look.effects = p.effects.clone();
        look.sounds = p.sounds.clone();
    }
    if d.kind == Kind::Item
        && d.currency != Some(true)
        && look.effects.is_none()
        && let Some(rules) = rules.filter(|r| !r.item_effects.is_empty())
    {
        look.effects = Some(rules.item_effects.clone());
    }
    look
}

impl Content {
    /// Reads, resolves and validates the base package of `data` (the folder holding
    /// `base/`). Returns every problem found, not just the first.
    pub fn load(data: &Path) -> Result<Self, Errors> {
        Self::load_with(data, assets::Files::Check)
    }

    /// Loads a packaged game's data: like [`Content::load`], but asset files are not
    /// required on disk, because the cooked pack replaces them.
    pub fn load_packaged(data: &Path) -> Result<Self, Errors> {
        Self::load_with(data, assets::Files::Skip)
    }

    fn load_with(data: &Path, files: assets::Files) -> Result<Self, Errors> {
        let base = Package::open(&data.join(BASE_DIR)).map_err(|e| Errors(vec![e]))?;
        Self::from_packages(&[base], files)
    }

    /// Resolves `packages` in load order (the base first).
    pub fn from_packages(packages: &[Package], asset_files: assets::Files) -> Result<Self, Errors> {
        let mut errors = check_order(packages);
        let content = Self::read(packages, asset_files, &mut errors);
        match content {
            Some(content) if errors.is_empty() => {
                let _span = tracing::info_span!("content_validate").entered();
                registry::validate(&content, &mut errors);
                if errors.is_empty() {
                    Ok(content)
                } else {
                    Err(Errors(errors))
                }
            }
            _ => Err(Errors(errors)),
        }
    }

    fn read(
        packages: &[Package],
        asset_files: assets::Files,
        errors: &mut Vec<Error>,
    ) -> Option<Self> {
        let mut files = BTreeMap::new();
        let text = {
            let _span = tracing::info_span!("content_text").entered();
            Text::read(packages, SOURCE_LANGUAGE, errors)
        };
        // The asset index reads its own files beside the documents; its problems join
        // the others where it was read before.
        let (source, assets_index) = std::thread::scope(|scope| {
            let index = scope.spawn(|| {
                let _span = tracing::info_span!("content_assets").entered();
                let mut errors = Vec::new();
                let index = assets::package::index(packages, asset_files, &mut errors);
                (index, errors)
            });
            let source = {
                let _span = tracing::info_span!("content_source").entered();
                read_source(packages, &text, &mut files, errors)
            };
            let index = index
                .join()
                .unwrap_or_else(|panic| std::panic::resume_unwind(panic));
            (source, index)
        });
        let file = |name: &str| {
            files
                .get(name)
                .cloned()
                .unwrap_or_else(|| format!("{BASE_DIR}/{name}.json"))
        };
        let rules: Option<Rules> = parse(source.rules, &file("rules/game"), "")
            .map_err(|e| errors.push(e))
            .ok();
        let actions: Option<Actions> = parse(source.actions, &file("rules/commands"), "")
            .map_err(|e| errors.push(e))
            .ok();
        let resolve = tracing::info_span!("content_resolve").entered();
        let definitions =
            registry::resolve_definitions(&source.behavior_sets, source.definitions, errors);
        let abilities = abilities::read(source.abilities, &files, errors);
        let effects = effects::read(source.effects, errors);
        drop(resolve);
        let sounds: Vec<crate::sounds::SoundEvent> = source
            .sounds
            .into_iter()
            .filter_map(|e| e.parse(errors))
            .collect();
        let (index, index_errors) = assets_index;
        errors.extend(index_errors);
        let mut render_assets = index.render;
        render_assets.sort_by(|a, b| a.id.cmp(&b.id));
        for pair in render_assets.windows(2) {
            if pair[0].id == pair[1].id {
                errors.push(Error::new(
                    "assets",
                    pair[0].id.as_str(),
                    "an asset and a piece of scenery share this id",
                ));
            }
        }
        let definition_index = definitions
            .iter()
            .enumerate()
            .map(|(i, d)| (d.id.to_string(), i))
            .collect();
        let asset_index = render_assets
            .iter()
            .enumerate()
            .map(|(i, a)| (a.id.to_string(), i))
            .collect();
        let asset_of = |id: &str| {
            render_assets
                .binary_search_by(|a| a.id.as_str().cmp(id))
                .ok()
                .map(|i| &render_assets[i])
        };
        let looks = definitions
            .iter()
            .map(|d| look(asset_of(d.model.as_str()), d, rules.as_ref()))
            .collect();
        let atmospheres = atmospheres(packages, &mut files, errors);
        let biomes = biome_files(packages, errors);
        check_biomes(&biomes, &atmospheres, errors);
        let scatter = crate::scatter::read(packages, &index.scenery, &mut files, errors);
        let patches = crate::patch::read(packages, &index.scenery, &scatter, &mut files, errors);
        let scripts = scripts(packages, errors);
        let by_id = |ids: Vec<&str>| {
            let mut out = BTreeMap::new();
            for (i, id) in ids.into_iter().enumerate() {
                out.entry(id.to_string()).or_insert(i);
            }
            out
        };
        let scenery_index = by_id(index.scenery.iter().map(|s| s.id.as_str()).collect());
        let landscape_index = by_id(index.catalogue.iter().map(|a| a.id.as_str()).collect());
        let images = index
            .assets
            .iter()
            .filter_map(|a| Some((a.id.to_string(), a.image()?)))
            .collect();
        Some(Self {
            definitions,
            rules: rules?,
            actions: actions?,
            looks,
            render_assets,
            landscape: index.catalogue,
            assets: index.assets,
            scenery: index.scenery,
            abilities: abilities?,
            effects: effects?,
            sounds: crate::sounds::Sounds::new(sounds),
            text,
            files,
            biomes,
            atmospheres,
            scatter,
            patches,
            scripts,
            definition_index,
            asset_index,
            scenery_index,
            landscape_index,
            images,
        })
    }

    /// Definition `id`.
    pub fn definition(&self, id: &str) -> Option<&Definition> {
        self.definition_index.get(id).map(|&i| &self.definitions[i])
    }

    /// How asset or piece of scenery `id` is drawn.
    pub fn asset(&self, id: &str) -> Option<&RenderAsset> {
        self.asset_index.get(id).map(|&i| &self.render_assets[i])
    }

    /// Asset `id` as its folder authors it.
    pub fn asset_definition(&self, id: &str) -> Option<&AssetDefinition> {
        assets::package::find(&self.assets, id)
    }

    /// Piece of scenery `id`.
    pub fn scenery_definition(&self, id: &str) -> Option<&SceneryDefinition> {
        self.scenery_index.get(id).map(|&i| &self.scenery[i])
    }

    /// The landscape catalogue's entry `id`: an asset, a piece of scenery, a ground texture
    /// or a water profile.
    pub fn landscape_entry(&self, id: &str) -> Option<&LandscapeAsset> {
        self.landscape_index.get(id).map(|&i| &self.landscape[i])
    }

    /// The piece of scenery a placement of `asset` shows: `asset` itself, or the scenery
    /// of the model asset it names.
    pub fn scenery_id<'a>(&'a self, asset: &'a str) -> &'a str {
        self.landscape_entry(asset)
            .and_then(|a| a.scenery.as_ref())
            .map_or(asset, |s| s.as_str())
    }

    /// The pack entry of asset `id`'s runtime file `role` number `index` (1-based), as
    /// effect layers and sound layers name files.
    pub fn asset_file(&self, id: &str, role: FileRole, index: u32) -> Option<String> {
        self.asset_definition(id)?.entry_of(role, index)
    }

    /// How long the voice of text line `key` speaks (its sound event `sound.<key>`, D97):
    /// the longest of its clips, seconds.
    pub fn voice_seconds(&self, key: &str) -> Option<f64> {
        let event = self.sounds.get(&format!("sound.{key}"))?;
        event
            .clips
            .iter()
            .filter_map(|clip| self.asset_definition(clip.as_str())?.seconds)
            .reduce(f64::max)
    }

    /// The pack entry of asset `id`'s image: an icon's, or any asset's first runtime image
    /// (interface art without a render binding).
    pub fn image_path(&self, id: &str) -> Option<&str> {
        self.asset(id)
            .and_then(|a| a.image.as_deref())
            .or_else(|| self.images.get(id).map(String::as_str))
    }

    /// How definition `id` is drawn: its model with its presentation applied.
    pub fn look(&self, id: &str) -> Option<&RenderAsset> {
        self.definition_index.get(id).map(|&i| &self.looks[i])
    }

    /// How an entity of definition `d` shown as `asset` is drawn: the definition's look
    /// when it shows its own model, else that asset (a placement's appearance, a
    /// depletion stage, a magic form).
    pub fn render_of(&self, d: &Definition, asset: &str) -> Option<&RenderAsset> {
        if asset == d.model.as_str() {
            self.look(d.id.as_str())
        } else {
            self.asset(asset)
        }
    }

    /// Adds definition `d`, or replaces the one with its id, keeping the definitions in id
    /// order with their looks: tools that stage test units of their own (the editor's
    /// ability encounter). It is not checked again.
    pub fn put_definition(&mut self, d: Definition) {
        let asset = self.asset(d.model.as_str()).cloned();
        let shown = look(asset.as_ref(), &d, Some(&self.rules));
        match self
            .definitions
            .binary_search_by(|x| x.id.as_str().cmp(d.id.as_str()))
        {
            Ok(i) => {
                self.definitions[i] = d;
                self.looks[i] = shown;
            }
            Err(i) => {
                self.definitions.insert(i, d);
                self.looks.insert(i, shown);
                self.definition_index = self
                    .definitions
                    .iter()
                    .enumerate()
                    .map(|(i, d)| (d.id.to_string(), i))
                    .collect();
            }
        }
    }

    /// The file that last authored element `id`; the game rules for anything else.
    pub fn file_of(&self, id: &str) -> &str {
        self.files
            .get(id)
            .or_else(|| self.files.get("rules/game"))
            .map_or(BASE_DIR, String::as_str)
    }

    /// The file a validation location points into: `definitions/<id>…`,
    /// `rules.races.<id>…`, `rules.research.<id>…`, `rules.lootPools.<id>…` or an element
    /// id; the game rules for anything else.
    pub fn origin(&self, location: &str) -> &str {
        let rest = [
            "definitions/",
            "rules.races.",
            "rules.research.",
            "rules.lootPools.",
        ]
        .iter()
        .find_map(|p| location.strip_prefix(p))
        .unwrap_or(location);
        // The longest known id the location starts with.
        let mut end = rest.len();
        loop {
            if let Some(file) = self.files.get(&rest[..end]) {
                return file;
            }
            match rest[..end].rfind(['.', '/', ' ', '[']) {
                Some(cut) if cut > 0 => end = cut,
                _ => return self.file_of(""),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A package at a fresh folder holding `files` (path from the root, text).
    fn package(name: &str, kind: &str, files: &[(&str, &str)]) -> Package {
        let root =
            std::env::temp_dir().join(format!("canopy-scripts-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let manifest = format!(
            r#"{{"format": 1, "id": "{name}", "kind": "{kind}", "name": "{name}", "version": "1.0.0"}}"#
        );
        for (path, text) in [("package.json", manifest.as_str())]
            .into_iter()
            .chain(files.iter().copied())
        {
            let path = root.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        Package::open(&root).unwrap()
    }

    #[test]
    fn libraries_are_named_by_folder_and_later_packages_replace_them() {
        let base = package(
            "base",
            "base",
            &[
                ("scripts/lanes/waves.lua", "return 1"),
                ("scripts/score.lua", "return 2"),
                ("scripts/Notes.txt", "no"),
            ],
        );
        let map = package("lanes", "map", &[("scripts/score.lua", "return 3")]);
        let mut errors = Vec::new();
        let found = scripts(&[base, map], &mut errors);
        assert_eq!(
            found.into_iter().collect::<Vec<_>>(),
            [
                ("lanes.waves".to_string(), "return 1".to_string()),
                ("score".to_string(), "return 3".to_string())
            ]
        );
        assert_eq!(errors.len(), 1);
        assert!(errors[0].to_string().contains("only script libraries"));
    }
}
