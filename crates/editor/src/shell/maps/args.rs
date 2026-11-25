//! The map tools' arguments (MCP and the assistant): what each of `shell/maps`'s answers
//! takes, with the descriptions agents read in the tools' schemas.

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::Value;

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct MapCreateArgs {
    /// The map's id: lowercase words joined by hyphens (`amber-falls`).
    pub id: String,
    /// Its name in the game's map list.
    pub name: Option<String>,
    /// Cells per side: a multiple of 32 from 128 to 2048. 512 by default.
    pub size: Option<u32>,
    /// A biome of the package (`landscape/biomes/`); the package's default biome when absent.
    pub biome: Option<String>,
    /// The folder under `maps/`; `skirmish` by default.
    pub folder: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct MapArgs {
    /// The map: its id (`test-match`) or its package path (`maps/test/test-match.utcm`).
    pub map: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct MapPictureArgs {
    /// The map: its id or its package path.
    pub map: String,
    /// Pixels per cell, 1 to 4 (default: about 1024 pixels across).
    pub scale: Option<u32>,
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
pub struct AtmosphereArgs {
    /// `atmosphere.<name>`.
    pub atmosphere: String,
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

#[derive(Debug, Clone, Deserialize, JsonSchema)]
pub struct MapResizeArgs {
    /// The map: its id or its package path.
    pub map: String,
    /// The playable area's width and height in cells (multiples of 4); absent keeps it.
    pub playable: Option<[u32; 2]>,
    /// Cells of border all round the playable area; absent keeps it.
    pub border: Option<u32>,
}
