---
name: canopy-maps
description: The map package format of Under the Canopy (.utcm): what each file holds, terrain grids, scenery placement, starts, camps, missions, previews, and how maps are found, identified and tested. Use when reading, generating, converting or editing maps.
---

# Map packages

A map is a package (skill **canopy-packages**): a folder named `<id>.utcm`.
- **Shipped maps:** `base/maps/<group>/` (groups: `skirmish`, `campaign`, `test`; a test map is named for the test that uses it, `test-<what>`, and the game's menus never list it). A campaign's missions live in its package instead: `base/campaigns/<id>.utcc/missions/<map>.utcm` (docs/campaign.md).
- **Player maps:** the user folder's `maps/` (own) and `downloads/` (received).

Reference: `map.json`'s fields and types are in the generated [docs/content-reference.md](../../../docs/content-reference.md) (`<map>.utcm/map.json`), the script API in [docs/scripting-reference.md](../../../docs/scripting-reference.md). The code behind them, for the engine's side:
- `crates/content/src/map/package.rs` (the container);
- `map/mod.rs` (the in-memory `UtcMap`);
- `map/authoring.rs` (terrain);
- `map/check.rs` and `map/validate.rs` (rules).

```
test-match.utcm/
├─ package.json     id (the map id), kind "map", name (shown in menus), description, version
├─ map.json         everything but the terrain and scenery
├─ scenery.json     {"objects": [...]}: placed scenery, in order
├─ details.json     {"details": [...]}: ground details, in drawing order (optional, D133)
├─ patches.json     {"patches": [...]}: the editor's procedural patches (optional, D169)
├─ terrain/         the blocks, and the grids they make (.grid files)
├─ mission.lua      the map's script (optional; missions and maps of their own, D198; docs/scripting.md)
├─ scripts/         Lua libraries of its own (optional, D205): `require("name")` loads `scripts/name.lua` here or in the base game
├─ units/ items/ …  the map's own game data, layered over the base when it plays (D198)
└─ preview.webp     the menus' picture (cooked into the pack as maps/<id>/preview.webp)
```

## map.json

The main fields:
- `size`: cells per side, any multiple of 32 from 128 to 2048 (`MAX_MAP_SIZE`, D117).
- `playable` (optional): `{x, z, width, height}` in cells, the part play happens in. Around it is a border of scenery nobody enters (unwalkable, unbuildable); the camera, minimap and preview frame it. Starts stand at least 4 cells inside it. The block editor outlines it and sets its border.
- `biome` (any biome of the map's packages, `landscape/biomes/<id>.json`; the rules' `defaultBiome` when absent). The base game offers one biome, `enchanted-forest` (D194): every shipped skirmish map and mission names it, and the test maps keep `wood-grave`, the biome it is based on; `sandbox`, `initialExploration`.
- `bases` (D167, `crates/content/src/map/bases.rs`): `[{id, kind, player?, x, z, turn, fruit, nectar?, decal?}]`. A base is a hall spot (the main hall's 20 × 20 footprint, its middle `x`, `z` on the building lattice: 4k + 1.5) and its fruit site (`fruit`: a fruit kind, a definition with `harvesting.spots`), `BASE_GAP` (12) cells of open ground between their edges (fixed by design: the closest any Nectar drop-off may stand to a fruit, a mission's hall included), on the side `turn` names (`n ne e se s sw w nw`, north z = 0), turned so its gnaw spots face the hall. `kind` `main` (`player` 1–32 (D218): the game puts that player's starting hall and workers there; a map's players are its main bases, P1…Pn without gaps) or `expansion` (nobody's). `nectar` overrides the kind's yield; `decal` `{set, piece}` is a ground detail drawn under the hall spot (a set marked `"bases": true`). Loading adds each main base's start to `playerStarts` and each fruit to `entities` (its placement id the base's); writing leaves them out. Place and convert them with the editor (MCP `map_place`, `map_convert_bases`).
- `playerStarts` (older maps, tests, and starts without a base: a hero map's seats): `[{player, x, z, setup?, mainFort?, team?}]`, where `setup` is a race starting setup id such as `setup.ants`; `team` (1–4) locks the seat's lobby team (D198), as a main base's `team` does.
- `entities`: pre-placed units, buildings and items: `{id, definition, position: {x, y}, rotation, owner: "none" | "player.N", initialState?, appearance?: {asset, scale}}`.
  - An item placed with owner `none` lies on the ground for a hero to pick up (a hidden cache, a dead scout's satchel).
  - Neutral features (skill **canopy-definitions**): a breakable crate or rubble drops `initialState.inventory` (`{"item.moon-dew": 1}`) or a roll of `initialState.lootPool`, else its definition's loot; a shop sells `initialState.wares` in place of its definition's. Buildings turn in quarter turns (`rotation` 0, 90, 180, 270): rubble 12 × 4 closes a gap either way.
- `camps`: neutral camps: `{id, members, home, aggroRange, leash, aggression, lootPool}`.
- An entity's `vital: true` (a building) judges its owner's team: on a map that marks any, a team is out once all its vital buildings fall (D198).
- `landscape.environment`: `{hour, playing, weather?, dayMinutes?}`: the hour the match starts at, whether time passes from it, and how many minutes of match time a whole day takes while it does (1–1440; the game's 10 when absent). The hour only times the biome's ambience (day and night loops); the light is the atmosphere's whatever the hour (D182). A mission that turns slowly from dusk to night sets a long day: 240 minutes moves the clock six minutes a minute (18:30 to 21:00 in 25 minutes). `weather` names a weather (`weather.<name>`, `landscape/weather/`, skill **canopy-assets**; its atmosphere's default when absent) that adds motes to the map, never a change of light: the base game has `weather.fireflies` (D92: gold fireflies drifting low in swarms), `weather.rain` and `weather.snow`. `just shot --weather <id>` previews any map under another weather.
- The map's own look (D118), in `landscape.environment`: `atmosphere` (an atmosphere id; its biome's default when absent) and `fog`, merged field by field over that atmosphere's (`distance` and `height` fog as the atmosphere's, skill **canopy-assets**; `max: 0` turns one off). Precedence: the biome's default atmosphere, the map's atmosphere, the map's weather (it replaces the atmosphere's default), then the map's fog fields. A map has no light or grade of its own. Every section is strict: a key the format does not know (a typo, `light`, `grade`) is an error. `{"fog": {"distance": {"style": "exponential", "color": "#2c3a30", "density": 0.02}}}` is a misty forest. `water` (D171) names a shared water profile (`landscape/water/`, skill **canopy-assets**; the base game has `water.enchanted-forest`) for the map's water; its biome's when absent (the Map panel's Visuals: Water). A map may not carry a one-off look (D170): no shipped map sets an atmosphere of its own or a water that is not a shared profile. `just shot --atmosphere <id>` previews another atmosphere, `--water <id>` another water.
- `mission`: `{victory?, objectives, regions, players, cameras, options?, stats?}`; the script is in `mission.lua`. `options` are choices the lobby offers before the match (D204: `[{id, name, choices: [{id, name}]}]`, names as text keys, the first choice the default), read by `Match.GetOption(id)`. `stats` are the map's own unit stats shown in the selection panel (D206: `[{id, name, icon?, description?}]`), set by `Unit.SetStat`. Any map may have one (D198, docs/campaign.md "Maps of their own"): a map is a mission only inside a campaign; `victory` `skirmish` plays a map of its own by skirmish rules, its players on lobby teams (`team: 1`–`4`), the script optional. `cameras` are the saved cameras its scenes cut and blend to (`{id, x, y, height?, distance, pitch, yaw, fov, roll?}`, placed in the map editor; docs/campaign.md "Scenes" has them and the scene functions). Everything about the campaign (its order, the loading art and story, the player's race, the hero level cap, the tech) is the campaign's `campaign.json` (docs/campaign.md "Formats"), so a mission map plays on its own too. A mission needs no player starts: a player with a start gets its race's base as in a skirmish, a player without one begins with only what `entities` places for it. The mission script decides the outcome (`Match.Win()`, `Match.Lose()`); losing every building ends nothing by itself.

map.json has no `terrain` section (D82): a map is made of blocks, and its ground, cliffs and dressing are generated from them by its biome at load (D80). A map in the old format (painted ground layers) is refused.

## Terrain grids

A map is made of **blocks** (D80, `crates/content/src/map/blocks.rs`), **one per cell** (D190: a block is a 1 m column, so cliff outlines, shores and kinds have 1 m resolution): `blocks.grid` is what it is authored as, and the block editor (or MCP `map_blocks`) writes it together with the grids it makes (`Blocks::apply`), which the simulation reads and which are stored so a map plays the same forever. Never write heights without their blocks.

**Levels and voids.** A block stands at one of **16 levels** (0–15), 3 m each (`LEVEL_HEIGHT`, `MAX_LEVEL` in `blocks.rs`), so a cliff can drop up to 45 m as Warcraft III's do; flat ground is level 1, level 0 lies under it for water and hollows. Ground heights range from -16 to 48 m. A **void** block (kind 7) is a bottomless chasm: closed (never walked or built on), its ground for the simulation a level under the lowest ground (`VOID_HEIGHT`, -3 m, whatever its block's level), so sight passes over it as over low ground and a void never lifts the ledges round it. Nothing is drawn there: the generator sinks it under its ledges' rims and their faces fall into the biome's abyss (`blocks.abyss` in the biome: `color`, `fade` metres, `depth` to the floor, face `slope`; `#04050a`, 16, 28 and 0.25 by default; the Depth Bench shows them), into which everything under a rim fades, bodies falling in included. Flyers keep to the rim's height over it, and the camera never sinks into it.

**Shape** (D122). Within its level, the ground can be sculpted: `shape.grid` holds one offset **at every cell corner** (D190; four times Warcraft III's per-tile-corner ground height), in centimetres over the level, ±6 m. Hills, slopes and hollows are walkable ground; sight, high ground, cliffs, pathing and every other rule keep to the levels (the simulation's `heights.grid` is made from levels alone). Corners touching water, ice, a ramp or a void stay at zero (the map check refuses others); a corner on a cliff edge is shared by its top and foot, so the drop stays its levels' height. A building needs a footprint whose sculpted ground varies by at most 1 m. The terrain's vertices are the corners themselves, and units, buildings and scenery stand on the surface they make. The brushes keep neighbouring corners within 75 cm (a level over 4 m, `MAX_SHAPE_SLOPE_CM`). Sculpt with the block editor's Shape mode or MCP `map_shape` (skill canopy-editor); never write `heights.grid` to shape ground. Shape Bench (`base/maps/showcase/shape-bench.utcm`, `tools/maps/shape_bench.py`) shows each case.

**Ground details** (D133). `details.json` holds the flat stones, pebbles, cracks, stains and leaves pressed onto the ground: `{"details": [{set, piece, x, z, yaw, size}]}`, each a piece of one of the biome's detail sets (`landscape/details/<id>.json`, skill canopy-assets) at `x`, `z` in world cells, turned by `yaw` radians (left out when zero), `size` metres across. At most 100,000; the file is absent while there are none. They are pictures on the ground, shown only: pathing, the simulation and the checksum never read them. The set's groups draw in its order and the list's order decides within a group. Lay them with the block editor's Detail brush (N) or MCP `map_details` (skill canopy-editor); a detail naming a set or piece the biome lacks is skipped with a warning.

**Ramp objects** (D160, `crates/content/src/map/ramp.rs`). The editor's ramps and hills are objects in `terrain/ramps.json` (`{"ramps": [{x, z, fall, width, length, cut, edges}]}`): `x`, `z` the world cell where it meets a cliff's edge (the middle of its opening, its ends on cell corners), `fall` one of `n ne e se s sw w nw` (straight out from the edge, downhill), `width` and `length` in cells (4–64, the width even; along a diagonal a cell's diagonal, 1.41 m), `cut` the cells of its length cut into the plateau (0 lies before the cliff, `length` all in a notch), `edges` `straight` (hard sides, walls) or `natural` (a hill: sand spills past the walkable middle no steeper than `FLANK`, its foot one line, straight across the front and a wide flat arc back to the cliff, meeting it square; its numbers in `FOOT`). The ground is made from it (`Blocks::ramp_ground`): the middle replaces the blocks' heights, the spill only raises them, and the generator reads its cells as a ramp's and a hill's, so its walls go through the one decision every cliff does (D159). The blocks under it never change: removing it leaves the cliff exactly as it was. It falls a level over 8 cells at the steepest (`CELLS_PER_LEVEL`), so it may climb several levels when long enough. `validate` (the editor's check) refuses one off a cliff's edge, off the map, too short or over another. Lay them with the block editor's Ramp tool or MCP `map_ramps` (skill canopy-editor); no migration: old ramp and slope blocks stay as they are.

**Outlines** (D191, `crates/content/src/map/outline.rs`). Cliffs and plateaus drawn as curves are objects in `terrain/outlines.json` (`{"outlines": [{id, points, sharp?, level, kind, settings?}]}`), in stacking order, the last on top: `points` the control points `[x, z]` in world metres (at least 3, a closed loop; the curve is a centripetal Catmull-Rom, smooth through every point), `sharp` the indices of the points that are corners (none by default), `level` one of the block levels (0–15, never a free height), `kind` `ground`, `closed` (rock) or `void`, `settings` per control point index (`{"3": {"seed": 1}}`) read "from this point on along the curve" until a later point sets the same field: today only `seed` (the rock kit's rocks along the walls there, D193; walls of no outline keep seed 0 and their rocks); later fields join the same object, and unknown fields are refused. Whenever the outlines change they are laid into the cells (`outline::rasterise`): a cell takes the level and kind of the topmost outline its middle lies in, and where the curve crosses it from corner to corner the higher side with a diagonal cut towards the lower, so the walkable edge lies within about half a metre of the curve (each wall falls in the metre beyond it); cells outside every outline keep the **base layer**. `blocks.grid` holds the result, so the grids made from it and the map's play never depend on the curve maths; `terrain/blocks-base.grid` (the same 4 bytes per cell) holds the base layer under them while the map has outlines, so moving or removing an outline gives back what lay under it. Cell edits go into the base layer (one under an outline stays hidden under it). The map check refuses an outline with under 3 points or no area, a level over 15, a point off the map (halo included) or a taken id. Draw them with the block editor's Outline tool or MCP `map_outlines` (skill canopy-editor). Kind `water` makes a **lake** (below).

**Curves: lakes, ramps on outlines, rivers, hills** (D191, `crates/content/src/map/curves.rs`). `terrain/curves.json` holds `{"lakes": [...], "ramps": [...], "rivers": [...], "hills": [...]}` (each list left out while empty; the file absent without any); everything they make is stored in the cells and grids, so the simulation never reads them.
- **Lakes** `{outline, surface, depth}`: the free water of the water outline `outline` (metres). Its cells become water at the level whose water lies nearest the surface (`round((surface + 0.75) / 3)`), shallow when `depth` ≤ 0.5 m, else deep; `water-heights.grid` takes `surface` and `heights.grid` the bed `surface − depth`. Edges are sheer. A water outline without a lake is deep water at its own level.
- **Ramps on outlines** `{outline, along, width, length, cut?, edges?, direction?}`: a D160 ramp on outline `outline`'s edge at `along` (control point `floor(along)` and the share of the way to the next), falling along the curve's normal there, `out` (default, down out of the outline) or `in` (down into it); `width`, `length`, `cut` in metres (4–64, 8 m of length a level), `edges` `straight` or `natural`. It moves with the outline's points; adding or removing a point keeps it where it stands. Its ground is made with the placed ramps' (`Blocks::ramp_ground`).
- **Rivers** `{id, points, sharp?, surface[], width[], depth[]}`: an open curve (at least 2 points), a value per control point (a shorter list repeats its last), interpolated along it. Cells within its width take water (level from the surface), the surface and bed at their vertices the river's own, sloping along it; it flows downhill. Where the surface falls faster than a metre a metre it is a **waterfall** (two points close together with surfaces a level apart): deep, white, foam spreading 4 m below. `water-flow.grid` is made from the rivers while a map has any.
- **Hills** `{id, points, sharp?, height, falloff}`: a closed curve raising (or, below zero, sinking) the shape inside it by `height` metres (±6), eased in over `falloff` metres (≥ 1) from the curve and out before locked corners; hills add to what the brushes made, so removing one gives the brushed shape back.

The map check refuses lakes on missing or non-water outlines, depths off 0–12 m, ramps that cannot stand (the same reasons as placing them), rivers and hills with too few points, points off the map, widths off 1–64 m, heights over ±6 m, falloffs under 1 m. Author them in the map editor's Layout (Outlines with kind Water and Add ramp, Rivers, Hills) or with MCP `map_outlines` (lakes, `add_ramp`…), `map_rivers` and `map_hills` (skill canopy-editor).

**Ramps of blocks** (D80, D140). A ramp is a region of connected ramp blocks (kind 1) of one level and one direction (the high nibble of the cut byte: 1–8 falling east, south-east, south, south-west, west, north-west, north, north-east; 0 finds its own way down): one plane falling from their level to the level below across the whole region, as wide and long as it is. A diagonal ramp's staircase has its teeth cut, so its ends and sides run straight at 45°. Its sides' walls fall with it. Stamp ramps with the block editor's Ramp tool (R) or MCP `map_blocks` `ramp` (skill canopy-editor): they fit only across one level's drop.

**Slopes** (D128, `crates/content/src/map/slope.rs`). A natural hill joining two levels with no wall is a **slope region**: connected slope blocks (kind 8). It needs no grid of its own: the levels it joins are its neighbours' (the lowest and highest blocks round it), and its surface rises between them by distance to each side (integer chamfer distances, a smoothstep across), meeting both without a step. Unlike the shape, a slope is in `heights.grid`, so the simulation walks it as it walks a ramp (cells no steeper than a 90 cm step), placement follows D44's footprint rule, and pathing, the map check and the H view agree. A slope's own level byte is the side it was made from; a region with no two levels round it is flat ground. It needs 8 cells across per level (the map check refuses a region units cannot climb anywhere). Its flanks (D158) rise from the lower ground beside it no steeper than 70 cm a cell (`FLANK`; steeper only on a hill too narrow to reach its top otherwise), so where a hill meets the cliff it leans on, the cliff stands on as a wall down to the hill and the hill turns along its foot; no other wall stands on its cells, and the Shape brushes sculpt on top of it. Heights are made once and stored (Rebuild hills is gone with D160: old hills stay as saved). The editor makes hills as ramps with natural edges now (D160); only MCP `map_blocks` `slope` still makes slope regions (the authoring scripts). Take one away whole, flat at its lower level, with the Slope tool's Remove hill or `unslope` (skill canopy-editor).

The terrain covers the playable square plus a 16-cell halo on every side:
- `span = size + 32` cells;
- `vertices = span + 1` per side;
- index `z × side + x`, starting at world coordinate -16.

| File | Samples | Values |
|---|---|---|
| `blocks.grid` | 4 bytes per cell (D190) | level (0–15), kind (0 ground, 1 ramp, 2 forest floor, 3 rock, 4 shallow, 5 deep, 6 ice, 7 void, 8 slope), cut (a diagonal across the cell) and ramp direction, face style (`blocks.rs`) |
| `heights.grid` | f32 per vertex | made from the blocks |
| `water-heights.grid` | f32 per vertex | made from the blocks; -17 means dry |
| `water-flow.grid` | 4 bytes per cell | x, z (128 still), foam, profile (0 = the biome's water); made from the rivers and drawn on maps with rivers (D191), otherwise kept in the format, not drawn (D182) |
| `blocked.grid` (optional) | u8 per cell | made from the blocks: nonzero is closed (forest floor, rock, void), never walked or built on |
| `shape.grid` (optional) | i16 per vertex, `(span + 1)²` | the sculpted ground in cm over its level (D122, D190); absent means flat levels |
| `ramps.json` (optional) | JSON | the ramp objects (D160), `{"ramps": […]}`; their ground is in `heights.grid` |
| `outlines.json` (optional) | JSON | the outlines (D191), `{"outlines": […]}`; what they make is in `blocks.grid` |
| `blocks-base.grid` (with outlines or rivers) | 4 bytes per cell | the base layer under the outlines and rivers (D191), as `blocks.grid` |
| `curves.json` (optional) | JSON | lakes, ramps on outlines, rivers and hills (D191), `{"lakes", "ramps", "rivers", "hills"}`; what they make is in the cells and grids |
| `paint.grid` (optional) | u8, 2 samples per cell, `(2 · span + 1)` wide, one slice of rows per layer | the painted ground (D188): the weights (0–255) of the biome's ground layers after the base, slice k its layer k + 1; the base takes what they leave; render only |
| `walls.grid` (optional) | u8 per cell | the walls painted cell by cell (D125): 0 the biome's wall (its `cliff` texture and `kit`), n its `blocks.walls[n - 1]` (a texture and optionally a cliff kit); a wall takes the cell at its top |
| `grass-cover.grid` (optional) | u8 per cell | grass painted cell by cell (D127): 0 none, n the biome's `grass[n - 1]`; render only, drawn as blades |

A `.grid` file is a 16-byte header, then the samples:

| bytes | field |
|---|---|
| 4 | magic `UTCG` |
| 1 | format, 1 |
| 1 | sample type: 1 `f32`, 2 `u8`, 3 four `u8` (water flow), 4 `i16` (the shape) |
| 1 | codec: 1 zlib |
| 1 | filter: 1 byte-shuffled (multi-byte samples), 0 for `u8` |
| 4 | width in samples, little-endian `u32` |
| 4 | height, the same |
| … | the samples, little-endian, shuffled, zlib-compressed |

(Python: `struct.unpack("<4sBBBBII", data[:16])`.) **Shuffling** stores the samples' first bytes, then all their second bytes, and so on (a sample of n bytes makes n planes): with `b` the raw little-endian bytes and `n` the sample size, the file holds `b[0::n] + b[1::n] + … + b[n-1::n]`, compressed. Samples come back bit-exact (`crates/content/src/map/grid.rs`). Heights and the grids beside them are made from the blocks (`Blocks::apply`, by the editor or MCP `map_blocks`): write `blocks.grid` and let them be made, never the heights alone.

## Scenery

`scenery.json` objects: `{id, asset, x, z, elevation, yaw (radians), scale, heightMode, visible, locked}`. `asset` is a scenery id (`scenery.woodland-pine-a`, skill **canopy-assets**).

Optional, all shown only (D118; the simulation never reads them, and an object without them looks as before):
- `pitch`, `roll`: lean in radians around world X and Z, at most a quarter turn each; the model turns by `Rz(roll)·Rx(pitch)·Ry(yaw)`. Blockers and pathing keep to `yaw` alone.
- `tint`: `#rrggbb` multiplying the model's colour (Warcraft's per-doodad vertex colour); white keeps it.
- `light`: changes to its scenery's light, each field replacing the definition's (`{"intensity": 0}` puts a torch out, `{"color": "#4080ff"}` turns it blue), or a light of its own on scenery without one (then `color`, `intensity` and `range` are needed). Same fields as a scenery `light`: `x, y, z, socket, color, intensity, range, falloff, flicker`.
- `effects`: looping effects it plays besides its scenery's (`[{effect, socket?, x?, y?, z?}]`, at most 4 together).

```json
{"id": "torch-7", "asset": "scenery.example-torch", "x": 41.5, "z": 18.2, "yaw": 1.2,
 "pitch": 0.12, "roll": -0.05, "tint": "#d8c8b0",
 "light": {"color": "#ffa040", "range": 9}, "effects": [{"effect": "effect.fire.torch", "y": 1.6}]}
```

- `patch`: the id of the patch (D169) that made it. Patches (`patches.json`: `{"patches": [{id, recipe, seed, density, outline}]}`, `outline` rings of world `[x, z]` filled even-odd, `recipe` a `landscape/patches/` id) are the editor's authoring data: the simulation and the renderer never read them, only the scenery and ground details (`details.json` entries carry `patch` too) they made. A patch whose recipe paints a soil also owns those `ground.grid` cells: its `painted` runs (`[z, x, length, value before]`) put them back when it is made again or deleted. Making a patch again or deleting it takes away everything tagged with it; a piece moved or turned by hand loses its tag. Make and change them with the block editor's Patch tool or MCP `map_patch`, never by hand.

The editor keeps these fields as it moves and copies objects. The map check holds them in range; the content check (with the map) knows the effects and that a light is whole.

The editor's Scatter brush (MCP `map_scatter`, skill canopy-editor) lays sets of scenery as ordinary objects.

Order matters. The simulation turns each harvestable piece standing on playable ground into a resource, numbered in object order. Only the first one on a cell counts. The base game's trees are not harvestable (D62): they are scenery whose blockers close the ground.

**Substance Deposits** (`building.neutral.corrupted-root`) are entities. A race's Substance Well is built exactly on one (`placementOn`), so place each on flat, open, dry ground every army can walk to, with its 8-cell footprint on the building lattice (edges at -0.5 + 2k) and its 2-cell clearance free of trees and other buildings.

## Reading and writing in code

```rust
let map = canopy_content::map::package::load(path)?;          // reads and checks; a UtcMap
canopy_content::map::package::write(&map, "my-map", "1.0.0", out)?;
let summary = canopy_content::map::package::summary(path)?;   // menus: without the terrain
let files = canopy_content::map::library(data)?;              // the base package's maps
```

In memory a map is one `UtcMap`. Its JSON form (`UtcMap::parse`, grids as base64) is what tests build fixtures with.

## Identity

A map's identity is its package digest (its `.json`, `.lua` and `.grid` files). Saves record it, and multiplayer clients compare it before a match starts. Any change to those files makes a different map. Re-saving with identical content gives identical bytes.

## Testing a map

```bash
canopy check <map.utcm>                                # the game's binary: the content, map, mission and text checks; exit 1 on a problem
just check-package <map.utcm>                          # the same in a repository checkout
canopy watch --map <id or map.utcm> --minutes 20      # the game's binary: plays it headless, a computer in every seat; --json, --help
canopy autoplay <mission.utcm>                         # a mission with its autoplay plan (docs/campaign.md "Autoplay")
just map-watch --map <id or map.utcm> --minutes 20     # the same watch in a repository checkout
just shot --map <id> --camera <x>,<z>,<zoom> --out target/shots/m.png
cargo test -q -p canopy-content --test map_shipped     # engine developers: every shipped map loads and passes the rules
cargo run --release -p canopy-sim --example ai_duels -- --data .   # AI duels on every map
```

The headless tools (`canopy watch` and `canopy autoplay`, which are `map_watch` and `autoplay` in a checkout, `match_bench`, `mission_playtest`, `mission_walk`, `lab`) take a map by id or by its `.utcm` folder, find maps outside `base/maps/{campaign,skirmish,test}` with `--package <campaign, map or folder of maps>`, and say which folders of `base/maps/` they do not read when a map is missing. The player's own maps are in the user folder's `maps/` (macOS `~/Library/Application Support/com.jt.canopy/maps`, Windows `%APPDATA%\jt\canopy\data\maps`, Linux `~/.local/share/canopy/maps`): `canopy check` finds them by id, the tools with `--package <that folder>`.
