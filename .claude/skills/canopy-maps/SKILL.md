---
name: canopy-maps
description: The map package format of Under the Canopy (.utcm): what each file holds, terrain grids, scenery placement, starts, camps, missions, previews, and how maps are found, identified and tested. Use when reading, generating, converting or editing maps.
---

# Map packages

A map is a package (skill **canopy-packages**): a folder named `<id>.utcm`.
- **Shipped maps:** `base/maps/<group>/` (groups: `skirmish`, `campaign`, `showcase`). A campaign's missions live in its package instead: `base/campaigns/<id>.utcc/missions/<map>.utcm` (docs/campaign.md).
- **Player maps:** the user folder's `maps/` (own) and `downloads/` (received).

Authority:
- `crates/content/src/map/package.rs` (the container);
- `map/mod.rs` (the in-memory `UtcMap`);
- `map/authoring.rs` (terrain);
- `map/check.rs` and `map/validate.rs` (rules).

```
frozen-dream.utcm/
├─ package.json     id (the map id), kind "map", name (shown in menus), description, version
├─ map.json         everything but the terrain and scenery
├─ scenery.json     {"objects": [...]}: placed scenery, in order
├─ details.json     {"details": [...]}: ground details, in drawing order (optional, D133)
├─ patches.json     {"patches": [...]}: the editor's procedural patches (optional, D169)
├─ terrain/         the blocks, and the grids they make (.grid files)
├─ mission.lua      the mission script (missions only)
└─ preview.webp     the menus' picture (cooked into the pack as maps/<id>/preview.webp)
```

## map.json

The main fields:
- `size`: cells per side, any multiple of 32 from 128 to 2048 (`MAX_MAP_SIZE`, D117).
- `playable` (optional): `{x, z, width, height}` in cells, the part play happens in. Around it is a border of scenery nobody enters (unwalkable, unbuildable); the camera, minimap and preview frame it. Starts stand at least 8 cells inside it. The block editor outlines it and sets its border.
- `biome` (any biome of the map's packages, `landscape/biomes/<id>.json`; `wood-grave` when absent). The base game has one biome, `wood-grave`, and every shipped map names it (D170); `sandbox`, `initialExploration`.
- `bases` (D167, `crates/content/src/map/bases.rs`): `[{id, kind, player?, x, z, turn, fruit, nectar?, decal?}]`. A base is a hall spot (the main hall's 20 × 20 footprint, its middle `x`, `z` on the building lattice: 4k + 1.5) and its fruit site (`fruit`: a fruit kind, a definition with `harvesting.spots`), `BASE_GAP` (12) cells of open ground between their edges (fixed by design: the closest any Nectar drop-off may stand to a fruit, a mission's hall included), on the side `turn` names (`n ne e se s sw w nw`, north z = 0), turned so its gnaw spots face the hall. `kind` `main` (`player` 1–8: the game puts that player's starting hall and workers there; a map's players are its main bases, P1…Pn without gaps) or `expansion` (nobody's). `nectar` overrides the kind's yield; `decal` `{set, piece}` is a ground detail drawn under the hall spot (a set marked `"bases": true`). Loading adds each main base's start to `playerStarts` and each fruit to `entities` (its placement id the base's); writing leaves them out. Place and convert them with the editor (MCP `map_place`, `map_convert_bases`).
- `playerStarts` (older maps and tests only): `[{player, x, z, setup, mainFort}]`, where `setup` is a race starting setup id such as `setup.ants`.
- `entities`: pre-placed units, buildings and items: `{id, definition, position: {x, y}, rotation, owner: "none" | "player.N", initialState?, appearance?: {asset, scale}}`.
  - An item placed with owner `none` lies on the ground for a hero to pick up (a hidden cache, a dead scout's satchel).
  - Neutral features (skill **canopy-definitions**): a breakable crate or rubble drops `initialState.inventory` (`{"item.moon-dew": 1}`) or a roll of `initialState.lootPool`, else its definition's loot; a shop sells `initialState.wares` in place of its definition's. Buildings turn in quarter turns (`rotation` 0, 90, 180, 270): rubble 12 × 4 closes a gap either way.
- `camps`: neutral camps: `{id, members, home, aggroRange, leash, aggression, lootPool}`.
- `stamps`: scenery placed with walk surfaces.
- `landscape.environment`: `{hour, playing, weather?, dayMinutes?}`: the hour the match starts at, whether time passes from it, and how many minutes of match time a whole day takes while it does (1–1440; the game's 10 when absent). A mission that turns slowly from dusk to night sets a long day: 240 minutes moves the clock six minutes a minute (18:30 to 21:00 in 25 minutes). `weather.kind` adds to the biome's look: `clear`, `rain`, `snow`, `godRays` (sun in shafts), `spores`, or `enchantedForest` (D92: a warm golden evening sun high enough to reach clearings, cool violet-blue shade, a richer grade and gold fireflies drifting low in swarms). `canopy shot --weather <kind>` previews any map under another weather.
- The map's own light (D118, as Warcraft III maps set their own fog and light), in `landscape.environment`: `atmosphere` (an atmosphere id; its biome's default when absent) and single fields over that atmosphere's, each merged field by field: `light` (`sunTint`, `sunStrength`, `sunDirection`, `sunHeight`, `ambientTint`, `ambientStrength`, `skyTint`, `fillStrength`, `shadowSoftness`), `grade` (`exposure`, `contrast`, `saturation`, `shadowTint`, `highlightTint`, `splitStrength`, `shadowLift`, `vignette`) and `fog` (`distance` and `height` fog as the atmosphere's, skill **canopy-assets**; `max: 0` turns one off). Precedence: the biome's default atmosphere, the map's atmosphere, the map's hour and weather (the map's weather replaces the atmosphere's default), then the map's single fields (final, though the hour and weather still scale the light they describe; neither ever changes the fog). `{"fog": {"distance": {"style": "exponential", "color": "#2c3a30", "density": 0.02}}}` is a misty Wood Grave. `water` (D171) names one of the shared water presets (`water.still-pond`, `water.forest-pond`, `water.breezy-lake`, `water.wild-water`, skill **canopy-assets**) for the map's water; its biome's when absent (the Map panel's Visuals: Water). A map may not carry a one-off look (D170): no shipped map sets an atmosphere of its own or a water that is not a preset. `canopy shot --atmosphere <id>` previews another atmosphere, `--water <id>` another water.
- `mission`: `{objectives, regions, players, cameras}`; the script is in `mission.lua`. `cameras` are the saved cameras its scenes cut and blend to (`{id, x, y, height?, distance, pitch, yaw, fov, roll?}`, placed in the map editor; docs/campaign.md "Scenes" has them and the scene API). Everything about the campaign (its order, the loading art and story, the player's race, the hero level cap, the tech) is the campaign's `campaign.json` (docs/campaign.md "Formats"), so a mission map plays on its own too. A mission needs no player starts: a player with a start gets its race's base as in a skirmish, a player without one begins with only what `entities` places for it. The mission script decides the outcome (`mission.win()`, `mission.lose()`); losing every building ends nothing by itself.

map.json has no `terrain` section (D82): a map is made of blocks, and its ground, cliffs and dressing are generated from them by its biome at load (D80). A map in the old format (painted ground layers) is refused.

## Terrain grids

A map is made of **blocks** (D80, `crates/content/src/map/blocks.rs`): `blocks.grid` is what it is authored as, and the block editor (or MCP `map_blocks`) writes it together with the grids it makes (`Blocks::apply`), which the simulation reads and which are stored so a map plays the same forever. Never write heights without their blocks.

**Levels and voids.** A column stands at one of **16 levels** (0–15), 3 m each (`LEVEL_HEIGHT`, `MAX_LEVEL` in `blocks.rs`), so a cliff can drop up to 45 m as Warcraft III's do; flat ground is level 1, level 0 lies under it for water and hollows. Ground heights range from -16 to 48 m. A **void** column (kind 7) is a bottomless chasm: closed (never walked or built on), its ground for the simulation a level under the lowest ground (`VOID_HEIGHT`, -3 m, whatever its column's level), so sight passes over it as over low ground and a void never lifts the ledges round it. Nothing is drawn there: the generator sinks it under its ledges' rims and their faces fall into the biome's abyss (`blocks.abyss` in the biome: `color`, `fade` metres, `depth` to the floor, face `slope`; `#04050a`, 16, 28 and 0.25 by default; the Depth Bench shows them), into which everything under a rim fades, bodies falling in included. Flyers keep to the rim's height over it, and the camera never sinks into it.

**Shape** (D122). Within its level, the ground can be sculpted: `shape.grid` holds one offset per **block corner** (every 4 cells, Warcraft III's per-tile-corner ground height), in centimetres over the level, ±6 m. Hills, slopes and hollows are walkable ground; sight, high ground, cliffs, pathing and every other rule keep to the levels (the simulation's `heights.grid` is made from levels alone). Corners touching water, ice, a ramp or a void stay at zero (the map check refuses others); a corner on a cliff edge is shared by its top and foot, so the drop stays its levels' height. A building needs a footprint whose sculpted ground varies by at most 1 m. The look interpolates the corners smoothly (Catmull-Rom), and units, buildings and scenery stand on it. Sculpt with the block editor's Shape mode or MCP `map_shape` (skill canopy-editor); never write `heights.grid` to shape ground. Shape Bench (`base/maps/showcase/shape-bench.utcm`, `tools/maps/shape_bench.py`) shows each case.

**Ground details** (D133). `details.json` holds the flat stones, pebbles, cracks, stains and leaves pressed onto the ground: `{"details": [{set, piece, x, z, yaw, size}]}`, each a piece of one of the biome's detail sets (`landscape/details/<id>.json`, skill canopy-assets) at `x`, `z` in world cells, turned by `yaw` radians (left out when zero), `size` metres across. At most 100,000; the file is absent while there are none. They are pictures on the ground, shown only: pathing, the simulation and the checksum never read them. The set's groups draw in its order and the list's order decides within a group. Lay them with the block editor's Detail brush (N) or MCP `map_details` (skill canopy-editor); a detail naming a set or piece the biome lacks is skipped with a warning.

**Ramp objects** (D160, `crates/content/src/map/ramp.rs`). The editor's ramps and hills are objects in `terrain/ramps.json` (`{"ramps": [{x, z, fall, width, length, cut, edges}]}`): `x`, `z` the world cell where it meets a cliff's edge (the middle of its opening, its ends on the block lattice), `fall` one of `n ne e se s sw w nw` (straight out from the edge, downhill), `width` and `length` in blocks (1–16; along a diagonal a block's diagonal), `cut` the blocks of its length cut into the plateau (0 lies before the cliff, `length` all in a notch), `edges` `straight` (hard sides, walls) or `natural` (a hill: sand spills past the walkable middle no steeper than `FLANK`, its foot one line, straight across the front and a wide flat arc back to the cliff, meeting it square; its numbers in `FOOT`). The ground is made from it (`Blocks::ramp_ground`): the middle replaces the blocks' heights, the spill only raises them, and the generator reads its cells as a ramp's and a hill's, so its walls go through the one decision every cliff does (D159). The blocks under it never change: removing it leaves the cliff exactly as it was. It may climb several levels when it is at least as many blocks long. `validate` (the editor's check) refuses one off a cliff's edge, off the map, too short or over another. Lay them with the block editor's Ramp tool or MCP `map_ramps` (skill canopy-editor); no migration: old ramp and slope blocks stay as they are.

**Ramps of blocks** (D80, D140). A ramp is a region of connected ramp columns (kind 1) of one level and one direction (the high nibble of the cut byte: 1–8 falling east, south-east, south, south-west, west, north-west, north, north-east; 0 finds its own way down): one plane falling from their level to the level below across the whole region, as wide and long as it is. A diagonal ramp's staircase has its teeth cut, so its ends and sides run straight at 45°. Its sides' walls fall with it. Stamp ramps with the block editor's Ramp tool (R) or MCP `map_blocks` `ramp` (skill canopy-editor): they fit only across one level's drop.

**Slopes** (D128, `crates/content/src/map/slope.rs`). A natural hill joining two levels with no wall is a **slope region**: connected slope columns (kind 8). It needs no grid of its own: the levels it joins are its neighbours' (the lowest and highest columns round it), and its surface rises between them by distance to each side (integer chamfer distances, a smoothstep across), meeting both without a step. Unlike the shape, a slope is in `heights.grid`, so the simulation walks it as it walks a ramp (cells no steeper than a 90 cm step), placement follows D44's footprint rule, and pathing, the map check and the H view agree. A slope's own level byte is the side it was made from; a region with no two levels round it is flat ground. It needs 2 blocks across per level (the map check refuses a region units cannot climb anywhere). Its flanks (D158) rise from the lower ground beside it no steeper than 70 cm a cell (`FLANK`; steeper only on a hill too narrow to reach its top otherwise), so where a hill meets the cliff it leans on, the cliff stands on as a wall down to the hill and the hill turns along its foot; no other wall stands on its cells, and the Shape brushes sculpt on top of it. Heights are made once and stored (Rebuild hills is gone with D160: old hills stay as saved). The editor makes hills as ramps with natural edges now (D160); only MCP `map_blocks` `slope` still makes slope regions (the authoring scripts). Take one away whole, flat at its lower level, with the Slope tool's Remove hill or `unslope` (skill canopy-editor).

The terrain covers the playable square plus a 16-cell halo on every side:
- `span = size + 32` cells;
- `vertices = span + 1` per side;
- index `z × side + x`, starting at world coordinate -16.

| File | Samples | Values |
|---|---|---|
| `blocks.grid` | 4 bytes per 4 × 4-cell column | level (0–15), kind (0 ground, 1 ramp, 2 forest floor, 3 rock, 4 shallow, 5 deep, 6 ice, 7 void, 8 slope), cut and ramp direction, face style (`blocks.rs`) |
| `block-paint.grid` (optional) | u8 per cell | 0 keeps the column's kind, else kind + 1 |
| `heights.grid` | f32 per vertex | made from the blocks |
| `water-heights.grid` | f32 per vertex | made from the blocks; -17 means dry |
| `water-flow.grid` | 4 bytes per cell | x, z (128 still), foam, profile (0 = the biome's water) |
| `blocked.grid` (optional) | u8 per cell | made from the blocks: nonzero is closed (forest floor, rock, void), never walked or built on |
| `shape.grid` (optional) | i16 per block corner, `(columns + 1)²` | the sculpted ground in cm over its level (D122); absent means flat levels |
| `ramps.json` (optional) | JSON | the ramp objects (D160), `{"ramps": […]}`; their ground is in `heights.grid` |
| `ground.grid` (optional) | u8 per cell | the ground painted cell by cell (D125): 0 the biome's base, n its terrain layer n |
| `walls.grid` (optional) | u8 per cell | the walls painted cell by cell (D125): 0 the biome's wall (its `cliff` texture and `kit`), n its `blocks.walls[n - 1]` (a texture and optionally a cliff kit); a wall takes the cell at its top |
| `grass-cover.grid` (optional) | u8 per cell | grass painted cell by cell (D127): 0 none, n the biome's `grass[n - 1]`; render only, drawn as blades |

A `.grid` file is:
- a 16-byte header: `UTCG`, format 1, sample type (1 f32, 2 u8, 3 four u8, 4 i16), codec, filter, width, height;
- then the samples, little-endian, byte-shuffled, zlib-compressed.

Samples come back bit-exact (`crates/content/src/map/grid.rs`).

## Scenery

`scenery.json` objects: `{id, asset, x, z, elevation, yaw (radians), scale, heightMode, visible, locked}`. `asset` is a scenery id (`scenery.woodland-pine-a`, skill **canopy-assets**).

Optional, all shown only (D118; the simulation never reads them, and an object without them looks as before):
- `pitch`, `roll`: lean in radians around world X and Z, at most a quarter turn each; the model turns by `Rz(roll)·Rx(pitch)·Ry(yaw)`, like stamps. Blockers and pathing keep to `yaw` alone.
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

A scenery of `type` `water` (D164: lily pads, floating leaves) lies on the water's surface wherever it is placed, riding its swells; `elevation` and `heightMode` do not move it. The editor's Scatter brush (MCP `map_scatter`, skill canopy-editor) lays sets of scenery as ordinary objects.

Order matters. The simulation turns each harvestable piece standing on playable ground into a resource, numbered in object order. Only the first one on a cell counts. The base game's trees are not harvestable (D62): they are scenery whose blockers close the ground.

**Substance Deposits** (`building.neutral.corrupted-root`) are entities. A race's Substance Well is built exactly on one (`placementOn`), so place each on flat, open, dry ground every army can walk to, with its 8-cell footprint on the building lattice (edges at -0.5 + 4k) and its 3-cell clearance free of trees and other buildings.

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
cargo test -q -p canopy-content --test map_shipped                 # every shipped map loads and passes the rules
just shot --map <id> --camera <x>,<z>,<zoom> --out target/shots/m.png
cargo run --release -p canopy-sim --example ai_duels -- --data .   # AI duels on every map
```
