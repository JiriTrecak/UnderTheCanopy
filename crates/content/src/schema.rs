//! JSON Schemas of the documents as packages store them (docs/editor.md): generated from
//! the content types, then shaped like the files where the loader reshapes them
//! (definitions gain their `kind` from their folder, keyed collections carry their `id`,
//! the rules files are parts of [`Rules`]). The editor builds its forms from them; MCP
//! describes its tools with them.

use crate::{
    abilities::Ability,
    assets::package::{AssetDefinition, SceneryDefinition, WaterFile},
    effects::Effect,
    game::{ActionOverride, Actions, Definition, Experience, LootPool, Race, Research, Rules},
    id::Id,
};
use schemars::{JsonSchema, generate::SchemaSettings};
use serde_json::{Value, json};

fn root<T: JsonSchema>() -> Value {
    SchemaSettings::draft2020_12()
        .into_generator()
        .into_root_schema_for::<T>()
        .to_value()
}

/// `T`'s schema with `id` as its first, required property (keyed collections drop it
/// before typing).
fn with_id<T: JsonSchema>() -> Value {
    let mut schema = root::<T>();
    if let Some(properties) = schema.get_mut("properties").and_then(Value::as_object_mut) {
        let mut ordered = serde_json::Map::new();
        ordered.insert("id".into(), root::<Id>());
        ordered.extend(std::mem::take(properties));
        *properties = ordered;
    }
    require(&mut schema, "id");
    schema
}

fn require(schema: &mut Value, name: &str) {
    let required = schema
        .as_object_mut()
        .expect("an object schema")
        .entry("required")
        .or_insert_with(|| json!([]));
    if let Some(list) = required.as_array_mut()
        && !list.iter().any(|v| v == name)
    {
        list.insert(0, json!(name));
    }
}

fn drop_properties(schema: &mut Value, names: &[&str]) {
    if let Some(properties) = schema.get_mut("properties").and_then(Value::as_object_mut) {
        for name in names {
            properties.shift_remove(*name);
        }
    }
    if let Some(required) = schema.get_mut("required").and_then(Value::as_array_mut) {
        required.retain(|v| !names.iter().any(|n| v == *n));
    }
}

/// A definition file: the folder gives the kind, and `command` carries the definition's
/// command card overrides.
pub(crate) fn definition(_: &str) -> Option<Value> {
    let mut schema = root::<Definition>();
    drop_properties(&mut schema, &["kind"]);
    let mut command = root::<ActionOverride>();
    let target = schema
        .as_object_mut()
        .expect("an object schema")
        .entry("$defs")
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .expect("an object");
    if let Some(defs) = command.get("$defs").and_then(Value::as_object) {
        target.extend(defs.iter().map(|(name, def)| (name.clone(), def.clone())));
    }
    if let Some(object) = command.as_object_mut() {
        object.remove("$defs");
        object.remove("$schema");
    }
    if let Some(properties) = schema.get_mut("properties").and_then(Value::as_object_mut) {
        properties.insert("command".into(), command);
    }
    Some(schema)
}

/// The rule keys assembled from other files, absent from `rules/game.json` and
/// `rules/combat.json`.
const ASSEMBLED_RULES: [&str; 6] = [
    "research",
    "lootPools",
    "races",
    "startingSetup",
    "experience",
    "sounds",
];

/// A rules file: each holds part of [`Rules`] or one of its neighbours.
pub(crate) fn rules(name: &str) -> Option<Value> {
    Some(match name {
        "experience.json" => root::<Experience>(),
        "sounds.json" => root::<crate::sounds::SoundRules>(),
        "commands.json" => {
            let mut schema = root::<Actions>();
            drop_properties(&mut schema, &["overrides"]);
            schema
        }
        "game.json" | "combat.json" => {
            // Each file holds part of the rules: every field is optional here.
            let mut schema = root::<Rules>();
            drop_properties(&mut schema, &ASSEMBLED_RULES);
            if let Some(object) = schema.as_object_mut() {
                object.remove("required");
            }
            schema
        }
        _ => return None,
    })
}

/// An asset folder's `asset.json`; its other files have no schema.
pub(crate) fn asset(path: &str) -> Option<Value> {
    path.ends_with(&format!("/{}", crate::assets::package::ASSET_FILE))
        .then(root::<AssetDefinition>)
}

pub(crate) fn none(_: &str) -> Option<Value> {
    None
}
pub(crate) fn race(_: &str) -> Option<Value> {
    Some(with_id::<Race>())
}
pub(crate) fn research(_: &str) -> Option<Value> {
    Some(with_id::<Research>())
}
pub(crate) fn loot_pool(_: &str) -> Option<Value> {
    Some(with_id::<LootPool>())
}
pub(crate) fn ability(_: &str) -> Option<Value> {
    Some(root::<Ability>())
}
pub(crate) fn effect(_: &str) -> Option<Value> {
    Some(root::<Effect>())
}
pub(crate) fn sound(_: &str) -> Option<Value> {
    Some(root::<crate::sounds::SoundEvent>())
}
pub(crate) fn scenery(_: &str) -> Option<Value> {
    Some(root::<SceneryDefinition>())
}
pub(crate) fn water(_: &str) -> Option<Value> {
    Some(root::<WaterFile>())
}
pub(crate) fn scatter(_: &str) -> Option<Value> {
    Some(root::<crate::scatter::ScatterSet>())
}
pub(crate) fn patch(_: &str) -> Option<Value> {
    Some(root::<crate::patch::PatchRecipe>())
}
pub(crate) fn weather(_: &str) -> Option<Value> {
    Some(root::<crate::look::WeatherFile>())
}
pub(crate) fn atmosphere(_: &str) -> Option<Value> {
    Some(root::<crate::atmosphere::AtmosphereFile>())
}

/// A map package's `map.json`: the map without what the loader fills in from elsewhere
/// (the manifest's name and description, scenery and terrain as authoring data, a
/// mission's Lua scripts).
fn map_file() -> Value {
    let mut schema = root::<crate::map::UtcMap>();
    drop_properties(
        &mut schema,
        &["name", "description", "authoring", "terrain"],
    );
    if let Some(mission) = schema.pointer_mut("/$defs/Mission") {
        drop_properties(mission, &["script", "autoplay"]);
    }
    schema
}

/// The schema of the document at `path` (`/`-separated from its package's root), when the
/// format has one ([`crate::kinds::KINDS`]). A nested package's documents (a campaign's
/// `campaign.json`, a map's `map.json`, a campaign's mission maps) are found by their path
/// within it.
pub fn of_document(path: &str) -> Option<Value> {
    let inner = [".utcm/", ".utcc/"]
        .iter()
        .filter_map(|marker| path.rfind(marker).map(|at| (at, *marker)))
        .max_by_key(|(at, _)| *at);
    if let Some((at, marker)) = inner {
        let rest = &path[at + marker.len()..];
        return match (marker, rest) {
            (".utcm/", crate::map::package::MAP_FILE) => Some(map_file()),
            (".utcc/", crate::campaign::CAMPAIGN_FILE) => Some(root::<crate::campaign::Campaign>()),
            (".utcc/", rest) if rest.starts_with("outlines/") && rest.ends_with(".json") => {
                Some(root::<crate::outline::Outline>())
            }
            _ => None,
        };
    }
    if path == crate::campaign::CAMPAIGN_FILE {
        return Some(root::<crate::campaign::Campaign>());
    }
    let (kind, rest) = crate::kinds::of_path(path)?;
    (kind.schema)(rest)
}

/// The field reference of every document a package may hold (`docs/content-reference.md`,
/// written by `just script-docs`): each kind's file with its fields, then every type the
/// fields name, all from these schemas (the content types' own doc comments), so the
/// reference and what the loader accepts cannot disagree.
pub fn reference() -> String {
    // Kinds of one schema (units, buildings, items, resources) share a section.
    let mut documents: Vec<(Vec<String>, Value)> = Vec::new();
    let mut add = |shown: String, schema: Value| match documents.last_mut() {
        Some((names, last)) if *last == schema => names.push(shown),
        _ => documents.push((vec![shown], schema)),
    };
    for kind in &crate::kinds::KINDS {
        let dir = kind.collection.dir;
        let files: Vec<(String, String)> = match kind.collection.form {
            crate::package::Form::Files | crate::package::Form::Named => {
                vec![(format!("{dir}/<id>.json"), "<id>.json".into())]
            }
            crate::package::Form::Folders(file) => {
                vec![(format!("{dir}/<folder>/{file}"), format!("folder/{file}"))]
            }
            crate::package::Form::Singletons(names) => names
                .iter()
                .map(|n| (format!("{dir}/{n}.json"), format!("{n}.json")))
                .collect(),
            crate::package::Form::Packages(_) => Vec::new(),
        };
        for (shown, rest) in files {
            if let Some(schema) = (kind.schema)(&rest) {
                add(shown, schema);
            }
        }
    }
    for (shown, path) in [
        ("<map>.utcm/map.json", "m.utcm/map.json"),
        ("<campaign>.utcc/campaign.json", "c.utcc/campaign.json"),
        (
            "<campaign>.utcc/outlines/<id>.json",
            "c.utcc/outlines/o.json",
        ),
    ] {
        if let Some(schema) = of_document(path) {
            add(shown.to_string(), schema);
        }
    }
    let mut out = String::from(
        "# Content reference\n\nGenerated from the content types' schemas by `just script-docs`; do not edit. Every document a package may hold, with its fields (**bold** ones are required), then every type they name. How packages layer and override is in [packages.md](packages.md); the map script API is in [scripting-reference.md](scripting-reference.md).\n",
    );
    let mut types: std::collections::BTreeMap<String, Value> = std::collections::BTreeMap::new();
    for (shown, schema) in &documents {
        let shown: Vec<String> = shown.iter().map(|s| format!("`{s}`")).collect();
        out.push_str(&format!("\n## {}\n\n", shown.join(", ")));
        out.push_str(&described(schema));
        for (name, def) in schema
            .get("$defs")
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
        {
            types.entry(name.clone()).or_insert_with(|| def.clone());
        }
    }
    out.push_str("\n## Types\n");
    for (name, def) in &types {
        out.push_str(&format!("\n### {name}\n\n"));
        out.push_str(&described(def));
    }
    out
}

/// A schema as the reference shows it: its description, then its fields as a table, or
/// its variants, or what it is.
fn described(schema: &Value) -> String {
    let mut out = String::new();
    if let Some(doc) = schema.get("description").and_then(Value::as_str) {
        out.push_str(&format!("{}\n\n", one_line(doc)));
    }
    if let Some(properties) = schema.get("properties").and_then(Value::as_object) {
        let required: Vec<&str> = schema
            .get("required")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        out.push_str("| Field | Type | |\n|---|---|---|\n");
        for (name, field) in properties {
            let name = if required.contains(&name.as_str()) {
                format!("**`{name}`**")
            } else {
                format!("`{name}`")
            };
            let doc = field
                .get("description")
                .and_then(Value::as_str)
                .map(one_line)
                .unwrap_or_default();
            out.push_str(&format!(
                "| {name} | {} | {} |\n",
                cell(&type_of(field)),
                cell(&doc)
            ));
        }
        return out;
    }
    let variants = schema
        .get("oneOf")
        .or_else(|| schema.get("anyOf"))
        .and_then(Value::as_array);
    match variants {
        Some(variants) if variants.iter().any(|v| v.get("description").is_some()) => {
            out.push_str("One of:\n\n");
            for v in variants {
                let doc = v
                    .get("description")
                    .and_then(Value::as_str)
                    .map(|d| format!(": {}", one_line(d)))
                    .unwrap_or_default();
                out.push_str(&format!("- {}{doc}\n", type_of(v)));
            }
        }
        _ => out.push_str(&format!("{}\n", type_of(schema))),
    }
    out
}

/// A field's type, as short as it reads: a linked type name, `integer`, `[T]`, `{name: T}`,
/// `"a" | "b"`, `T?` for one that may be null.
fn type_of(schema: &Value) -> String {
    if let Some(name) = schema
        .get("$ref")
        .and_then(Value::as_str)
        .and_then(|r| r.strip_prefix("#/$defs/"))
    {
        return format!("[{name}](#{})", name.to_lowercase());
    }
    if let Some(value) = schema.get("const") {
        return format!("`{value}`");
    }
    if let Some(values) = schema.get("enum").and_then(Value::as_array) {
        let values: Vec<String> = values.iter().map(|v| format!("`{v}`")).collect();
        return values.join(" | ");
    }
    if let Some(options) = schema
        .get("anyOf")
        .or_else(|| schema.get("oneOf"))
        .and_then(Value::as_array)
    {
        let null = options
            .iter()
            .any(|o| o.get("type").and_then(Value::as_str) == Some("null"));
        let shown: Vec<String> = options
            .iter()
            .filter(|o| o.get("type").and_then(Value::as_str) != Some("null"))
            .map(type_of)
            .collect();
        let joined = shown.join(" | ");
        return if null { format!("{joined}?") } else { joined };
    }
    let one = |ty: &str| match ty {
        "array" => format!("[{}]", schema.get("items").map_or("any".into(), type_of)),
        "object" => match schema.get("additionalProperties") {
            Some(Value::Object(_)) => {
                format!("{{name: {}}}", type_of(&schema["additionalProperties"]))
            }
            _ if schema.get("properties").is_some() => {
                let names: Vec<&str> = schema["properties"]
                    .as_object()
                    .into_iter()
                    .flatten()
                    .map(|(k, _)| k.as_str())
                    .collect();
                format!("{{{}}}", names.join(", "))
            }
            _ => "object".into(),
        },
        other => other.to_string(),
    };
    match schema.get("type") {
        Some(Value::String(ty)) => one(ty),
        Some(Value::Array(types)) => {
            let null = types.iter().any(|t| t == "null");
            let shown: Vec<String> = types
                .iter()
                .filter_map(Value::as_str)
                .filter(|t| *t != "null")
                .map(one)
                .collect();
            let joined = shown.join(" | ");
            if null { format!("{joined}?") } else { joined }
        }
        _ => "any".into(),
    }
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Text that sits in a table cell.
fn cell(text: &str) -> String {
    text.replace('|', "\\|")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nested_packages_documents_have_schemas() {
        let map = of_document("maps/test/test-match.utcm/map.json").expect("map.json");
        let properties = map["properties"].as_object().expect("properties");
        assert!(properties.contains_key("size") && properties.contains_key("playerStarts"));
        for filled in ["name", "authoring"] {
            assert!(
                !properties.contains_key(filled),
                "{filled} is filled in by the loader"
            );
        }
        let mission = &map["$defs"]["Mission"]["properties"];
        assert!(mission.get("players").is_some() && mission.get("script").is_none());
        for campaign in ["campaigns/vanguard.utcc/campaign.json", "campaign.json"] {
            assert!(of_document(campaign).expect("campaign")["properties"]["steps"].is_object());
        }
        assert!(of_document("campaigns/vanguard.utcc/missions/founding.utcm/map.json").is_some());
        assert!(of_document("maps/test/test-match.utcm/scenery.json").is_none());
    }

    #[test]
    fn documents_have_file_shaped_schemas() {
        let unit = of_document("units/ants/worker.json").unwrap();
        let properties = unit["properties"].as_object().unwrap();
        assert!(properties.contains_key("command"));
        assert!(!properties.contains_key("kind"));
        let race = of_document("races/ants.json").unwrap();
        assert_eq!(
            race["properties"]
                .as_object()
                .unwrap()
                .keys()
                .next()
                .unwrap(),
            "id"
        );
        assert!(race["required"].as_array().unwrap().contains(&json!("id")));
        let game = of_document("rules/game.json").unwrap();
        assert!(game.get("required").is_none());
        assert!(
            !game["properties"]
                .as_object()
                .unwrap()
                .contains_key("races")
        );
        assert!(of_document("assets/units/knight/asset.json").is_some());
        assert!(of_document("assets/units/knight/data.json").is_none());
        assert!(of_document("behaviors/army.json").is_none());
        // Ids are marked for pickers.
        let ability = of_document("abilities/x.json").unwrap();
        assert!(ability.to_string().contains("canopy-id"));
    }
}
