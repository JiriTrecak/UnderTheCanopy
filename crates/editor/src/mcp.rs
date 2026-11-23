//! The editor's MCP server (docs/editor.md): agents edit the package through the same
//! commands as the editor's own controls, so their changes share the undo history, show
//! at once and save with Cmd+S. `rmcp`'s Streamable HTTP service runs on a thread of its
//! own on loopback (`127.0.0.1`); `rmcp` checks the Host header (loopback only) and every
//! present Origin is refused, and requests must carry the per-install token. Tool calls
//! travel to the editor's thread as [`Call`]s and come back with their answer.

use crate::document::Command;
use bytes::Bytes;
use http_body_util::{BodyExt, Full};
use rmcp::{
    ErrorData, ServerHandler,
    handler::server::wrapper::Parameters,
    model::{CallToolResult, ContentBlock},
    tool, tool_handler, tool_router,
    transport::{
        StreamableHttpServerConfig, StreamableHttpService,
        streamable_http_server::session::local::LocalSessionManager,
    },
};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::Value;
use std::sync::{Arc, mpsc};
use std::time::Duration;

/// The port the server listens on by default.
pub const PORT: u16 = 7431;

/// The port to serve on: `CANOPY_MCP_PORT` when set (several checkouts on one machine
/// each run their own server), otherwise [`PORT`].
pub fn port() -> u16 {
    std::env::var("CANOPY_MCP_PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(PORT)
}

/// What an agent asked for.
#[derive(Debug, Clone)]
pub enum Tool {
    Status,
    List {
        editor: Option<String>,
    },
    Read {
        document: String,
    },
    Schema {
        document: String,
    },
    Edit {
        label: String,
        commands: Vec<Command>,
    },
    Undo,
    Redo,
    Save {
        force: bool,
    },
    Problems,
    Uses {
        id: String,
    },
    Rename {
        document: String,
        new: String,
    },
    MapCreate(MapCreateArgs),
    MapInfo {
        map: String,
    },
    MapPicture {
        map: String,
        scale: Option<u32>,
    },
    MapBlocks(MapBlocksArgs),
    MapRamps(MapRampsArgs),
    MapOutlines(MapOutlinesArgs),
    MapRivers(MapRiversArgs),
    MapHills(MapHillsArgs),
    MapShape(MapShapeArgs),
    MapPaint(MapPaintArgs),
    MapDetails(MapDetailsArgs),
    MapScatter(MapScatterArgs),
    MapPatch(MapPatchArgs),
    MapLights(MapLightsArgs),
    MapPlace(MapPlaceArgs),
    MapConvertBases(MapConvertBasesArgs),
    MapRemove(MapRemoveArgs),
    MapAtmosphere(MapAtmosphereArgs),
    AtmosphereInfo {
        atmosphere: String,
    },
    UnusedAssets,
    Import(ImportArgs),
    Cook,
    MapPreview {
        map: String,
    },
    Encounter(EncounterArgs),
    ImportStarcraft(ImportStarcraftArgs),
    /// The campaign tools (`crate::campaign::tools`).
    Campaign(crate::campaign::tools::Call),
    /// Every sound event of the checked content.
    SoundEvents,
    /// Sound authoring with ElevenLabs (`crate::sound`), answered when it finishes.
    Sound(crate::sound::Call),
    /// Outline pictures (`crate::images`): painted with OpenAI, or looked at.
    Image(crate::images::Call),
    /// Shows a document in its editor, as a click in its library does.
    Open {
        document: String,
    },
    /// Runs a Combat Lab scenario headless (`canopy_sim::lab::Run`).
    LabRun(LabRunArgs),
    /// The repository's skills: the list, or one skill's text.
    Skill {
        name: Option<String>,
    },
    /// A file of the repository's docs or skills, read-only.
    Doc {
        path: String,
    },
}

/// A Combat Lab scenario run to its end (or `ticks`), with the lab's tuning switches.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LabRunArgs {
    /// The scenario: its id (`tower-melee`) or its document (`@labs/tower-melee.lab.json`).
    /// Unsaved edits play.
    pub scenario: String,
    /// Ticks to run (40 a second); the scenario's whole duration when absent.
    pub ticks: Option<u32>,
    /// The melee approach: spots (the game's), direct or ring.
    pub approach: Option<String>,
    /// Fast melee units lead a fleeing target (lab only).
    pub lead: Option<bool>,
}

/// An ability's encounter, headless (the ability stage's take run to its end).
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct EncounterArgs {
    /// The ability's id; its unsaved edits play.
    pub ability: String,
    /// The scene: enemy-single, enemy-group, ally-single, ally-group, fallen-allies,
    /// neutral-camp, empty or self. The ability's own suggestion when absent.
    pub preset: Option<String>,
    /// The unit that casts (a unit definition id); a unit that binds the ability when
    /// absent.
    pub caster: Option<String>,
    /// The unit every target is.
    pub target: Option<String>,
    /// How many targets, 0 to 8.
    pub targets: Option<u32>,
    /// ally, enemy, self or neutral (a camp).
    pub relation: Option<String>,
    /// Cells from the caster to the first target (1 to 30), and between the targets
    /// around it (1 to 8).
    pub distance: Option<f64>,
    pub spacing: Option<f64>,
    pub rank: Option<u32>,
    /// Health at the start, percent.
    pub caster_health: Option<u32>,
    pub target_health: Option<u32>,
    /// The caster's mana at the start (of 1000).
    pub mana: Option<u32>,
    /// Units keep their weapons, move and fight.
    pub combat: Option<bool>,
    /// The targets start as corpses.
    pub fallen: Option<bool>,
    /// Aim at this unit (an entity id from a previous answer's units) instead of the
    /// first target.
    pub unit: Option<u32>,
    /// Aim at this cell `[x, y]` instead of the first target (point abilities).
    pub point: Option<[u32; 2]>,
    /// Stop the caster at this tick (an interruption).
    pub interrupt_at: Option<u32>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct ImportStarcraftArgs {
    /// The StarCraft II map file (.SC2Map or a Battle.net cache .s2ma); omit to list the
    /// melee maps found on this machine.
    pub source: Option<String>,
    /// The new map's id: lowercase words joined by hyphens (`oxide`).
    pub id: Option<String>,
    /// The folder under maps/; `skirmish` by default.
    pub folder: Option<String>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct ImportArgs {
    /// The file to copy in: a glTF binary (.glb) for a model, a PNG for an icon or texture.
    pub source: String,
    /// The new asset's id, starting with `asset.` (`asset.models.units.example`).
    pub id: String,
    pub name: Option<String>,
    /// .glb: unit, creature, building, tree, foliage, prop or bridge. .png: icon,
    /// interface or texture.
    pub kind: String,
    /// The new folder below assets/ (`units/example`).
    pub folder: String,
}

/// A tool call on its way to the editor, with where its answer goes.
pub struct Call {
    pub tool: Tool,
    pub reply: tokio::sync::oneshot::Sender<Result<Value, String>>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct ListArgs {
    /// One editor's elements: maps, units, abilities, effects, buildings, races or assets.
    /// All when absent.
    editor: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct DocumentArgs {
    /// The document's path from the package root, as `list_elements` gives it
    /// (`units/ants/warrior.json`).
    document: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct EditArgs {
    /// What the step does, in a few words; undo shows it.
    label: String,
    /// The changes, applied in order as one undo step: all or nothing. Pointers are JSON
    /// pointers into the document (`/ranks/0/damage`; `""` is the whole document).
    commands: Vec<Command>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct SaveArgs {
    /// Save even when the check finds problems.
    #[serde(default)]
    force: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct UsesArgs {
    /// The id to look for.
    id: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct RenameArgs {
    /// The document of the element to rename.
    document: String,
    /// Its new id.
    new: String,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct MapCreateArgs {
    /// The map's id: lowercase words joined by hyphens (`amber-falls`).
    pub id: String,
    /// Its name in the game's map list.
    pub name: Option<String>,
    /// Cells per side: a multiple of 32 from 128 to 2048. 512 by default.
    pub size: Option<u32>,
    /// A biome of the package (`landscape/biomes/`); the base game's one, enchanted-forest, by default.
    pub biome: Option<String>,
    /// The folder under `maps/`; `skirmish` by default.
    pub folder: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct MapArgs {
    /// The map: its id (`test-match`) or its package path (`maps/test/test-match.utcm`).
    map: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct MapPictureArgs {
    /// The map: its id or its package path.
    map: String,
    /// Pixels per cell, 1 to 4 (default: about 1024 pixels across).
    scale: Option<u32>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct MapBlocksArgs {
    /// The map: its id or its package path.
    pub map: String,
    /// What the block editor's tools do (D80): `flat` (starts the map again as level-1
    /// ground), raise, lower, level, paint, ramp, unramp, cut, uncut, cells, uncells, fill,
    /// round, unround, slope, unslope. Ramps and hills the editor lays are objects now:
    /// map_ramps (D160); ramp and slope here lay the old kinds of blocks the authoring
    /// scripts use.
    /// A block is one cell (D190).
    /// - raise, lower, level, paint: the blocks of the box `from`–`to`, or
    ///   with `points`, those within `radius` metres of that line.
    /// - ramp: stamps a ramp centred on `at`, falling `direction`, `width` cells across
    ///   and `length` cells down its fall (4–64, defaults 16 and 12; a diagonal counts the
    ///   blocks along its edges, each a cell's diagonal). It fits only where the ground beyond
    ///   its top is open and one level higher than the open ground beyond its foot, and
    ///   joins the two; anywhere else it is refused with the reason.
    /// - unramp: takes the ramp at `at` away (its upper half back to its top's level, the
    ///   rest to its foot's).
    /// - round, unround: cuts (or uncuts) the plateaus' turning corners at 45°.
    /// - slope (D128): a natural, walkable hill joining the two levels of the edge the
    ///   stroke `points` crosses (or, with `fill`, inside the outline `points`), its blocks
    ///   within `radius` metres each side; `mode` picks which side gives way. Too narrow a
    ///   stroke is widened to 8 cells across per level (the result's `note` says so); a
    ///   too narrow outline is refused. unslope: levels every hill (slope region) that
    ///   `points` (or the one point `at`) touch, whole, flat at the lower of the levels it
    ///   joined, its sculpted shape cleared (`radius` defaults to 0 there).
    /// - cells, uncells: the blocks within `radius` cells of `points` take `kind`, levels
    ///   kept (uncells: ground); fill: the blocks inside the outline `points`.
    pub op: String,
    /// The area's corners in world cells (x, z); `to` defaults to `from`. Every block (a
    /// cell) the rectangle touches is changed.
    pub from: Option<[f32; 2]>,
    pub to: Option<[f32; 2]>,
    /// A line or outline in world cells (x, z).
    pub points: Option<Vec<[f32; 2]>>,
    /// raise, lower, level, paint, round: the blocks inside the outline `points`
    /// instead of along it.
    pub fill: Option<bool>,
    /// Brush radius in metres (default 6; cells and fill: 1).
    pub radius: Option<f32>,
    /// level: the level (0–15; flat ground is 1, one level is 3 m).
    pub level: Option<u8>,
    /// ramp, unramp: the world point (x, z) the ramp is centred on, or a point on it;
    /// unslope: a point on the hill.
    pub at: Option<[f32; 2]>,
    /// ramp: the way it falls (downhill): n, ne, e, se, s, sw, w or nw (north is z = 0).
    pub direction: Option<String>,
    /// ramp: cells across its fall (4–64, default 16), and along it (4–64, default 12).
    pub width: Option<u8>,
    pub length: Option<u8>,
    /// paint, cells, fill: ground, wall (forest floor), rock, shallow, deep, ice, void (a
    /// bottomless chasm: nothing walks, builds or is drawn there) or none (ground).
    pub kind: Option<String>,
    /// cut: the corner of the block (cell) at `to` nearest this world point is cut away.
    pub corner: Option<[f32; 2]>,
    /// slope: which side of the edge gives way: rise (the lower ground rises, default),
    /// sink (the upper ground sinks) or meet (both, halfway).
    pub mode: Option<String>,
    /// Makes this and later edits in the mirror too, as the editor's Symmetry does:
    /// off, point (half a turn round the middle), x (left–right) or z (top–bottom).
    pub symmetry: Option<String>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct MapOutlinesArgs {
    /// The map: its id or its package path.
    pub map: String,
    /// What the block editor's Outline tool does (D191), each change one undo step that
    /// lays the outlines into the cells again:
    /// - list: the map's outlines, bottom to top, each with its id, points, corners, level,
    ///   kind and settings;
    /// - create: a closed outline through `points` at `level` and of `kind`, on top of the
    ///   others (`sharp` makes points corners; every other point is smooth);
    /// - change: outline `id`'s `points`, `sharp`, `level` or `kind`, the rest kept;
    /// - remove: takes outline `id` away (what lay under it shows again);
    /// - reorder: moves outline `id` to place `to` in the stack (0 the bottom);
    /// - reroll: another seed for the rocks on the stretch of outline `id` from its
    ///   control point `point` to the next;
    /// - skirt: that stretch's walls with their rocks (`skirt` true) or as a plain wall
    ///   under the lip (false);
    /// - add_ramp: a ramp (D160) on outline `id`'s edge `at` a place along it, falling
    ///   straight out of it (`direction` out, a plateau's way down) or into it (in, a
    ///   hollow's way in), `width` and `length` in metres (4–64; 8 m of length a level),
    ///   `cut` metres into the higher side, `edges` straight or natural; it moves with the
    ///   outline's points. Refused with the reason where it cannot stand;
    /// - change_ramp: ramp `ramp` (its index in the outline's `ramps`) of outline `id`
    ///   given any of `at`, `width`, `length`, `cut`, `edges`, `direction`;
    /// - remove_ramp: takes ramp `ramp` of outline `id` away.
    ///
    /// A lake is an outline of kind water: `surface` (metres, free) and `depth` (metres;
    /// wading depth, 0.5 m, or less is shallow) on create or change; without them it is
    /// deep water at its level.
    pub op: String,
    /// change, remove, reorder, reroll, skirt and the ramp ops: the outline's id (from list or
    /// create).
    pub id: Option<String>,
    /// create, change: control points in world metres [x, z], at least 3, a closed loop.
    pub points: Option<Vec<[f32; 2]>>,
    /// create, change: the indices of the points that are sharp corners (none by default:
    /// the curve runs smooth through every point).
    pub sharp: Option<Vec<usize>>,
    /// create, change: the block level inside it, 0-15 (3 m each; flat ground is 1).
    /// Default 2.
    pub level: Option<u8>,
    /// create, change: ground (walkable, default), closed (solid rock), void (a chasm) or
    /// water (a lake).
    pub kind: Option<String>,
    /// create, change of a water outline: the lake's surface (metres, any height) and
    /// depth (metres, over 0 to 12).
    pub surface: Option<f32>,
    pub depth: Option<f32>,
    /// reorder: the outline's place in the stack, 0 the bottom.
    pub to: Option<usize>,
    /// reroll, skirt: the control point (index) its stretch runs from.
    pub point: Option<usize>,
    /// skirt: whether the stretch's walls wear their rocks.
    pub skirt: Option<bool>,
    /// add_ramp, change_ramp: where along the outline, as a share of its length (0–1
    /// from its first point) or a world point [x, z] near its curve.
    pub at: Option<Along>,
    /// change_ramp, remove_ramp: the ramp's index in the outline's `ramps` (from list).
    pub ramp: Option<usize>,
    /// add_ramp, change_ramp: metres across (4–64, default 12) and along its fall (4–64,
    /// default 16).
    pub width: Option<u8>,
    pub length: Option<u8>,
    /// add_ramp, change_ramp: metres of it cut into the higher side (default 0).
    pub cut: Option<u8>,
    /// add_ramp, change_ramp: straight (default) or natural.
    pub edges: Option<String>,
    /// add_ramp, change_ramp: out (down out of the outline, default) or in.
    pub direction: Option<String>,
    /// create (and later changes) make the mirror's twin too, as the editor's Symmetry
    /// does: off, point, x or z.
    pub symmetry: Option<String>,
}

/// A place along a curve: a share of its length (0–1) or a world point near it.
#[derive(Debug, Clone, Copy, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum Along {
    Share(f32),
    Point([f32; 2]),
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct MapRiversArgs {
    /// The map: its id or its package path.
    pub map: String,
    /// A map's rivers (D191), each change one undo step that carves them into the cells
    /// again:
    /// - list: the rivers, each with its id, points, corners and per-point surface, width
    ///   and depth, and where it falls (its waterfalls);
    /// - create: a river through `points` (at least 2 [x, z] in world metres, one end to
    ///   the other) with `surface`, `width` and `depth` per control point (metres; a
    ///   shorter list repeats its last value, one value holds all along); it answers its
    ///   `id`;
    /// - change: river `id`'s `points`, `sharp`, `surface`, `width` or `depth`;
    /// - remove: takes river `id` away (the ground under it shows again).
    ///
    /// The cells within its width take water at the level nearest its surface (shallow
    /// when 0.5 m deep or less), the water's surface and bed sloping along it; it flows
    /// downhill. Where its surface falls faster than a metre a metre it is a waterfall:
    /// two points close together with surfaces a level apart make one.
    pub op: String,
    /// change, remove: the river's id.
    pub id: Option<String>,
    /// create, change: control points in world metres [x, z], at least 2.
    pub points: Option<Vec<[f32; 2]>>,
    /// create, change: the indices of the points that are corners.
    pub sharp: Option<Vec<usize>>,
    /// create, change: the water's surface at each point, metres.
    pub surface: Option<Vec<f32>>,
    /// create, change: its width at each point, metres (1–64; default 6).
    pub width: Option<Vec<f32>>,
    /// create, change: its depth at each point, metres (over 0 to 12; default 1.5).
    pub depth: Option<Vec<f32>>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct MapHillsArgs {
    /// The map: its id or its package path.
    pub map: String,
    /// A map's hills (D191), closed curves raising (or sinking) the sculpted ground inside
    /// them, each change one undo step:
    /// - list: the hills, each with its id, points, corners, height and falloff;
    /// - create: a hill through `points` (at least 3 [x, z] in world metres, a closed
    ///   loop), `height` metres over the ground (±6, below zero a hollow) reached
    ///   `falloff` metres in from its curve (at least 1); it answers its `id`;
    /// - change: hill `id`'s `points`, `sharp`, `height` or `falloff`;
    /// - remove: takes hill `id` away (the shape the brushes made stays).
    ///
    /// Hills add to the shape (D122) and ease out to nothing before water, ice, ramps and
    /// voids; they never change levels, cliffs, pathing or sight.
    pub op: String,
    /// change, remove: the hill's id.
    pub id: Option<String>,
    /// create, change: control points in world metres [x, z], at least 3.
    pub points: Option<Vec<[f32; 2]>>,
    /// create, change: the indices of the points that are corners.
    pub sharp: Option<Vec<usize>>,
    /// create, change: metres over the ground inside (±6; default 2).
    pub height: Option<f32>,
    /// create, change: metres in from the curve to its full height (default 8).
    pub falloff: Option<f32>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct MapRampsArgs {
    /// The map: its id or its package path.
    pub map: String,
    /// What the block editor's Ramp tool and Select's ramp panel do (D160), each change
    /// one undo step that makes the ramp's ground again:
    /// - list: the map's ramps, each with its index and the levels it joins;
    /// - place: lays a ramp near `at`, locked onto the nearest spot on a cliff's edge
    ///   where it fits (its middle within 14 cells of `at`), falling straight out from
    ///   the edge; refused with the reason where none fits;
    /// - change: gives the ramp `index` (or the one under `at`) the `width`, `length`,
    ///   `cut` and `edges` given, the rest kept; refused with the reason;
    /// - remove: takes the ramp `index` (or the one under `at`) away, the cliff as before.
    pub op: String,
    /// place: a world point (x, z) near the cliff's edge; change, remove: a point on the
    /// ramp's ground.
    pub at: Option<[f32; 2]>,
    /// change, remove: the ramp's index in list.
    pub index: Option<usize>,
    /// Cells across (4–64, even, default 12) and along its fall (4–64, default 12; a
    /// diagonal counts cells' diagonals). It needs 8 cells of length per level it climbs.
    pub width: Option<u8>,
    pub length: Option<u8>,
    /// Cells of its length cut into the plateau (0 lies before the cliff, `length` all
    /// in a notch; default 0).
    pub cut: Option<u8>,
    /// straight (hard sides, default) or natural (a hill: sand spilling past its middle,
    /// its foot one smooth line).
    pub edges: Option<String>,
    /// Lays the mirror's twin too (place), as the editor's Symmetry does: off, point, x
    /// or z.
    pub symmetry: Option<String>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct MapShapeArgs {
    /// The map: its id or its package path.
    pub map: String,
    /// What the Shape brushes do to the sculpted ground (D122, D190: a height at every cell corner
    /// over its level, ±6 m; water, ice, ramps and voids stay at their level):
    /// - raise, lower: by `amount` cm along the stroke;
    /// - smooth: towards each corner's neighbours by `strength`;
    /// - flatten: to `height` (metres), or to the surface at the stroke's first point;
    /// - reset: back to the level by `strength`;
    /// - roughen: seeded bumps of up to `amount` cm;
    /// - set: writes `values` (rows of centimetres, z then x) from the corner at `from`.
    pub op: String,
    /// The stroke in world cells (x, z): one point dabs, several draw a line.
    pub points: Option<Vec<[f32; 2]>>,
    /// The brush's radius in metres (default 12).
    pub radius: Option<f32>,
    /// raise, lower, roughen: centimetres at the brush's heart (default 100).
    pub amount: Option<f32>,
    /// smooth, flatten, reset: how far towards the target, 0–1 (default 1).
    pub strength: Option<f32>,
    /// The outer share of the radius over which the brush fades, 0–1 (default 0.6).
    pub falloff: Option<f32>,
    /// flatten: the height in metres (one level is 3 m; flat ground is at 3).
    pub height: Option<f32>,
    /// roughen: its seed.
    pub seed: Option<u64>,
    /// set: the world point (x, z) nearest the first corner written.
    pub from: Option<[f32; 2]>,
    /// set: rows of centimetres, each along x, the rows along z.
    pub values: Option<Vec<Vec<i16>>>,
    /// Makes this and later edits in the mirror too: off, point, x or z.
    pub symmetry: Option<String>,
}

/// The Ground brush's tool (D188): a soil's weight painted on the ground as one undo step.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct MapPaintArgs {
    /// The map: its id or its package path.
    pub map: String,
    /// `list` answers the biome's soils (each `layer` index, name and texture); anything
    /// else (or none) paints.
    pub op: Option<String>,
    /// The soil painted: its layer index from `list` (0 the base) or its texture id or
    /// name ("asset.terrain.moss", "Moss"). Not needed with `erase`.
    pub layer: Option<Value>,
    /// The stroke in world metres (x, z): one point dabs, several draw a line.
    pub points: Option<Vec<[f32; 2]>>,
    /// Paints inside this polygon (world metres) instead of along `points`.
    pub fill: Option<Vec<[f32; 2]>>,
    /// The brush's radius in metres (default 3).
    pub radius: Option<f32>,
    /// How much of the soil one pass lays, 0–1 (default 0.5); the other soils give way by
    /// as much.
    pub strength: Option<f32>,
    /// The outer share of the radius over which the brush fades, 0–1 (default 0.6).
    pub falloff: Option<f32>,
    /// Breaks the paint into flecks, 0–1 (default 0: solid), as the Speckle preset does.
    pub noise: Option<f32>,
    /// Takes every soil back towards the base, as Shift does.
    pub erase: Option<bool>,
    /// Makes this and later edits in the mirror too: off, point, x or z.
    pub symmetry: Option<String>,
}

/// One ground detail `map_details` places exactly.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct MapDetailItem {
    /// The piece's name in the set.
    pub piece: String,
    /// World cells.
    pub x: f64,
    pub z: f64,
    /// Its turn in degrees (default 0).
    pub yaw: Option<f64>,
    /// Metres across (default: the middle of the piece's own range).
    pub size: Option<f64>,
}

/// The Detail brush's tool (D133): ground details laid and taken away as one undo step.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct MapDetailsArgs {
    /// The map: its id or its package path.
    pub map: String,
    /// - list: the detail sets of the map's biome (their groups, each piece's name and
    ///   range of sizes in metres) and how many details the map holds;
    /// - scatter: lays `pick` along the stroke `points` as the Detail brush does (a
    ///   `radius` under 0.25 lays one piece at the first point, turned towards the last);
    /// - place: lays `items` exactly where they say;
    /// - erase: takes away what lies within `radius` of the stroke `points`: `pick`'s
    ///   kind, or every detail without one.
    pub op: String,
    /// The detail set (default: the biome's first).
    pub set: Option<String>,
    /// scatter: a group (its pieces mixed) or one piece by name. erase: only that group.
    pub pick: Option<String>,
    /// The stroke in world cells (x, z): one point dabs, several draw a line.
    pub points: Option<Vec<[f32; 2]>>,
    /// The brush's radius in metres (default 2, at most 12 when scattering).
    pub radius: Option<f32>,
    /// scatter: how much of the ground under the brush the pieces cover, 0–1 (default
    /// 0.2; pebble trails 0.1–0.3, a paved patch 0.6).
    pub density: Option<f32>,
    /// scatter: the pieces' size against their own (default 1).
    pub size: Option<f32>,
    /// scatter: how much of each piece's own range of sizes is used, 0–1 (default 1).
    pub vary: Option<f32>,
    /// scatter: how far a piece turns from the stroke's direction, degrees either way
    /// (default 180: any way).
    pub turn: Option<f32>,
    /// scatter: its seed (default 1): the same call lays the same details.
    pub seed: Option<u64>,
    /// place: the details.
    pub items: Option<Vec<MapDetailItem>>,
    /// scatter, erase: makes this and later edits in the mirror too: off, point, x or z.
    pub symmetry: Option<String>,
}

/// The Scatter brush's tool (D164): a scatter set's scenery laid along a stroke at a
/// density, or the set's pieces taken away, as one undo step.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct MapScatterArgs {
    /// The map: its id or its package path.
    pub map: String,
    /// - list: the scatter sets (`landscape/scatter/`) and their pieces;
    /// - scatter: lays `set` along the stroke `points` as the Scatter brush does;
    /// - erase: takes the set's pieces within `radius` of the stroke away.
    pub op: String,
    /// The scatter set's id (`scatter.clover`), or its name.
    pub set: Option<String>,
    /// The stroke in world cells (x, z): one point dabs a circle, several draw a line.
    pub points: Option<Vec<[f32; 2]>>,
    /// The brush's radius in metres (default 6, at most 32).
    pub radius: Option<f32>,
    /// How much of the ground under the brush the pieces' footprints cover, 0–1 (default
    /// 0.5; pieces keep apart, so above about 0.6 adds little).
    pub density: Option<f32>,
    /// Where it lays: area (anywhere, the default), rim (the upper side of a cliff's
    /// edge), foot (a cliff's foot), bank (beside water). Nothing lays on water.
    pub mode: Option<String>,
    /// rim, foot, bank: how far from the edge, cells (1–8, default 3).
    pub reach: Option<f32>,
    /// The scale range [smallest, largest] for every piece (default: each piece's own range,
    /// else the set's, 0.7–1.3 unless it says).
    pub scale: Option<[f32; 2]>,
    /// Its seed (default 1): the same call lays the same pieces.
    pub seed: Option<u64>,
    /// Makes this and later edits in the mirror too: off, point, x or z.
    pub symmetry: Option<String>,
}

/// The Patch tool's tool (D169): a map's procedural patches, each one object whose
/// recipe lays scenery and soft ground by distance from its edge; one undo step each.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct MapPatchArgs {
    /// The map: its id or its package path.
    pub map: String,
    /// - list: the recipes (`landscape/patches/`) and the map's patches;
    /// - create: a new patch of `recipe`, its outline brushed along `points` with
    ///   `radius` (one point: a round patch) or given as `outline`;
    /// - edit: patch `id` with a new `recipe`, `density`, `seed` or `outline`, a stroke
    ///   brushed onto it (`points`, `radius`; `cut` takes it out) or `move` [dx, dz];
    ///   it is made again;
    /// - delete: patch `id` and everything it made.
    pub op: String,
    /// edit, delete: the patch's id (list names them).
    pub id: Option<String>,
    /// create, edit: the recipe's id (`patch.forest-grove`) or name.
    pub recipe: Option<String>,
    /// create, edit: its density against its recipe, 0.1–3 (default 1).
    pub density: Option<f64>,
    /// create, edit: its seed (create's default 1): the same patch makes the same pieces.
    pub seed: Option<u64>,
    /// create, edit: a stroke in world cells (x, z) the brush goes along.
    pub points: Option<Vec<[f32; 2]>>,
    /// The brush's radius in metres (default 12, at most 48).
    pub radius: Option<f32>,
    /// edit with points: cut the stroke out of the patch instead of adding it.
    pub cut: Option<bool>,
    /// create, edit: the outline itself, rings of world points [x, z] (even-odd).
    pub outline: Option<Vec<Vec<[f64; 2]>>>,
    /// edit: moves it by [dx, dz] cells.
    #[serde(rename = "move")]
    pub shift: Option<[f32; 2]>,
}

/// The light layer's tool (M7): the placed lights in a box, and changes to many of them
/// as one undo step.
#[derive(Debug, Clone, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MapLightsArgs {
    /// The map: its id or its package path.
    pub map: String,
    /// A box in world cells, two corners [x, z]: lists (and with `set` and no `ids`,
    /// changes) the lights inside. The whole map when absent.
    pub from: Option<[f64; 2]>,
    pub to: Option<[f64; 2]>,
    /// Lights by their scenery object's id (as listed): the ones `set` changes.
    pub ids: Option<Vec<String>>,
    /// Fields to set on every light named by `ids` (or in the box): written as each
    /// placement's `light` override in scenery.json, a field equal to its scenery's light
    /// left out.
    pub set: Option<LightSet>,
}

#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LightSet {
    /// `#rrggbb`.
    pub color: Option<String>,
    /// 0 to 64 (warcraft: 1 lights a surface facing it as brightly as its own colour).
    pub intensity: Option<f64>,
    /// Metres before the placement's scale, above 0 and at most 48.
    pub range: Option<f64>,
    /// warcraft (the default), linear or physical.
    pub falloff: Option<String>,
    /// How far it dips as it wavers, 0–1 (0: steady).
    pub flicker_amount: Option<f64>,
    /// Wavers a second, 0.1–30.
    pub flicker_rate: Option<f64>,
    /// true puts the lights out (intensity 0), false lights them again.
    pub out: Option<bool>,
    /// true: back to each scenery's own light first (colour, intensity, range, falloff,
    /// flicker).
    pub reset: Option<bool>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct MapPlaceArgs {
    /// The map: its id or its package path.
    pub map: String,
    /// main-base (a player's start: hall spot and fruit, D167), expansion (a hall spot
    /// and fruit nobody owns) or camp (creeps guarding a point).
    pub kind: String,
    /// A base: its hall spot's middle, snapped to the building lattice. A camp: its home.
    pub x: f64,
    pub z: f64,
    /// camp: easy, medium or hard.
    pub tier: Option<String>,
    /// main-base: its player, 1 to 32 (the next free one when absent; a player's main base
    /// that is there already moves here).
    pub player: Option<u8>,
    /// A base: the side of its hall the fruit sits on, n ne e se s sw w nw (north is
    /// z = 0); towards the map's middle when absent.
    pub turn: Option<String>,
    /// A base: its fruit kind (a fruit site definition); the content's first when absent.
    pub fruit: Option<String>,
    /// A base: the Nectar its fruit holds; the kind's own when absent.
    pub nectar: Option<u32>,
    /// A base: its decal `{"set", "piece"}` (a piece of the biome's base decals), or
    /// "none"; the biome's first base decal when absent.
    pub decal: Option<Value>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct MapConvertBasesArgs {
    /// The map: its id or its package path.
    pub map: String,
    /// The fruit kind its bases hold; the content's first when absent.
    pub fruit: Option<String>,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct MapAtmosphereArgs {
    /// The map: its id or its package path.
    pub map: String,
    /// `atmosphere.<name>`; none for the biome's own.
    pub atmosphere: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct AtmosphereArgs {
    /// `atmosphere.<name>`.
    atmosphere: String,
}

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct MapRemoveArgs {
    /// The map: its id or its package path.
    pub map: String,
    pub x: f64,
    pub z: f64,
    /// Cells around the point.
    pub radius: f64,
    /// Any of bases (by hall spot or fruit), starts, entities (camps: a camp goes whole)
    /// and trees (scenery objects). All of them when absent.
    pub what: Option<Vec<String>>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct SkillArgs {
    /// The skill's name (`canopy-editor`); absent lists every skill with what it covers.
    name: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct DocArgs {
    /// A path from the repository's root: `AGENTS.md`, `docs/<name>.md`, or a file of a
    /// skill (`.claude/skills/<name>/<file>`).
    path: String,
}

#[derive(Clone)]
struct Handler {
    calls: mpsc::Sender<Call>,
}

impl Handler {
    async fn ask(&self, tool: Tool) -> Result<CallToolResult, ErrorData> {
        let cook = matches!(
            tool,
            Tool::Cook | Tool::Sound(_) | Tool::Image(crate::images::Call::Generate(_))
        );
        let (reply, answer) = tokio::sync::oneshot::channel();
        if self.calls.send(Call { tool, reply }).is_err() {
            return Ok(failed("The editor is closed."));
        }
        // A cook may compile the cooker first; a take of music can take minutes.
        let wait = if cook { 900 } else { 60 };
        match tokio::time::timeout(Duration::from_secs(wait), answer).await {
            Ok(Ok(Ok(Value::Object(mut image)))) if picture_of(&image).is_some() => {
                let (key, media) = picture_of(&image).expect("checked");
                let data = image
                    .remove(key)
                    .and_then(|v| v.as_str().map(str::to_string))
                    .unwrap_or_default();
                let mut blocks = vec![ContentBlock::image(data, media)];
                if !image.is_empty() {
                    blocks.push(ContentBlock::text(
                        serde_json::to_string_pretty(&image).unwrap_or_default(),
                    ));
                }
                Ok(CallToolResult::success(blocks))
            }
            Ok(Ok(Ok(value))) => Ok(CallToolResult::success(vec![ContentBlock::text(
                serde_json::to_string_pretty(&value).unwrap_or_default(),
            )])),
            Ok(Ok(Err(message))) => Ok(failed(&message)),
            Ok(Err(_)) => Ok(failed("The editor dropped the call.")),
            Err(_) => Ok(failed("The editor did not answer in time.")),
        }
    }
}

/// The picture an answer carries: its field (`png` or `jpeg`, base64) and media type.
/// What else the answer holds goes beside it as text.
pub fn picture_of(answer: &serde_json::Map<String, Value>) -> Option<(&'static str, &'static str)> {
    [("png", "image/png"), ("jpeg", "image/jpeg")]
        .into_iter()
        .find(|(key, _)| answer.get(*key).is_some_and(Value::is_string))
}

fn failed(message: &str) -> CallToolResult {
    CallToolResult::error(vec![ContentBlock::text(message.to_string())])
}

#[tool_router]
impl Handler {
    #[tool(
        description = "The editor's state: the package, unsaved documents, what undo and redo would do, and the problems the last check found."
    )]
    async fn status(&self) -> Result<CallToolResult, ErrorData> {
        self.ask(Tool::Status).await
    }

    #[tool(
        description = "Every element of the package (or of one editor): its editor, id, name and document path."
    )]
    async fn list_elements(
        &self,
        Parameters(args): Parameters<ListArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        self.ask(Tool::List {
            editor: args.editor,
        })
        .await
    }

    #[tool(
        description = "A document's current value as the editor holds it (unsaved edits included), and whether it has unsaved edits."
    )]
    async fn read_document(
        &self,
        Parameters(args): Parameters<DocumentArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        self.ask(Tool::Read {
            document: args.document,
        })
        .await
    }

    #[tool(
        description = "The JSON Schema of a document as the package stores it (null for kinds of document without one). Fields with format canopy-id name another element."
    )]
    async fn document_schema(
        &self,
        Parameters(args): Parameters<DocumentArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        self.ask(Tool::Schema {
            document: args.document,
        })
        .await
    }

    #[tool(
        description = "Changes documents as one undo step: set, insert, remove, create or delete. Edits stay in the editor until save; the loader checks the package after every step (see problems)."
    )]
    async fn edit(
        &self,
        Parameters(args): Parameters<EditArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        self.ask(Tool::Edit {
            label: args.label,
            commands: args.commands,
        })
        .await
    }

    #[tool(description = "Takes back the last step (whoever made it).")]
    async fn undo(&self) -> Result<CallToolResult, ErrorData> {
        self.ask(Tool::Undo).await
    }

    #[tool(description = "Does the last undone step again.")]
    async fn redo(&self) -> Result<CallToolResult, ErrorData> {
        self.ask(Tool::Redo).await
    }

    #[tool(
        description = "Writes every changed document to the package's files. Refused while the check finds problems, unless force is true."
    )]
    async fn save(
        &self,
        Parameters(args): Parameters<SaveArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        self.ask(Tool::Save { force: args.force }).await
    }

    #[tool(
        description = "Waits for the loader's check of the latest edits and lists its problems: file, location and message."
    )]
    async fn problems(&self) -> Result<CallToolResult, ErrorData> {
        self.ask(Tool::Problems).await
    }

    #[tool(description = "Every use of an id in the package: document and JSON pointer.")]
    async fn find_uses(
        &self,
        Parameters(args): Parameters<UsesArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        self.ask(Tool::Uses { id: args.id }).await
    }

    #[tool(
        description = "Renames an element's id and every use of it across the package, in one undo step."
    )]
    async fn rename_id(
        &self,
        Parameters(args): Parameters<RenameArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        self.ask(Tool::Rename {
            document: args.document,
            new: args.new,
        })
        .await
    }

    #[tool(
        description = "Creates a map package made of flat blocks (level 1), with players 1 and 2 in opposite corners. Shape it with map_blocks and furnish it with map_place; its biome generates its look."
    )]
    async fn create_map(
        &self,
        Parameters(args): Parameters<MapCreateArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        self.ask(Tool::MapCreate(args)).await
    }

    #[tool(
        description = "A map's layout: size, biome, bases (D167), starts, camps, tree count, paint materials and trees it can use, a coarse height and water grid, and the check's problems for it."
    )]
    async fn map_info(
        &self,
        Parameters(args): Parameters<MapArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        self.ask(Tool::MapInfo { map: args.map }).await
    }

    #[tool(
        description = "The map from straight above as a PNG: ground shaded by height and slope, water blue by depth, cliffs dark, trees dark green, fruit orange, camps red with their aggro ring, starts in player colours. North (z = 0) is up."
    )]
    async fn map_picture(
        &self,
        Parameters(args): Parameters<MapPictureArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        self.ask(Tool::MapPicture {
            map: args.map,
            scale: args.scale,
        })
        .await
    }

    #[tool(
        description = "Edits a map's blocks (D80; a block is one cell, D190) as the block editor's tools do, one undo step: raise, lower, level, paint a kind, stamp a ramp across a cliff (eight directions, a width and length in cells; refused where the ground at its ends is not one level apart) or remove one, slopes (natural hills joining two levels, D128) and diagonal cuts over an area. Heights, cliffs, water and closed ground follow from the blocks; the world is generated from them."
    )]
    async fn map_blocks(
        &self,
        Parameters(args): Parameters<MapBlocksArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        self.ask(Tool::MapBlocks(args)).await
    }

    #[tool(
        description = "A map's ramps (D160), as the block editor's Ramp tool and its ramp panel make them, one undo step each: list them; place one (width and length in cells, how many cells of it are cut into the plateau, straight or natural edges) locked onto the nearest cliff edge near a point, falling straight out from it; change one's size, cut or edges; remove one. Each ramp is one object; its ground is made from it, the blocks under it unchanged, so removing it leaves the cliff as it was."
    )]
    async fn map_ramps(
        &self,
        Parameters(args): Parameters<MapRampsArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        self.ask(Tool::MapRamps(args)).await
    }

    #[tool(
        description = "A map's outlines (D191), as the block editor's Outline tool makes them, one undo step each: list them; create a closed curve through points (smooth unless a point is sharp) at a block level and of a kind (ground, closed rock, void, or water: a lake with a free surface and depth); change its points, corners, level, kind, surface or depth; remove it; reorder the stack (the last on top); reroll the rocks of one stretch or take its skirt (the rocks on its wall) off; add, change or remove ramps on its edge (at any angle, falling straight out of or into the curve, sized in metres, moving with its points). The outlines are laid into the 1 m cells over the base layer the block tools paint: a cell takes the topmost outline its middle lies in, a diagonal cut where the curve crosses it, so the walkable edge lies within about half a metre of the curve."
    )]
    async fn map_outlines(
        &self,
        Parameters(args): Parameters<MapOutlinesArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        self.ask(Tool::MapOutlines(args)).await
    }

    #[tool(
        description = "A map's rivers (D191), one undo step each: list; create an open curve with a surface height, width and depth at each control point (interpolated along it); change; remove. Its cells become water, the surface sloping along it and flowing downhill; where the surface falls faster than a metre a metre it is a waterfall, white with foam below."
    )]
    async fn map_rivers(
        &self,
        Parameters(args): Parameters<MapRiversArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        self.ask(Tool::MapRivers(args)).await
    }

    #[tool(
        description = "A map's hills (D191), one undo step each: list; create a closed curve that raises (or sinks) the sculpted ground inside it by a height (±6 m), eased in over a falloff from its curve; change; remove (the shape the brushes made stays). Hills ease out before water, ramps and voids and never change levels, cliffs or pathing."
    )]
    async fn map_hills(
        &self,
        Parameters(args): Parameters<MapHillsArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        self.ask(Tool::MapHills(args)).await
    }

    #[tool(
        description = "Sculpts a map's ground within its levels (D122) as the block editor's Shape brushes do, one undo step: raise, lower, smooth, flatten, reset (to the level), roughen along a stroke, or set corners' offsets directly. Hills and slopes are walkable; sight, high ground and cliffs keep to the levels; a building needs ground that varies by at most 1 m."
    )]
    async fn map_shape(
        &self,
        Parameters(args): Parameters<MapShapeArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        self.ask(Tool::MapShape(args)).await
    }

    #[tool(
        description = "Paints a map's ground (D188) as the block editor's Ground brush does, one undo step: list the biome's soils, then paint one soil's weight along a stroke (points, radius, strength, falloff, noise) or inside a polygon (fill), the other soils giving way; erase takes everything back towards the base. Symmetry mirrors it. Shown only: no rule reads paint."
    )]
    async fn map_paint(
        &self,
        Parameters(args): Parameters<MapPaintArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        self.ask(Tool::MapPaint(args)).await
    }

    #[tool(
        description = "A map's ground details (D133: stones, pebbles, cracked crust, sand ripples, stains, moss, wet sand and leaves pressed onto the ground as pictures; shown only, no rule reads them), as the block editor's Detail brush lays them, one undo step: list the biome's sets and pieces, scatter a group or one piece along a stroke (radius, density, size, vary, turn, seed), place details exactly, or erase along a stroke. Keep them sparse: the ground should read calm at game zoom."
    )]
    async fn map_details(
        &self,
        Parameters(args): Parameters<MapDetailsArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        self.ask(Tool::MapDetails(args)).await
    }

    #[tool(
        description = "A map's scattered scenery (D164), as the block editor's Scatter brush lays it, one undo step: list the scatter sets, scatter a set's pieces along a stroke (radius, density, mode: area, rim, foot or bank; scale, seed), or erase the set's pieces along a stroke. Every piece is ordinary scenery. Keep fighting ground open: dress rims, banks, islands and the frame."
    )]
    async fn map_scatter(
        &self,
        Parameters(args): Parameters<MapScatterArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        self.ask(Tool::MapScatter(args)).await
    }

    #[tool(
        description = "A map's procedural patches (D169), as the block editor's Patch tool makes them, one undo step each: list the recipes and the map's patches; create a patch of a recipe from a brushed outline (points and radius) or an outline; edit one (recipe, density, seed, a new outline, a stroke added or cut, a move): it is made again from its seed; delete one with everything it made. A patch lays ordinary scenery and soft ground details, light and small at its edge, fuller and bigger towards its core. Dress the ground between lanes and the frame, not the fighting ground."
    )]
    async fn map_patch(
        &self,
        Parameters(args): Parameters<MapPatchArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        self.ask(Tool::MapPatch(args)).await
    }

    #[tool(
        description = "A map's lights (the light layer, M7): lists the placed scenery lights in a box (object id, scenery, position and height, effective colour, intensity, range and reach, falloff, flicker, out, the fields the placement sets), how many a game view holds at most against the renderer's budget. With set, changes fields on many lights by ids (or in the box), as one undo step. The sun is the atmosphere's (atmosphere_info)."
    )]
    async fn map_lights(
        &self,
        Parameters(args): Parameters<MapLightsArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        self.ask(Tool::MapLights(args)).await
    }

    #[tool(
        description = "Places what a click of the editor's Place tool places, as one undo step: a main base (a player's hall spot and its fruit of Nectar, D167), an expansion (the same, nobody's) or a creep camp. A base snaps to the building lattice and is refused with the reason where it may not stand (no hall fits, the ground between hall and fruit is closed, a gnaw spot cannot be reached)."
    )]
    async fn map_place(
        &self,
        Parameters(args): Parameters<MapPlaceArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        self.ask(Tool::MapPlace(args)).await
    }

    #[tool(
        description = "Turns an older map's player starts and amber sites into bases (D167), as one undo step: each start becomes a main base whose fruit takes the place of its nearest amber, every other amber cluster an expansion with a hall spot worked out beside it. Answers the bases made and what it could not convert."
    )]
    async fn map_convert_bases(
        &self,
        Parameters(args): Parameters<MapConvertBasesArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        self.ask(Tool::MapConvertBases(args)).await
    }

    #[tool(
        description = "Assets nothing names: no definition, ability, effect, scenery, biome, map, config file or code. Delete one with edit (delete its asset.json): its folder goes on save."
    )]
    async fn unused_assets(&self) -> Result<CallToolResult, ErrorData> {
        self.ask(Tool::UnusedAssets).await
    }

    #[tool(
        description = "Copies a glTF binary or a PNG in as a new asset folder with its asset.json (a model's clips and socket_* nodes filled in). Written at once; cook afterwards."
    )]
    async fn import_asset(
        &self,
        Parameters(args): Parameters<ImportArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        self.ask(Tool::Import(args)).await
    }

    #[tool(
        description = "Cooks the changed assets into the pack (as `just cook`), then the editor's viewports show them. Waits for the cook."
    )]
    async fn cook(&self) -> Result<CallToolResult, ErrorData> {
        self.ask(Tool::Cook).await
    }

    #[tool(
        description = "Writes the map's preview for the map picker (preview.webp in its package, the illustrated atlas with fruit, camps and starts) from the map as the editor holds it, and returns it as a PNG. Cook afterwards for the game to show it."
    )]
    async fn map_preview(
        &self,
        Parameters(args): Parameters<MapArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        self.ask(Tool::MapPreview { map: args.map }).await
    }

    #[tool(
        description = "Imports a StarCraft II melee map as a new block map (cliff levels, ramps, chasms as deep water, its playable area with a forest border, bases from its starts and mineral fields, substance deposits for geysers); one of its cells is two here. Without a source, lists the melee maps found on this machine (the game's Maps folder and the Battle.net cache). Written at once with its preview; returns what it did and the problems the check finds."
    )]
    async fn import_starcraft(
        &self,
        Parameters(args): Parameters<ImportStarcraftArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        self.ask(Tool::ImportStarcraft(args)).await
    }

    #[tool(
        description = "Casts an ability on test targets with the real simulation, as the editor's ability stage does, and runs the take to its end: free and ready at once, on a flat sandbox. Returns the settings used, every ability event (tick, event, amount, target, status), what the simulation refused, the cast's timeline (prepare, channel, recover, impacts, statuses) and each unit's health and mana at the end. Unsaved edits play (waits for the check)."
    )]
    async fn encounter(
        &self,
        Parameters(args): Parameters<EncounterArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        self.ask(Tool::Encounter(args)).await
    }

    // --- Campaigns (docs/campaign.md, crate::campaign::tools) ------------------------

    #[tool(
        description = "Creates a campaign package campaigns/<id>.utcc: its package.json and a campaign.json for a race with its first chapter. Add steps with add_campaign_step."
    )]
    async fn create_campaign(
        &self,
        Parameters(args): Parameters<crate::campaign::tools::CreateCampaign>,
    ) -> Result<CallToolResult, ErrorData> {
        use crate::campaign::tools::Call;
        self.ask(Tool::Campaign(Call::Create(args))).await
    }

    #[tool(
        description = "A campaign's steps in order: index, kind, id, title (a text key) and titleText (its words), a mission's map and what its tech makes new and blocks, and the campaign check's problems for it."
    )]
    async fn campaign_steps(
        &self,
        Parameters(args): Parameters<crate::campaign::tools::CampaignArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        use crate::campaign::tools::Call;
        self.ask(Tool::Campaign(Call::Steps(args))).await
    }

    #[tool(
        description = "Adds a chapter, story, mission, cinematic or earlyAccess step to a campaign, one undo step; draft: true adds a draft (only outlined, never played or shipped, D110). A new mission gets its own map package of flat blocks in the campaign's missions/ unless it names one there or is a draft. The game has one early access line, across all campaigns."
    )]
    async fn add_campaign_step(
        &self,
        Parameters(args): Parameters<crate::campaign::tools::AddStep>,
    ) -> Result<CallToolResult, ErrorData> {
        use crate::campaign::tools::Call;
        self.ask(Tool::Campaign(Call::Add(args))).await
    }

    #[tool(
        description = "Every sound event of the package (D97): id, category, clips, loop and its note. What units, buildings, races, rules, biomes, maps and campaigns name."
    )]
    async fn sound_events(&self) -> Result<CallToolResult, ErrorData> {
        self.ask(Tool::SoundEvents).await
    }

    #[tool(
        description = "Generates takes of a sound with ElevenLabs (D97; skill canopy-sounds): an effect or loop, music, a designed voice's previews, or a text library line spoken in a kept voice. Takes land in target/sound-takes/<name>/; audition them, then pick_sound (keep_voice for a voice). Costs ElevenLabs credits: generate only what Jiri asked for."
    )]
    async fn generate_sound(
        &self,
        Parameters(args): Parameters<crate::sound::GenerateSound>,
    ) -> Result<CallToolResult, ErrorData> {
        self.ask(Tool::Sound(crate::sound::Call::Generate(Box::new(args))))
            .await
    }

    #[tool(
        description = "Picks a take of a generated sound into its asset folder (audio, asset.json, generation.json) and creates or extends its sound event. Effects are stored as 16-bit WAV, music and lines as MP3 that streams."
    )]
    async fn pick_sound(
        &self,
        Parameters(args): Parameters<crate::sound::PickSound>,
    ) -> Result<CallToolResult, ErrorData> {
        self.ask(Tool::Sound(crate::sound::Call::Pick(args))).await
    }

    #[tool(
        description = "Keeps one preview of a designed voice as its speaker's voice (tools/sound/voices.json), for lines to be spoken in."
    )]
    async fn keep_voice(
        &self,
        Parameters(args): Parameters<crate::sound::KeepVoice>,
    ) -> Result<CallToolResult, ErrorData> {
        self.ask(Tool::Sound(crate::sound::Call::Keep(args))).await
    }

    #[tool(description = "Moves a campaign's step to another place in its list.")]
    async fn move_campaign_step(
        &self,
        Parameters(args): Parameters<crate::campaign::tools::MoveStep>,
    ) -> Result<CallToolResult, ErrorData> {
        use crate::campaign::tools::Call;
        self.ask(Tool::Campaign(Call::Move(args))).await
    }

    #[tool(
        description = "Removes a step from a campaign (a mission's map stays in missions/, listed as not in the campaign)."
    )]
    async fn remove_campaign_step(
        &self,
        Parameters(args): Parameters<crate::campaign::tools::StepArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        use crate::campaign::tools::Call;
        self.ask(Tool::Campaign(Call::Remove(args))).await
    }

    #[tool(
        description = "Sets fields of a campaign step (title, art, chapterLine, story, heroLevelCap, pages, note, music, map, id …) as one undo step; null removes a field."
    )]
    async fn set_campaign_step(
        &self,
        Parameters(args): Parameters<crate::campaign::tools::SetStep>,
    ) -> Result<CallToolResult, ErrorData> {
        use crate::campaign::tools::Call;
        self.ask(Tool::Campaign(Call::Set(args))).await
    }

    #[tool(
        description = "A campaign step's outline (D110, outlines/<step id>.json): what the step is for, its cast, threads, tension; a mission's kinds, pitch, pillars, objectives, story beats and tabletop sketch; a cinematic's shots. Empty when it has none."
    )]
    async fn campaign_outline(
        &self,
        Parameters(args): Parameters<crate::campaign::tools::StepArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        use crate::campaign::tools::Call;
        self.ask(Tool::Campaign(Call::Outline(args))).await
    }

    #[tool(
        description = "Sets fields of a campaign step's outline (D110), creating it when missing, as one undo step; null removes a field. Plain words, never text keys; releases leave outlines out."
    )]
    async fn set_campaign_outline(
        &self,
        Parameters(args): Parameters<crate::campaign::tools::SetOutline>,
    ) -> Result<CallToolResult, ErrorData> {
        use crate::campaign::tools::Call;
        self.ask(Tool::Campaign(Call::SetOutline(args))).await
    }

    #[tool(
        description = "The whole story's outlines in play order (D110), to read before and after a step: every campaign (or one), each step's kind, id, title words, mission number, draft, map, which side of the early access line it is on, and its outline (purpose, cast, threads, tension, kinds, pitch, pillars, objectives, beats, shots, notes, pictures; a sketch only counted unless sketches is true). from and to narrow it to steps of one campaign. Unsaved edits included."
    )]
    async fn campaign_read_through(
        &self,
        Parameters(args): Parameters<crate::campaign::tools::ReadThrough>,
    ) -> Result<CallToolResult, ErrorData> {
        use crate::campaign::tools::Call;
        self.ask(Tool::Campaign(Call::ReadThrough(args))).await
    }

    #[tool(
        description = "Paints concept pictures for a campaign step's outline with OpenAI's image models (on the key in the assistant's Settings; costs money), writes them to the campaign's outlines/images/ at once and adds them to the outline's pictures (one undo step; a picture no saved outline names is removed on save). references start from earlier pictures or the game's art, to vary or refine them. Returns the files, the outline's pictures and a preview to look at. Takes up to two minutes. Skill canopy-outlines has the house style and how to iterate."
    )]
    async fn generate_image(
        &self,
        Parameters(args): Parameters<crate::images::GenerateImage>,
    ) -> Result<CallToolResult, ErrorData> {
        self.ask(Tool::Image(crate::images::Call::Generate(args)))
            .await
    }

    #[tool(
        description = "Looks at a picture: one of a campaign's outline pictures (file in outlines/images) or an image asset of the game (story pages, mission art, portraits, icons, by asset id). Returns it with what the outlines say of it."
    )]
    async fn view_image(
        &self,
        Parameters(args): Parameters<crate::images::ViewImage>,
    ) -> Result<CallToolResult, ErrorData> {
        self.ask(Tool::Image(crate::images::Call::View(args))).await
    }

    #[tool(
        description = "Sets what a mission's tech makes new or blocks (units, buildings, research of the campaign's race), as the Tech view's clicks do, one undo step. Returns the mission's tech and the contradictions it leaves (something allowed whose building is blocked or locked)."
    )]
    async fn set_mission_tech(
        &self,
        Parameters(args): Parameters<crate::campaign::tools::SetTech>,
    ) -> Result<CallToolResult, ErrorData> {
        use crate::campaign::tools::Call;
        self.ask(Tool::Campaign(Call::Tech(args))).await
    }

    #[tool(
        description = "The campaign race's tech tree in one mission, as the Tech view draws it: every building (by hall tier), unit and research with its state (locked, available, new, blocked), whether it can be reached, and the contradictions."
    )]
    async fn mission_tech_tree(
        &self,
        Parameters(args): Parameters<crate::campaign::tools::StepArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        use crate::campaign::tools::Call;
        self.ask(Tool::Campaign(Call::Tree(args))).await
    }

    #[tool(
        description = "Sets a mission's computer players and their campaign AI (behaviour, waves, skirmish limits), replacing its list, one undo step; name the mission by its map, or by campaign and step. The map gets its mission section when it has none. Returns what the format check says of them."
    )]
    async fn set_mission_players(
        &self,
        Parameters(args): Parameters<crate::campaign::tools::MissionPlayers>,
    ) -> Result<CallToolResult, ErrorData> {
        use crate::campaign::tools::Call;
        self.ask(Tool::Campaign(Call::Players(args))).await
    }

    #[tool(description = "Removes starts, entities and trees around a point, as one undo step.")]
    async fn map_remove(
        &self,
        Parameters(args): Parameters<MapRemoveArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        self.ask(Tool::MapRemove(args)).await
    }

    #[tool(
        description = "Sets the atmosphere a map is seen in (D118, D124; `landscape.environment.atmosphere`), or with none back to its biome's own, as one undo step. Only that field changes: the map's hour, weather, water and own fog stay."
    )]
    async fn map_atmosphere(
        &self,
        Parameters(args): Parameters<MapAtmosphereArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        self.ask(Tool::MapAtmosphere(args)).await
    }

    #[tool(
        description = "An atmosphere (D124, D182) as the renderer reads it: its name, the atmosphere it derives from, its light (the sun's direction as compass bearing and height in degrees, its linear colour and lux; the sky's and lower hemisphere's linear colours and intensity; exposure, reflection average, ambient occlusion, shadow distance and cascades, giants' shadow ceiling, fog of war, finish, vignette, LUT), bloom, fog, weather, and the biomes and maps that use it. The light does not change with the hour. Change it with edit on landscape/atmospheres/<name>.json (a derived one holds only its differences; light.sunDirection is a unit vector towards the sun, y up)."
    )]
    async fn atmosphere_info(
        &self,
        Parameters(args): Parameters<AtmosphereArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        self.ask(Tool::AtmosphereInfo {
            atmosphere: args.atmosphere,
        })
        .await
    }

    #[tool(
        description = "Shows a document to the user in its editor (a unit, an ability, a map, a campaign, a lab scenario …), as a click in its library does: its tab opens and comes to the front."
    )]
    async fn open(
        &self,
        Parameters(args): Parameters<DocumentArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        self.ask(Tool::Open {
            document: args.document,
        })
        .await
    }

    #[tool(
        description = "Runs a Combat Lab scenario (labs/*.lab.json) with the real simulation and returns its measures per group: alive, arrivals, unit-seconds held up and the longest hold-up, course flips, damage taken, the first swing and the most in reach at once, the worst overlap of two bodies, and the step's cost. The lab's tuning switches (approach, lead) apply to this run only; matches always play the game's."
    )]
    async fn lab_run(
        &self,
        Parameters(args): Parameters<LabRunArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        self.ask(Tool::LabRun(args)).await
    }

    #[tool(
        description = "The repository's skills: without a name, every skill with what it covers; with one, its SKILL.md and the other files in its folder. canopy-editor describes the editor's workbenches and these tools; the canopy-* skills describe the content formats."
    )]
    async fn read_skill(
        &self,
        Parameters(args): Parameters<SkillArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        self.ask(Tool::Skill { name: args.name }).await
    }

    #[tool(
        description = "Reads a file of the repository's documentation, read-only: AGENTS.md, docs/*.md (the plan, decisions, editor, campaign, story …) or a file of a skill's folder."
    )]
    async fn read_doc(
        &self,
        Parameters(args): Parameters<DocArgs>,
    ) -> Result<CallToolResult, ErrorData> {
        self.ask(Tool::Doc { path: args.path }).await
    }
}

/// Every tool's definition (name, description, input schema), as MCP lists them; the
/// assistant offers the same tools to Claude.
pub fn definitions() -> Vec<rmcp::model::Tool> {
    Handler::tool_router().list_all()
}

/// The tool call `name` with `args`, as the MCP handlers above build it (the assistant's
/// dispatch: one set of tools, one set of answers).
pub fn parse(name: &str, args: Value) -> Result<Tool, String> {
    use crate::campaign::tools::Call as Campaign;
    use crate::sound::Call as Sound;
    fn arg<T: serde::de::DeserializeOwned>(args: Value) -> Result<T, String> {
        let args = if args.is_null() {
            Value::Object(Default::default())
        } else {
            args
        };
        serde_json::from_value(args).map_err(|e| format!("invalid arguments: {e}"))
    }
    Ok(match name {
        "status" => Tool::Status,
        "list_elements" => Tool::List {
            editor: arg::<ListArgs>(args)?.editor,
        },
        "read_document" => Tool::Read {
            document: arg::<DocumentArgs>(args)?.document,
        },
        "document_schema" => Tool::Schema {
            document: arg::<DocumentArgs>(args)?.document,
        },
        "edit" => {
            let a: EditArgs = arg(args)?;
            Tool::Edit {
                label: a.label,
                commands: a.commands,
            }
        }
        "undo" => Tool::Undo,
        "redo" => Tool::Redo,
        "save" => Tool::Save {
            force: arg::<SaveArgs>(args)?.force,
        },
        "problems" => Tool::Problems,
        "find_uses" => Tool::Uses {
            id: arg::<UsesArgs>(args)?.id,
        },
        "rename_id" => {
            let a: RenameArgs = arg(args)?;
            Tool::Rename {
                document: a.document,
                new: a.new,
            }
        }
        "create_map" => Tool::MapCreate(arg(args)?),
        "map_info" => Tool::MapInfo {
            map: arg::<MapArgs>(args)?.map,
        },
        "map_picture" => {
            let a: MapPictureArgs = arg(args)?;
            Tool::MapPicture {
                map: a.map,
                scale: a.scale,
            }
        }
        "map_blocks" => Tool::MapBlocks(arg(args)?),
        "map_ramps" => Tool::MapRamps(arg(args)?),
        "map_outlines" => Tool::MapOutlines(arg(args)?),
        "map_rivers" => Tool::MapRivers(arg(args)?),
        "map_hills" => Tool::MapHills(arg(args)?),
        "map_shape" => Tool::MapShape(arg(args)?),
        "map_paint" => Tool::MapPaint(arg(args)?),
        "map_details" => Tool::MapDetails(arg(args)?),
        "map_scatter" => Tool::MapScatter(arg(args)?),
        "map_patch" => Tool::MapPatch(arg(args)?),
        "map_lights" => Tool::MapLights(arg(args)?),
        "map_place" => Tool::MapPlace(arg(args)?),
        "map_convert_bases" => Tool::MapConvertBases(arg(args)?),
        "map_remove" => Tool::MapRemove(arg(args)?),
        "map_atmosphere" => Tool::MapAtmosphere(arg(args)?),
        "atmosphere_info" => Tool::AtmosphereInfo {
            atmosphere: arg::<AtmosphereArgs>(args)?.atmosphere,
        },
        "unused_assets" => Tool::UnusedAssets,
        "import_asset" => Tool::Import(arg(args)?),
        "cook" => Tool::Cook,
        "map_preview" => Tool::MapPreview {
            map: arg::<MapArgs>(args)?.map,
        },
        "import_starcraft" => Tool::ImportStarcraft(arg(args)?),
        "encounter" => Tool::Encounter(arg(args)?),
        "create_campaign" => Tool::Campaign(Campaign::Create(arg(args)?)),
        "campaign_steps" => Tool::Campaign(Campaign::Steps(arg(args)?)),
        "add_campaign_step" => Tool::Campaign(Campaign::Add(arg(args)?)),
        "move_campaign_step" => Tool::Campaign(Campaign::Move(arg(args)?)),
        "remove_campaign_step" => Tool::Campaign(Campaign::Remove(arg(args)?)),
        "set_campaign_step" => Tool::Campaign(Campaign::Set(arg(args)?)),
        "set_mission_tech" => Tool::Campaign(Campaign::Tech(arg(args)?)),
        "mission_tech_tree" => Tool::Campaign(Campaign::Tree(arg(args)?)),
        "set_mission_players" => Tool::Campaign(Campaign::Players(arg(args)?)),
        "campaign_outline" => Tool::Campaign(Campaign::Outline(arg(args)?)),
        "set_campaign_outline" => Tool::Campaign(Campaign::SetOutline(arg(args)?)),
        "campaign_read_through" => Tool::Campaign(Campaign::ReadThrough(arg(args)?)),
        "generate_image" => Tool::Image(crate::images::Call::Generate(arg(args)?)),
        "view_image" => Tool::Image(crate::images::Call::View(arg(args)?)),
        "sound_events" => Tool::SoundEvents,
        "generate_sound" => Tool::Sound(Sound::Generate(Box::new(arg(args)?))),
        "pick_sound" => Tool::Sound(Sound::Pick(arg(args)?)),
        "keep_voice" => Tool::Sound(Sound::Keep(arg(args)?)),
        "open" => Tool::Open {
            document: arg::<DocumentArgs>(args)?.document,
        },
        "lab_run" => Tool::LabRun(arg(args)?),
        "read_skill" => Tool::Skill {
            name: arg::<SkillArgs>(args)?.name,
        },
        "read_doc" => Tool::Doc {
            path: arg::<DocArgs>(args)?.path,
        },
        other => return Err(format!("No tool {other}.")),
    })
}

/// Tools that write files at once or spend money: the assistant asks before running them.
pub fn needs_approval(name: &str, args: &Value) -> bool {
    match name {
        "save" | "cook" | "import_asset" | "map_preview" | "generate_sound" | "pick_sound"
        | "keep_voice" | "generate_image" => true,
        // Listing the machine's maps writes nothing; importing one does.
        "import_starcraft" => args.get("source").is_some_and(|s| !s.is_null()),
        _ => false,
    }
}

#[tool_handler(
    name = "Under the Canopy editor",
    instructions = "Edits the game's base package (units, buildings, items, abilities, effects, races, rules, assets, maps) through the open editor. Find documents with list_elements, read them with read_document and their shape with document_schema, change them with edit (one undo step per call), check with problems, then save. Maps have their own tools: create_map, map_blocks (the block editor, D80), map_ramps (its ramps and hills, D160), map_outlines (cliffs, plateaus and lakes as curves, with ramps on their edges, D191), map_rivers (rivers and waterfalls), map_hills (hills drawn as curves), map_shape (its Shape brushes, D122), map_paint (its Ground brush: soils painted on the ground, D188), map_details (its Detail brush: stones, pebbles, stains and leaves on the ground, D133), map_scatter (its Scatter brush: clover, moss, ferns as scenery at a density, D164), map_patch (its Patch tool: a procedural grove of forest floor as one object, D169), map_lights (its placed lights), map_place (bases and camps, D167), map_convert_bases, map_remove, map_info, map_picture and map_atmosphere; atmosphere_info reads an atmosphere (D124). Campaigns too: create_campaign, campaign_steps, add_campaign_step, move_campaign_step, remove_campaign_step, set_campaign_step, set_mission_tech, mission_tech_tree, set_mission_players, campaign_outline, set_campaign_outline and campaign_read_through (docs/campaign.md); outline pictures: generate_image and view_image (skill canopy-outlines for ideation). Sounds: sound_events, generate_sound, pick_sound and keep_voice (D97, skill canopy-sounds). The Combat Lab: lab_run (scenarios are documents under @labs/). open shows a document to the user. read_skill lists and reads the repository's skills (canopy-editor covers the editor and these tools; the canopy-* skills the formats); read_doc reads docs/*.md."
)]
impl ServerHandler for Handler {}

/// A running server; dropping it stops it.
pub struct Server {
    pub port: u16,
    cancel: tokio_util::sync::CancellationToken,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Drop for Server {
    fn drop(&mut self) {
        self.cancel.cancel();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// The command that adds the server to Claude Code.
pub fn claude_command(port: u16, token: &str) -> String {
    format!(
        "claude mcp add --transport http canopy http://127.0.0.1:{port}/mcp --header \"Authorization: Bearer {token}\""
    )
}

/// Starts the server on `port`; tool calls go to `calls`.
pub fn start(port: u16, token: String, calls: mpsc::Sender<Call>) -> std::io::Result<Server> {
    let listener = std::net::TcpListener::bind(("127.0.0.1", port))?;
    listener.set_nonblocking(true)?;
    let config = StreamableHttpServerConfig::default().enforce_origin_validation();
    let cancel = config.cancellation_token.clone();
    let stop = cancel.clone();
    let thread = std::thread::Builder::new()
        .name("editor mcp".into())
        .spawn(move || {
            let runtime = match tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                Ok(runtime) => runtime,
                Err(error) => {
                    tracing::warn!(%error, "editor: MCP runtime");
                    return;
                }
            };
            runtime.block_on(serve(listener, token, calls, config, stop));
        })?;
    tracing::info!(port, "editor: MCP server started");
    Ok(Server {
        port,
        cancel,
        thread: Some(thread),
    })
}

async fn serve(
    listener: std::net::TcpListener,
    token: String,
    calls: mpsc::Sender<Call>,
    config: StreamableHttpServerConfig,
    stop: tokio_util::sync::CancellationToken,
) {
    let Ok(listener) = tokio::net::TcpListener::from_std(listener) else {
        return;
    };
    let service = StreamableHttpService::new(
        move || {
            Ok(Handler {
                calls: calls.clone(),
            })
        },
        Arc::new(LocalSessionManager::default()),
        config,
    );
    let expected = Arc::new(format!("Bearer {token}"));
    loop {
        let stream = tokio::select! {
            _ = stop.cancelled() => return,
            accepted = listener.accept() => match accepted {
                Ok((stream, _)) => stream,
                Err(_) => continue,
            },
        };
        let service = service.clone();
        let expected = expected.clone();
        let stop = stop.clone();
        tokio::spawn(async move {
            let handle =
                hyper::service::service_fn(move |request: http::Request<hyper::body::Incoming>| {
                    let mut service = service.clone();
                    let expected = expected.clone();
                    async move {
                        let authorized = request
                            .headers()
                            .get(http::header::AUTHORIZATION)
                            .and_then(|v| v.to_str().ok())
                            == Some(expected.as_str());
                        if request.uri().path() != "/mcp" {
                            return Ok::<_, std::convert::Infallible>(plain(
                                http::StatusCode::NOT_FOUND,
                                "not found",
                            ));
                        }
                        if !authorized {
                            return Ok(plain(
                                http::StatusCode::UNAUTHORIZED,
                                "the editor's token is required",
                            ));
                        }
                        let response = tower_service::Service::call(&mut service, request).await;
                        Ok(response.unwrap_or_else(|never| match never {}))
                    }
                });
            let connection = hyper::server::conn::http1::Builder::new()
                .serve_connection(hyper_util::rt::TokioIo::new(stream), handle);
            tokio::select! {
                _ = connection => {}
                _ = stop.cancelled() => {}
            }
        });
    }
}

type Body = http_body_util::combinators::BoxBody<Bytes, std::convert::Infallible>;

fn plain(status: http::StatusCode, text: &'static str) -> http::Response<Body> {
    let mut response = http::Response::new(Full::new(Bytes::from(text)).boxed());
    *response.status_mut() = status;
    response
}
