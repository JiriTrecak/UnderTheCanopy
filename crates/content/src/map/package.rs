//! Map packages (`.utcm`, docs/packages.md): a map as a folder (or, later, a zip of one).
//!
//! ```text
//! test-match.utcm/
//! ├─ package.json      id, name, description, version, dependencies (kind "map")
//! ├─ map.json          size, biome, starts, placements, camps, environment, mission
//! │                    (without its script)
//! ├─ scenery.json      {"objects": […]}: placed scenery, in placement order
//! ├─ details.json      {"details": […]}: ground details (D133), when the map has any
//! ├─ patches.json      {"patches": […]}: the editor's patches (D169), when it has any
//! ├─ terrain/          blocks, (shape), (ramps.json) and (outlines.json with
//! │                    blocks-base), what the map is made of (D80, D122, D160,
//! │                    D191), and what they make: heights,
//! │                    water-heights, water-flow and (blocked)
//! │                    (.grid, see [`super::grid`])
//! ├─ mission.lua       the map's script, when it has one
//! ├─ autoplay.lua      a mission's autoplay plan, when it has one (not in the identity)
//! ├─ ui/<name>.json    the map's own interface layouts (docs/ui.md), when it has any
//! └─ preview.webp      the menus' picture
//! ```
//!
//! In memory a map is one [`UtcMap`]; [`load`] assembles it from the package and checks
//! it, [`write`] splits one into a package. A map's painted ground layers are not stored:
//! its biome generates them from the blocks at load (`canopy_scene::generate`), so in
//! memory they start empty.

use super::{
    TerrainData, UtcMap, check,
    grid::{Element, GRID_EXTENSION, Grid},
};
use crate::{
    error::{Error, Errors, parse},
    package::{MANIFEST, Manifest, Package, PackageKind},
};
use serde_json::{Map, Value, json};
use std::path::Path;

pub const MAP_FILE: &str = "map.json";
pub const SCENERY_FILE: &str = "scenery.json";
/// The map's ground details (D133): `{"details": […]}`, absent without any.
pub const DETAILS_FILE: &str = "details.json";
/// The editor's patches (D169): `{"patches": […]}`, absent without any.
pub const PATCHES_FILE: &str = "patches.json";
pub const MISSION_SCRIPT: &str = "mission.lua";
/// A mission's autoplay plan (docs/campaign.md "Autoplay"), outside the map's identity.
pub const AUTOPLAY_SCRIPT: &str = "autoplay.lua";
pub const PREVIEW_FILE: &str = "preview.webp";
/// The map's own interface layouts (D202): `ui/<name>.json`, a mission's only.
pub const INTERFACE_DIR: &str = "ui";
pub const TERRAIN_DIR: &str = "terrain";
/// The map's ramps (D160): `{"ramps": […]}`, absent without any.
pub const RAMPS_FILE: &str = "terrain/ramps.json";
/// The map's outlines (D191): `{"outlines": […]}`, absent without any.
pub const OUTLINES_FILE: &str = "terrain/outlines.json";
/// The base layer under the outlines (D191), present while the map has outlines or rivers.
pub const BLOCKS_BASE_FILE: &str = "terrain/blocks-base.grid";
/// The map's lakes, ramps on outlines, rivers and hills (D191): `{"lakes": […], "ramps":
/// […], "rivers": […], "hills": […]}`, absent without any.
pub const CURVES_FILE: &str = "terrain/curves.json";

/// How many samples a grid file holds along each side.
#[derive(Clone, Copy)]
enum Side {
    /// One per vertex, halo included.
    Vertices,
    /// One per cell, halo included.
    Cells,
    /// One per corner of the shape's steps ([`super::shape::corners`]).
    Corners,
    /// The paint's samples across, one slice of rows per layer ([`super::paint`]).
    Paint,
}

impl Side {
    /// (columns, rows) for `terrain`; `rows` is the paint's own row count.
    fn of(self, terrain: &TerrainData, rows: u32) -> (u32, u32) {
        match self {
            Self::Vertices => (terrain.vertices(), terrain.vertices()),
            Self::Cells => (terrain.span(), terrain.span()),
            Self::Corners => {
                let corners = super::shape::corners(terrain.size) as u32;
                (corners, corners)
            }
            Self::Paint => (super::paint::side(terrain.size) as u32, rows),
        }
    }
}

/// A terrain grid's file in `terrain/` and the field of [`TerrainData`] it fills.
struct GridFile {
    stem: &'static str,
    element: Element,
    side: Side,
    /// Every map has it; an optional grid's file is absent while the map has none.
    required: bool,
    get: fn(&TerrainData) -> Option<&Grid>,
    set: fn(&mut TerrainData, Grid),
}

/// Every grid a map package stores. The blocks (D80, D190) are what the map is made of;
/// heights, water heights and flow are what they make; the rest are painted or sculpted
/// layers a map has when it uses them (D122, D125, D188, D191).
const GRID_FILES: [GridFile; 10] = [
    GridFile {
        stem: "heights",
        element: Element::F32,
        side: Side::Vertices,
        required: true,
        get: |t| Some(&t.heights),
        set: |t, g| t.heights = g,
    },
    GridFile {
        stem: "water-heights",
        element: Element::F32,
        side: Side::Vertices,
        required: true,
        get: |t| Some(&t.water_heights),
        set: |t, g| t.water_heights = g,
    },
    GridFile {
        stem: "water-flow",
        element: Element::Rgba8,
        side: Side::Cells,
        required: true,
        get: |t| Some(&t.water_flow),
        set: |t, g| t.water_flow = g,
    },
    GridFile {
        stem: "blocks",
        element: Element::Rgba8,
        side: Side::Cells,
        required: true,
        get: |t| t.blocks.as_ref(),
        set: |t, g| t.blocks = Some(g),
    },
    GridFile {
        stem: "blocked",
        element: Element::U8,
        side: Side::Cells,
        required: false,
        get: |t| t.blocked.as_ref(),
        set: |t, g| t.blocked = Some(g),
    },
    GridFile {
        stem: "paint",
        element: Element::U8,
        side: Side::Paint,
        required: false,
        get: |t| t.weights.as_ref(),
        set: |t, g| t.weights = Some(g),
    },
    GridFile {
        stem: "walls",
        element: Element::U8,
        side: Side::Cells,
        required: false,
        get: |t| t.walls.as_ref(),
        set: |t, g| t.walls = Some(g),
    },
    GridFile {
        stem: "grass-cover",
        element: Element::U8,
        side: Side::Cells,
        required: false,
        get: |t| t.grass_cover.as_ref(),
        set: |t, g| t.grass_cover = Some(g),
    },
    GridFile {
        stem: "shape",
        element: Element::I16,
        side: Side::Corners,
        required: false,
        get: |t| t.shape.as_ref(),
        set: |t, g| t.shape = Some(g),
    },
    GridFile {
        stem: "blocks-base",
        element: Element::Rgba8,
        side: Side::Cells,
        required: false,
        get: |t| t.blocks_base.as_ref(),
        set: |t, g| t.blocks_base = Some(g),
    },
];

fn grid_path(stem: &str) -> String {
    format!("{TERRAIN_DIR}/{stem}.{GRID_EXTENSION}")
}

/// One grid file of a map package as `terrain` fills it.
pub struct TerrainGrid<'a> {
    /// Its path in the package.
    pub path: String,
    pub element: Element,
    /// Samples across and rows (the paint's rows are its layers' slices stacked).
    pub width: u32,
    pub height: u32,
    /// What `terrain` holds; none where the map has none (its file is absent).
    pub grid: Option<&'a Grid>,
}

/// Every grid file the format knows, as `terrain` fills it, in the order the package
/// lists them.
pub fn terrain_grids(terrain: &TerrainData) -> impl Iterator<Item = TerrainGrid<'_>> {
    GRID_FILES.iter().map(move |file| {
        let grid = (file.get)(terrain);
        let rows = grid.map_or(0, |g| super::paint::Paint::rows(g, terrain.size));
        let (width, height) = file.side.of(terrain, rows);
        TerrainGrid {
            path: grid_path(file.stem),
            element: file.element,
            width,
            height,
            grid,
        }
    })
}

fn read_json(package: &Package, file: &str) -> Result<Value, Error> {
    let label = package.label(file);
    let text = package
        .read_text(file)
        .map_err(|e| Error::new(&label, "", e.to_string()))?;
    serde_json::from_str(&text).map_err(|e| Error::new(&label, "", e.to_string()))
}

/// The list under `key` of the optional document `file`; empty when the package has none.
fn read_list(package: &Package, file: &str, key: &str) -> Result<Value, Error> {
    if !package.is_file(file) {
        return Ok(Value::Array(Vec::new()));
    }
    Ok(read_json(package, file)?
        .get(key)
        .cloned()
        .unwrap_or(Value::Array(Vec::new())))
}

/// `map.json` with what the manifest adds (name, description), checked to be a map in
/// the current format, and `authoring` holding `scene`'s objects, details and patches
/// over a terrain of the map's size with no grids yet.
fn map_document(package: &Package, scene: [Value; 3]) -> Result<Map<String, Value>, Error> {
    let file = package.label(MAP_FILE);
    let mut document = match read_json(package, MAP_FILE)? {
        Value::Object(fields) => fields,
        _ => return Err(Error::new(&file, "", "expected an object")),
    };
    if document.contains_key("terrain") {
        return Err(Error::new(
            &file,
            "terrain",
            "a map keeps its terrain as blocks in terrain/ (D80); this map is in the old format",
        ));
    }
    let size = document.get("size").cloned().unwrap_or(Value::Null);
    document.insert("name".into(), json!(package.manifest.name));
    if !package.manifest.description.is_empty() {
        document.insert("description".into(), json!(package.manifest.description));
    }
    let [objects, details, patches] = scene;
    document.insert(
        "authoring".into(),
        json!({
            "objects": objects,
            "details": details,
            "patches": patches,
            "terrain": {
                "size": size, "heights": "", "waterHeights": "", "waterFlow": "",
                "paint": [],
            },
        }),
    );
    Ok(document)
}

/// Fills `mission` with the package's script, autoplay plan and interface layouts.
fn read_mission_files(package: &Package, mission: &mut Map<String, Value>) -> Result<(), Error> {
    let error = |file: &str, e: std::io::Error| Error::new(&package.label(file), "", e.to_string());
    // A map's players and regions need no script (D198): none is an empty one.
    if package.is_file(MISSION_SCRIPT) {
        let script = package
            .read_text(MISSION_SCRIPT)
            .map_err(|e| error(MISSION_SCRIPT, e))?;
        mission.insert("script".into(), Value::String(script));
    }
    if let Ok(plan) = package.read_text(AUTOPLAY_SCRIPT) {
        mission.insert("autoplay".into(), Value::String(plan));
    }
    if package.is_dir(INTERFACE_DIR) {
        let mut names: Vec<String> = package
            .entries(INTERFACE_DIR)
            .map_err(|e| error(INTERFACE_DIR, e))?
            .into_iter()
            .filter(|(name, dir)| !dir && name.ends_with(".json"))
            .map(|(name, _)| name)
            .collect();
        names.sort();
        let mut layouts = Map::new();
        for file in names {
            let path = format!("{INTERFACE_DIR}/{file}");
            let text = package.read_text(&path).map_err(|e| error(&path, e))?;
            let name = file.trim_end_matches(".json").to_string();
            layouts.insert(name, Value::String(text));
        }
        if !layouts.is_empty() {
            mission.insert("interface".into(), Value::Object(layouts));
        }
    }
    Ok(())
}

/// Reads the package's terrain files into `terrain`: every grid of [`GRID_FILES`] it has,
/// and the ramps, outlines and curves.
fn read_terrain(package: &Package, terrain: &mut TerrainData, errors: &mut Vec<Error>) {
    for grid in &GRID_FILES {
        let file = grid_path(grid.stem);
        if !grid.required && !package.is_file(&file) {
            continue;
        }
        let read = package
            .read_bytes(&file)
            .map_err(|e| e.to_string())
            .and_then(|bytes| {
                let rows = Grid::header(&bytes).map_or(0, |(_, _, rows)| rows);
                let (width, height) = grid.side.of(terrain, rows);
                Grid::from_file(&bytes, grid.element, width, height)
            });
        match read {
            Ok(read) => (grid.set)(terrain, read),
            Err(message) => {
                errors.push(Error::new(&package.label(&file), "", message));
                (grid.set)(terrain, Grid::default());
            }
        }
    }
    let mut document = |file: &str, key: &str| -> Option<Value> {
        read_list(package, file, key)
            .map_err(|error| errors.push(error))
            .ok()
    };
    let (ramps, outlines) = (
        document(RAMPS_FILE, "ramps"),
        document(OUTLINES_FILE, "outlines"),
    );
    if let Some(ramps) = ramps {
        match parse(ramps, &package.label(RAMPS_FILE), "ramps") {
            Ok(ramps) => terrain.ramps = ramps,
            Err(error) => errors.push(error),
        }
    }
    if let Some(outlines) = outlines {
        match parse(outlines, &package.label(OUTLINES_FILE), "outlines") {
            Ok(outlines) => terrain.outlines = outlines,
            Err(error) => errors.push(error),
        }
    }
    if package.is_file(CURVES_FILE) {
        match read_json(package, CURVES_FILE)
            .and_then(|value| parse(value, &package.label(CURVES_FILE), "curves"))
        {
            Ok(curves) => terrain.curves = curves,
            Err(error) => errors.push(error),
        }
    }
}

/// Reads and checks the map package at `dir`.
pub fn load(dir: &Path) -> Result<UtcMap, Errors> {
    let package = Package::open(dir).map_err(|e| Errors(vec![e]))?;
    load_package(&package)
}

/// Reads and checks a map package, through its overlay when it has one (the editor's
/// unsaved documents and grids).
pub fn load_package(package: &Package) -> Result<UtcMap, Errors> {
    if package.manifest.kind != PackageKind::Map {
        return Err(Errors(vec![Error::new(
            &package.label(MANIFEST),
            "kind",
            "not a map package",
        )]));
    }
    let one = |e: Error| Errors(vec![e]);
    let scene = [
        read_json(package, SCENERY_FILE)
            .map_err(one)?
            .get("objects")
            .cloned()
            .unwrap_or(Value::Array(Vec::new())),
        read_list(package, DETAILS_FILE, "details").map_err(one)?,
        read_list(package, PATCHES_FILE, "patches").map_err(one)?,
    ];
    let mut document = map_document(package, scene).map_err(one)?;
    if let Some(Value::Object(mission)) = document.get_mut("mission") {
        read_mission_files(package, mission).map_err(one)?;
    }
    let file = package.label(MAP_FILE);
    let mut map: UtcMap = parse(Value::Object(document), &file, "").map_err(one)?;
    let mut errors = Vec::new();
    check::bases(&map, &file, &mut errors);
    map.expand_bases();
    let terrain = &mut map.authoring.terrain;
    read_terrain(package, terrain, &mut errors);
    if !errors.is_empty() {
        return Err(Errors(errors));
    }
    check::document(&map, &file, &mut errors);
    if errors.is_empty() {
        Ok(map.normalised())
    } else {
        Err(Errors(errors))
    }
}

/// Writes `contents` to `path`, or removes the file when there are none.
fn write_or_remove(path: &Path, contents: Option<Vec<u8>>) -> std::io::Result<()> {
    match contents {
        Some(contents) => std::fs::write(path, contents),
        None => match std::fs::remove_file(path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        },
    }
}

fn pretty(value: &Value) -> Vec<u8> {
    let mut text = serde_json::to_string_pretty(value).expect("maps serialise");
    text.push('\n');
    text.into_bytes()
}

/// `{key: list}` as a document, none for an empty list.
fn listed<T: serde::Serialize>(key: &str, list: &[T]) -> Option<Vec<u8>> {
    (!list.is_empty()).then(|| pretty(&json!({ key: list })))
}

/// Writes `map` as the package `id` into `dir` (created; existing files replaced, files of
/// layers the map no longer has removed).
pub fn write(map: &UtcMap, id: &str, version: &str, dir: &Path) -> std::io::Result<()> {
    let terrain = &map.authoring.terrain;
    if terrain.blocks.is_none() {
        return Err(std::io::Error::other(
            "a map is made of blocks (D80): this one has none",
        ));
    }
    std::fs::create_dir_all(dir.join(TERRAIN_DIR))?;
    let manifest = Manifest {
        format: crate::package::FORMAT,
        id: crate::Id::new(id).map_err(std::io::Error::other)?,
        kind: PackageKind::Map,
        name: map.name.clone(),
        version: version.into(),
        author: String::new(),
        description: map.description.clone().unwrap_or_default(),
        dependencies: [(
            crate::Id::new("base").expect("valid"),
            format!(">={}", env!("CARGO_PKG_VERSION")),
        )]
        .into_iter()
        .collect(),
        license: String::new(),
    };
    std::fs::write(
        dir.join(MANIFEST),
        pretty(&serde_json::to_value(&manifest).expect("manifests serialise")),
    )?;
    let Value::Object(mut document) = serde_json::to_value(map.authored()).expect("maps serialise")
    else {
        unreachable!("a map is an object");
    };
    for key in ["name", "description", "authoring"] {
        document.remove(key);
    }
    if let Some(Value::Object(mission)) = document.get_mut("mission") {
        if let Some(Value::String(script)) = mission.remove("script")
            && !script.is_empty()
        {
            std::fs::write(dir.join(MISSION_SCRIPT), script)?;
        }
        if let Some(Value::String(plan)) = mission.remove("autoplay") {
            std::fs::write(dir.join(AUTOPLAY_SCRIPT), plan)?;
        }
        if let Some(Value::Object(layouts)) = mission.remove("interface") {
            let folder = dir.join(INTERFACE_DIR);
            std::fs::create_dir_all(&folder)?;
            for (name, text) in layouts {
                if let Value::String(text) = text {
                    std::fs::write(folder.join(format!("{name}.json")), text)?;
                }
            }
        }
    }
    std::fs::write(dir.join(MAP_FILE), pretty(&Value::Object(document)))?;
    let scene = &map.authoring;
    std::fs::write(
        dir.join(SCENERY_FILE),
        pretty(&json!({"objects": scene.objects})),
    )?;
    write_or_remove(&dir.join(DETAILS_FILE), listed("details", &scene.details))?;
    write_or_remove(&dir.join(PATCHES_FILE), listed("patches", &scene.patches))?;
    for file in terrain_grids(terrain) {
        let bytes = file
            .grid
            .map(|g| g.to_file(file.element, file.width, file.height));
        write_or_remove(&dir.join(&file.path), bytes)?;
    }
    write_or_remove(&dir.join(RAMPS_FILE), listed("ramps", &terrain.ramps))?;
    write_or_remove(
        &dir.join(OUTLINES_FILE),
        listed("outlines", &terrain.outlines),
    )?;
    write_or_remove(
        &dir.join(CURVES_FILE),
        (!terrain.curves.is_empty()).then(|| pretty(&json!(terrain.curves))),
    )?;
    Ok(())
}

/// What the menus show of a map, read from its package without the terrain.
#[derive(Debug, Clone, PartialEq)]
pub struct MapSummary {
    pub name: String,
    pub size: u32,
    pub description: Option<String>,
    /// Player (1-based) and start cell (x, z).
    pub starts: Vec<(u8, f64, f64)>,
    /// Starts that lock their lobby team (D198): player and team, both 1-based.
    pub teams: Vec<(u8, u8)>,
    pub camps: u32,
    pub sandbox: bool,
    /// A mission map (it has a `mission` section).
    pub mission: bool,
    /// Players (1-based) the map places entities for, sorted.
    pub placed_players: Vec<u8>,
    /// Whether the package has [`PREVIEW_FILE`].
    pub preview: bool,
    /// A mission with an autoplay plan ([`AUTOPLAY_SCRIPT`]).
    pub autoplay: bool,
    /// The choices the map offers before the match (D204), their names in the package's
    /// own text.
    pub options: Vec<SummaryOption>,
}

/// A map option as a lobby shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct SummaryOption {
    pub id: String,
    pub name: String,
    /// Each choice's id and name; the first is the default.
    pub choices: Vec<(String, String)>,
}

/// Reads [`MapSummary`] of the map package at `dir`: its manifest and `map.json`, not the
/// terrain or scenery. The map is checked in full when it is played.
pub fn summary(dir: &Path) -> Result<MapSummary, Errors> {
    let one = |e: Error| Errors(vec![e]);
    let package = Package::open(dir).map_err(one)?;
    let empty = || Value::Array(Vec::new());
    let document = map_document(&package, [empty(), empty(), empty()]).map_err(one)?;
    let mut map: UtcMap =
        parse(Value::Object(document), &package.label(MAP_FILE), "").map_err(one)?;
    map.expand_bases();
    let declared = map
        .mission
        .as_ref()
        .map(|m| m.options.as_slice())
        .unwrap_or_default();
    let options = if declared.is_empty() {
        Vec::new()
    } else {
        let mut errors = Vec::new();
        let text = crate::text::Text::read(
            std::slice::from_ref(&package),
            crate::text::SOURCE_LANGUAGE,
            &mut errors,
        );
        declared
            .iter()
            .map(|o| SummaryOption {
                id: o.id.clone(),
                name: text.text(&o.name).to_string(),
                choices: o
                    .choices
                    .iter()
                    .map(|c| (c.id.clone(), text.text(&c.name).to_string()))
                    .collect(),
            })
            .collect()
    };
    let mut placed_players: Vec<u8> = map
        .entities
        .iter()
        .filter_map(|e| match e.owner {
            crate::placement::Owner::Player(slot) => Some(slot + 1),
            crate::placement::Owner::Nobody => None,
        })
        .collect();
    placed_players.sort_unstable();
    placed_players.dedup();
    let manifest = &package.manifest;
    Ok(MapSummary {
        options,
        name: manifest.name.clone(),
        size: map.size,
        description: (!manifest.description.is_empty()).then(|| manifest.description.clone()),
        starts: map
            .player_starts
            .iter()
            .map(|s| (s.player, s.x, s.z))
            .collect(),
        teams: map
            .player_starts
            .iter()
            .filter_map(|s| Some((s.player, s.team?)))
            .collect(),
        camps: map.camps.len() as u32,
        sandbox: map.sandbox,
        mission: map.mission.is_some(),
        placed_players,
        preview: package.is_file(PREVIEW_FILE),
        autoplay: map.mission.is_some() && package.is_file(AUTOPLAY_SCRIPT),
    })
}
