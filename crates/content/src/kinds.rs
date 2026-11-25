//! The kinds of document a package holds (docs/packages.md, D53): one table of every
//! collection, how its elements are stored and the schema of its files. The loader, the
//! schemas ([`crate::schema::of_document`]), which packages a match layers
//! ([`match_packages`]) and the editor's library read it, so a new collection is a row
//! here and its reader in the loader.
//!
//! Nested packages (campaigns, maps) are not document kinds: they are packages of their
//! own, layered by [`match_packages`].

use crate::{
    error::Error,
    package::{Collection, Package},
    schema,
};
use serde_json::Value;
use std::path::Path;

/// The collections of game data, by package folder.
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
    /// Asset folders: each holds `asset.json` and its files.
    pub const ASSETS: Collection = Collection {
        dir: "assets",
        form: Form::Folders(crate::assets::package::ASSET_FILE),
    };
    pub const SCENERY: Collection = Collection::files("scenery");
    pub const WATER: Collection = Collection::files("landscape/water");
    /// Weathers: the motes a map's air holds.
    pub const WEATHER: Collection = Collection::files("landscape/weather");
    /// The Scatter brush's sets (D164).
    pub const SCATTER: Collection = Collection::files("landscape/scatter");
    /// The Patch tool's recipes (D169).
    pub const PATCHES: Collection = Collection::files("landscape/patches");
    /// Atmospheres (D118, D124).
    pub const ATMOSPHERES: Collection = Collection::files("landscape/atmospheres");
    /// Biomes (D118): what a map's world is made of.
    pub const BIOMES: Collection = Collection::named("landscape/biomes");
    /// Ground detail sets (D133) a biome names.
    pub const DETAILS: Collection = Collection::named("landscape/details");
    /// Edge kit manifests a biome's walls name (D193).
    pub const KITS: Collection = Collection::named("landscape/kits");
    /// Campaign packages nested in the base (`crate::campaign`); not layered as game data.
    pub const CAMPAIGNS: Collection = Collection {
        dir: "campaigns",
        form: Form::Packages(crate::package::CAMPAIGN_EXTENSION),
    };
}

use collections::*;

/// Where a package's text library lives (`text/<language>`, D96).
pub const TEXT_DIR: &str = "text";

/// Where script libraries live in a package (D205).
pub const SCRIPTS_DIR: &str = "scripts";

/// A kind of document: its collection and its files' schema.
pub struct DocumentKind {
    pub collection: Collection,
    /// The JSON Schema of the file at `path` below the collection's folder, when its
    /// format has one.
    pub schema: fn(&str) -> Option<Value>,
}

const fn kind(collection: Collection, schema: fn(&str) -> Option<Value>) -> DocumentKind {
    DocumentKind { collection, schema }
}

/// Every kind of document a package may hold, by folder.
pub const KINDS: [DocumentKind; 22] = [
    kind(UNITS, schema::definition),
    kind(BUILDINGS, schema::definition),
    kind(ITEMS, schema::definition),
    kind(RESOURCES, schema::definition),
    kind(BEHAVIORS, schema::none),
    kind(RACES, schema::race),
    kind(RESEARCH, schema::research),
    kind(LOOT_POOLS, schema::loot_pool),
    kind(ABILITIES, schema::ability),
    kind(EFFECTS, schema::effect),
    kind(SOUNDS, schema::sound),
    kind(RULES, schema::rules),
    kind(ASSETS, schema::asset),
    kind(SCENERY, schema::scenery),
    kind(WATER, schema::water),
    kind(WEATHER, schema::weather),
    kind(SCATTER, schema::scatter),
    kind(PATCHES, schema::patch),
    kind(ATMOSPHERES, schema::atmosphere),
    kind(BIOMES, schema::none),
    kind(DETAILS, schema::none),
    kind(KITS, schema::none),
];

/// The kind of the document at `path` (from its package's root) and the path below the
/// kind's folder.
pub fn of_path(path: &str) -> Option<(&'static DocumentKind, &str)> {
    KINDS.iter().find_map(|kind| {
        path.strip_prefix(kind.collection.dir)?
            .strip_prefix('/')
            .map(|rest| (kind, rest))
    })
}

/// Whether `package` holds anything a match plays with: a document of any kind, its own
/// text (a mission's dialogue, D96) or script libraries (D205).
pub fn changes_content(package: &Package) -> bool {
    KINDS.iter().any(|k| package.is_dir(k.collection.dir))
        || package.is_dir(TEXT_DIR)
        || package.is_dir(SCRIPTS_DIR)
}

/// The campaign package folder holding the map package at `map`, when the map is one of
/// its missions (`<campaign>.utcc/missions/<map>.utcm`).
pub fn campaign_of(map: &Path) -> Option<&Path> {
    let missions = map.parent()?;
    let campaign = missions.parent()?;
    (missions.file_name()? == crate::campaign::MISSIONS_DIR
        && campaign
            .extension()
            .is_some_and(|e| e == crate::package::CAMPAIGN_EXTENSION))
    .then_some(campaign)
}

/// The packages a match on `map` layers over the base, in load order: the map's campaign
/// (when the map is its mission) and the map, each only when it changes content. None:
/// the base content plays it.
pub fn layers(campaign: Option<Package>, map: Package) -> Vec<Package> {
    campaign
        .into_iter()
        .chain([map])
        .filter(changes_content)
        .collect()
}

/// The packages a match on the map package folder `map` plays, in load order: the base
/// package of the data folder `data`, then the [`layers`] of the map and the campaign
/// [`campaign_of`] it. One load order for the game, the editor's check and the tools.
pub fn match_packages(data: &Path, map: &Path) -> Result<Vec<Package>, Error> {
    let base = Package::open(&data.join(crate::BASE_DIR))?;
    let campaign = campaign_of(map).map(Package::open).transpose()?;
    let mut order = vec![base];
    order.extend(layers(campaign, Package::open(map)?));
    Ok(order)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mission_names_its_campaign() {
        let mission = Path::new("base/campaigns/one.utcc/missions/first.utcm");
        assert_eq!(
            campaign_of(mission),
            Some(Path::new("base/campaigns/one.utcc"))
        );
        assert_eq!(campaign_of(Path::new("base/maps/skirmish/lake.utcm")), None);
    }

    /// A package at a fresh folder holding empty `folders`.
    fn package(name: &str, folders: &[&str]) -> Package {
        let root = std::env::temp_dir().join(format!("canopy-kinds-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for folder in folders {
            std::fs::create_dir_all(root.join(folder)).unwrap();
        }
        std::fs::write(
            root.join(crate::package::MANIFEST),
            format!(r#"{{"format": 1, "id": "{name}", "kind": "map", "name": "{name}", "version": "1.0.0"}}"#),
        )
        .unwrap();
        Package::open(&root).unwrap()
    }

    #[test]
    fn a_map_with_libraries_art_or_landscape_of_its_own_layers() {
        for own in ["scripts", "assets", "landscape/biomes", "text/en", "units"] {
            let map = package("own", &[own, "terrain"]);
            assert_eq!(layers(None, map).len(), 1, "a map with {own}/ layers");
        }
        let plain = package("plain", &["terrain"]);
        assert!(layers(None, plain.clone()).is_empty());
        let campaign = package("campaign", &["sounds"]);
        let order = layers(Some(campaign), plain);
        assert_eq!(
            order.iter().map(Package::id).collect::<Vec<_>>(),
            ["campaign"]
        );
        for name in ["own", "plain", "campaign"] {
            let _ = std::fs::remove_dir_all(
                std::env::temp_dir().join(format!("canopy-kinds-{name}-{}", std::process::id())),
            );
        }
    }

    #[test]
    fn every_kind_is_found_by_its_folder() {
        for kind in &KINDS {
            let path = format!("{}/x.json", kind.collection.dir);
            let (found, rest) = of_path(&path).expect("a kind");
            assert_eq!(found.collection.dir, kind.collection.dir);
            assert_eq!(rest, "x.json");
        }
        assert!(of_path("unitsx/a.json").is_none());
    }
}
