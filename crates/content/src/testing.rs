//! A complete, valid data folder written from test-owned JSON, for tests in any crate
//! (feature `testing`). Tests never use shipped content ids.

use crate::{Content, Errors};
use serde_json::{Value, json};
use std::path::PathBuf;

/// The files of a data folder. Libraries start empty; tests fill in what they need.
pub struct DataFolder {
    pub game: Value,
    /// `{abilities, presentations}`: abilities with their presentations by id, as the old
    /// library held them (written as one ability file each).
    pub abilities: Value,
    /// Visual effects (one file each).
    pub effects: Value,
    /// Sound events (one file each).
    pub sounds: Value,
    /// Assets as [`asset`] makes them: each an `asset.json` with the scenery of its model,
    /// written as an asset folder with one-byte files and scenery files.
    pub assets: Vec<Value>,
}

impl DataFolder {
    pub fn new(game: Value, assets: Vec<Value>) -> Self {
        Self {
            game,
            abilities: json!({"schemaVersion": 1, "abilities": [], "presentations": []}),
            effects: json!([]),
            sounds: json!([]),
            assets,
        }
    }

    /// Writes the folder to a fresh directory named after `name` (unique per process) and
    /// returns its path: the game document and the assets split into a base package (one
    /// file per element, one folder per asset, as docs/packages.md lays it out).
    pub fn write(&self, name: &str) -> PathBuf {
        // A folder per call: tests of one process may load the same name at once.
        static WRITES: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = WRITES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let root =
            std::env::temp_dir().join(format!("canopy-data-{name}-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let write = |file: &str, bytes: &[u8]| {
            let path = root.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, bytes).unwrap();
        };
        let json = |value: &Value| value.to_string().into_bytes();
        let base =
            |file: &str, value: &Value| write(&format!("{}/{file}", crate::BASE_DIR), &json(value));
        base(
            "package.json",
            &json!({"format": 1, "id": "base", "kind": "base", "name": "Test", "version": "1.0.0"}),
        );
        let assets = Assets::new(&self.assets);
        assets.write(&base, &write);
        let mut game = self.game.clone();
        assets.rename_rules(&mut game);
        let game = &game;
        for set in game["behaviorSets"].as_array().into_iter().flatten() {
            base(
                &format!("behaviors/{}.json", set["id"].as_str().unwrap()),
                set,
            );
        }
        let mut overrides = game["actions"]["overrides"]
            .as_object()
            .cloned()
            .unwrap_or_default();
        for definition in game["definitions"].as_array().into_iter().flatten() {
            let mut d = definition.as_object().unwrap().clone();
            let kind = d
                .remove("kind")
                .and_then(|k| k.as_str().map(str::to_string))
                .unwrap();
            let id = d["id"].as_str().unwrap().to_string();
            let verb = if kind == "building" {
                "build"
            } else {
                "produce"
            };
            if let Some(command) = overrides.remove(&format!("{verb}:{id}")) {
                d.insert("command".into(), command);
            }
            assets.rename_definition(&mut d);
            let folder = match kind.as_str() {
                "unit" => "units",
                "building" => "buildings",
                "item" => "items",
                _ => "resources",
            };
            base(&format!("{folder}/{id}.json"), &Value::Object(d));
        }
        assert!(
            overrides.is_empty(),
            "command overrides without a definition: {overrides:?}"
        );
        let mut commands = game["actions"].as_object().cloned().unwrap_or_default();
        commands.remove("overrides");
        base("rules/commands.json", &Value::Object(commands));
        let mut rules = game["rules"].as_object().cloned().unwrap_or_default();
        for key in ["id", "heroStunDurationPermille"] {
            rules.remove(key);
        }
        let mut split = |key: &str, folder: &str| {
            for (id, value) in rules
                .remove(key)
                .and_then(|v| v.as_object().cloned())
                .unwrap_or_default()
            {
                let mut value = value.as_object().unwrap().clone();
                value.insert("id".into(), Value::String(id.clone()));
                base(&format!("{folder}/{id}.json"), &Value::Object(value));
            }
        };
        split("research", "research");
        split("lootPools", "loot-pools");
        split("races", "races");
        for (id, campaign) in rules
            .remove("campaigns")
            .and_then(|v| v.as_object().cloned())
            .unwrap_or_default()
        {
            base(
                &format!("campaigns/{id}.utcc/package.json"),
                &json!({"format": 1, "id": id, "kind": "campaign", "name": campaign["name"], "version": "1.0.0"}),
            );
            base(
                &format!("campaigns/{id}.utcc/campaign.json"),
                &json!({"race": campaign["race"], "steps": campaign.get("steps").cloned().unwrap_or(json!([]))}),
            );
        }
        let mut combat = serde_json::Map::new();
        for key in [
            "armorTypes",
            "damageTypes",
            "damageMultipliers",
            "armorCoefficient",
        ] {
            if let Some(value) = rules.remove(key) {
                combat.insert(key.into(), value);
            }
        }
        base("rules/combat.json", &Value::Object(combat));
        if let Some(experience) = rules.remove("experience") {
            base("rules/experience.json", &experience);
        }
        // Content without races keeps its one starting setup with the game rules. A fixture
        // need not name the defaults it never uses.
        for (key, default) in [("defaultRace", "test"), ("defaultBiome", "test")] {
            rules.entry(key).or_insert_with(|| json!(default));
        }
        base("rules/game.json", &Value::Object(rules));
        let presentations: Vec<&Value> = self.abilities["presentations"]
            .as_array()
            .into_iter()
            .flatten()
            .collect();
        for ability in self.abilities["abilities"].as_array().into_iter().flatten() {
            let mut a = ability.as_object().unwrap().clone();
            a.remove("schemaVersion");
            if let Some(Value::String(pid)) = a.get("presentation").cloned()
                && let Some(p) = presentations.iter().find(|p| p["id"] == pid.as_str())
            {
                let mut p = p.as_object().unwrap().clone();
                p.remove("schemaVersion");
                p.remove("id");
                a.insert("presentation".into(), Value::Object(p));
            }
            base(
                &format!("abilities/{}.json", a["id"].as_str().unwrap()),
                &Value::Object(a),
            );
        }
        for effect in self.effects.as_array().into_iter().flatten() {
            let mut e = effect.as_object().unwrap().clone();
            e.remove("schemaVersion");
            base(
                &format!("effects/{}.json", e["id"].as_str().unwrap()),
                &Value::Object(e),
            );
        }
        for sound in self.sounds.as_array().into_iter().flatten() {
            base(
                &format!("sounds/{}.json", sound["id"].as_str().unwrap()),
                sound,
            );
        }
        extract_text(&root.join(crate::BASE_DIR));
        root
    }

    pub fn load(&self, name: &str) -> Result<Content, Errors> {
        Content::load(&self.write(name))
    }
}

/// Moves the names and descriptions written into a test package's content files into its
/// text library (`text/en/content.json`, D96), as `tools/text/migrate_content.py` does for
/// shipped packages, so tests keep writing their elements whole.
pub fn extract_text(package: &std::path::Path) {
    use serde_json::Map;
    let mut text = Map::new();
    let read = |path: &std::path::Path| -> Value {
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    };
    let write = |path: &std::path::Path, value: &Value| {
        std::fs::write(path, serde_json::to_string_pretty(value).unwrap()).unwrap()
    };
    fn files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                files(&path, out);
            } else if path.extension().is_some_and(|e| e == "json") {
                out.push(path);
            }
        }
    }
    let mut take = |value: &mut Value, key: &str, fields: &[&str]| {
        if let Some(object) = value.as_object_mut() {
            for field in fields {
                if let Some(string) = object.remove(*field) {
                    text.insert(format!("{key}.{field}"), string);
                }
            }
        }
    };
    for folder in [
        "units",
        "buildings",
        "items",
        "resources",
        "abilities",
        "research",
        "races",
    ] {
        let mut found = Vec::new();
        files(&package.join(folder), &mut found);
        for path in found {
            let mut value = read(&path);
            let Some(id) = value.get("id").and_then(Value::as_str).map(str::to_string) else {
                continue;
            };
            let key = if folder == "races" {
                format!("race.{id}")
            } else {
                id
            };
            take(&mut value, &key, &["name", "description"]);
            write(&path, &value);
        }
    }
    let commands = package.join("rules/commands.json");
    if commands.exists() {
        let mut value = read(&commands);
        for (group, prefix) in [
            ("actions", "command."),
            ("categories", ""),
            ("navigation", "navigation."),
        ] {
            if let Some(Value::Object(entries)) = value.get_mut(group) {
                for (id, entry) in entries.iter_mut() {
                    take(entry, &format!("{prefix}{id}"), &["name", "description"]);
                }
            }
        }
        write(&commands, &value);
    }
    let combat = package.join("rules/combat.json");
    if combat.exists() {
        let mut value = read(&combat);
        for (field, prefix) in [("armorTypes", "armor"), ("damageTypes", "damage")] {
            if let Some(Value::Object(types)) = value.get_mut(field) {
                for (id, entry) in types.iter_mut() {
                    take(entry, &format!("{prefix}.{id}"), &["name"]);
                }
            }
        }
        write(&combat, &value);
    }
    if !text.is_empty() {
        let dir = package.join(crate::text::folder(crate::text::SOURCE_LANGUAGE));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("content.json");
        let mut existing = if path.exists() {
            read(&path).as_object().cloned().unwrap_or_default()
        } else {
            Map::new()
        };
        existing.extend(text);
        write(&path, &Value::Object(existing));
    }
}

/// An asset of `kind` with one-byte `files` (`geometry.glb`, `image_2.png`), its
/// `asset.json` under `"asset"` and the scenery of its model under `"scenery"`. A model is
/// cooked as authored (identity transform).
pub fn asset(id: &str, kind: &str, files: &[&str]) -> Value {
    let resources: Vec<Value> = files
        .iter()
        .map(|file| {
            let (stem, format) = file.rsplit_once('.').expect("<role>[_<index>].<format>");
            let (role, index) = match stem.rsplit_once('_') {
                Some((role, index)) if index.parse::<u32>().is_ok() => {
                    (role, index.parse::<u32>().unwrap())
                }
                _ => (stem, 1),
            };
            json!({"role": role, "index": index, "format": format})
        })
        .collect();
    let mut asset = json!({"id": id, "name": id, "kind": kind, "resources": resources});
    if files.iter().any(|f| f.ends_with(".glb")) {
        asset["transform"] = json!({"scale": 1, "pivot": [0, 0, 0], "up": "Y", "forward": "+Z"});
    }
    json!({"asset": asset, "scenery": []})
}

/// An icon.
pub fn image(id: &str) -> Value {
    asset(id, "icon", &["image.png"])
}

/// A model.
pub fn model(id: &str) -> Value {
    asset(id, "prop", &["geometry.glb"])
}

/// An audio clip.
pub fn audio_clip(id: &str) -> Value {
    asset(id, "audio", &["audio.wav"])
}

/// A model that is also placeable scenery `scenery.<id>-prop` (as resources require);
/// definitions that name the model show the scenery.
pub fn scenery_model(id: &str) -> Value {
    let mut model = model(id);
    model["scenery"] = json!([{"id": format!("scenery.{id}-prop"), "name": "Prop",
        "category": "resource", "type": "prop"}]);
    model
}

/// The assets a [`DataFolder`] writes, and the ids definitions name them by: a model with
/// scenery is shown as its first piece.
struct Assets<'a> {
    assets: &'a [Value],
    shown: std::collections::BTreeMap<String, String>,
}

impl<'a> Assets<'a> {
    fn new(assets: &'a [Value]) -> Self {
        let shown = assets
            .iter()
            .filter_map(|a| {
                let scenery = a["scenery"].get(0)?["id"].as_str()?;
                Some((a["asset"]["id"].as_str()?.to_string(), scenery.to_string()))
            })
            .collect();
        Self { assets, shown }
    }

    fn id(&self, old: &Value) -> Value {
        match old.as_str().and_then(|o| self.shown.get(o)) {
            Some(new) => Value::String(new.clone()),
            None => old.clone(),
        }
    }

    fn rename_definition(&self, d: &mut serde_json::Map<String, Value>) {
        let Some(old) = d.remove("asset") else {
            return;
        };
        d.insert("model".into(), self.id(&old));
        if let Some(icon) = d.get("icon").cloned() {
            d.insert("icon".into(), self.id(&icon));
        }
        if let Some(visuals) = d.get_mut("resourceVisuals") {
            if let Some(variants) = visuals["variants"].as_array_mut() {
                for v in variants.iter_mut() {
                    *v = self.id(v);
                }
            }
            if let Some(stages) = visuals["stages"].as_array_mut() {
                for stage in stages {
                    stage["asset"] = self.id(&stage["asset"]);
                }
            }
        }
    }
    /// Icons and scaffolds the rules name.
    fn rename_rules(&self, game: &mut Value) {
        let rules = &mut game["rules"];
        if rules.get("supplyIcon").is_some() {
            rules["supplyIcon"] = self.id(&rules["supplyIcon"]);
        }
        for key in ["research", "armorTypes"] {
            for v in rules[key]
                .as_object_mut()
                .into_iter()
                .flat_map(|m| m.values_mut())
            {
                v["icon"] = self.id(&v["icon"]);
            }
        }
        for race in rules["races"]
            .as_object_mut()
            .into_iter()
            .flat_map(|m| m.values_mut())
        {
            if let Some(c) = race.get_mut("construction") {
                c["scaffold"] = self.id(&c["scaffold"]);
            }
        }
        let actions = &mut game["actions"];
        for key in ["actions", "categories"] {
            for v in actions[key]
                .as_object_mut()
                .into_iter()
                .flat_map(|m| m.values_mut())
            {
                v["icon"] = self.id(&v["icon"]);
            }
        }
        for v in actions["navigation"]
            .as_object_mut()
            .into_iter()
            .flat_map(|m| m.values_mut())
        {
            v["icon"] = self.id(&v["icon"]);
        }
    }

    fn write(&self, base: &dyn Fn(&str, &Value), write: &dyn Fn(&str, &[u8])) {
        for bundle in self.assets {
            let asset = &bundle["asset"];
            let id = asset["id"].as_str().expect("an asset id");
            for file in asset["resources"].as_array().into_iter().flatten() {
                let file: crate::assets::package::AssetFile =
                    serde_json::from_value(file.clone()).expect("an asset file");
                let name = file.name();
                write(&format!("{}/assets/{id}/{name}", crate::BASE_DIR), &[0]);
            }
            base(&format!("assets/{id}/asset.json"), asset);
            for scenery in bundle["scenery"].as_array().into_iter().flatten() {
                let mut s = scenery.clone();
                s["model"] = json!(id);
                let name = s["id"].as_str().expect("a scenery id").to_string();
                base(&format!("scenery/{name}.json"), &s);
            }
        }
    }
}
