---
name: canopy-editor
description: How Under the Canopy's editor works and how to drive every workbench of it through its tools — the MCP server for agents and the editor's own assistant — documents and undo steps, the check, saving, the text library, maps in blocks, campaigns, the ability stage, the Combat Lab and assets, with the tools' arguments, recipes and pitfalls. Use before editing content through the editor's MCP tools or as the editor's assistant.
---

# The editor and its tools

The editor (`crates/editor`, docs/editor.md) is a mode of the game for authoring the base package. Every change is a typed command grouped into undo steps in one history across all its editors. Its controls, the MCP server and the built-in assistant all use the same commands, so a change from any of them:
- shows at once;
- undoes like the user's own;
- stays in memory until it is saved.

The content formats are in the other skills. Read the matching one before changing that kind of content:
- **canopy-definitions** for units, buildings, items, races and rules;
- **canopy-abilities** for abilities and effects;
- **canopy-maps** for maps, and **canopy-campaign** for missions;
- **canopy-outlines** for ideation: pitching, outlining and picturing campaign steps;
- **canopy-assets** for art, **canopy-icons** for icons, **canopy-sounds** for sounds.

## Starting it

- **The editor:** `just edit` opens it in a window, or use the main menu's Editor entry.
  - Its header's **MCP** chip starts the server, and can make it start with the editor.
  - The robot icon opens the **assistant**.
- **Headless:** `CANOPY_MCP_PORT=<free port> just mcp` serves the same tools without a window. The port is 7431 by default. Several checkouts each use their own port.
  - It prints the `claude mcp add …` command, which carries the token (the user folder's `editor-mcp-token`). Keep the token private.
  - Its edits live in its memory: **save before stopping it**, or they are gone.

## The workbenches (the rail)

| Editor | What it holds | Its own view |
|---|---|---|
| Maps | `maps/<group>/<id>.utcm`; campaigns' mission maps under each campaign | The block editor (D80, its layout D142): maps load from the header's Load dialog and are renamed in place there; the toolbar on the left (Select, Terrain, Ground, Foliage, Doodads, Map, Debug; 1–7) with each category's subtools; the right panel holds the chosen tool's settings, the selection, Map's settings (meta, size, visuals, sun, players, Tech, symmetry, the Lua script) or Debug's views; Blocks, Generated and Split at the view's top |
| Campaigns | `campaigns/<id>.utcc` | The steps list (chapters, stories, missions, cinematics) and its panel |
| Units | `units/**` (heroes under `heroes/`) | Overview: stat card, a hero's levels, bound abilities with hotkeys, trained by |
| Abilities | `abilities/**` | Overview (ranks, the cast to scale, targeting, bound by) and **Stage** (the real simulation casting it) |
| Effects | `effects/**` | Overview: layers on a timeline; **Stage**: the effect playing by itself, again after each end (where it plays, the units, their player colour, the ground) |
| Buildings | `buildings/**`, `items/**`, `loot-pools/**` | Overview: trains, researches, cost, footprint; an item's stats |
| Races | `races/`, `research/`, `resources/`, `behaviors/`, `rules/` | A race's roster and starting setup |
| Assets | `assets/**/asset.json`, `sounds/`, `scenery/`, `landscape/biomes/`, `landscape/water/` | An asset's files, clips and users; Import…, Cook, unused assets |
| Atmosphere | `landscape/atmospheres/` | The workbench (D124): the atmosphere on any map alone, at its four moods or A/B; the mood timeline; every field by section; scopes, Pick, Match reference; New, Clone, Derive |
| Lab | `labs/*.lab.json` beside the package (documents under `@labs/`) | The Combat Lab: a grid, units, orders, the run, tuning, measures and debug layers |

Every document also has **Form** (from its schema) and **JSON** (its text) in the tab bar.

## Documents and commands

- **Paths** go from the package root, as `list_elements` gives them: `units/ants/warrior.json`, `maps/skirmish/frozen-dream.utcm/map.json`, `campaigns/vanguard.utcc/campaign.json`. Lab scenarios are `@labs/<id>.lab.json`.
- **`edit`** takes `label` and `commands`, applied in order as **one undo step**: all of them happen or none does. Each command:
  - `{"op":"set","document":…,"pointer":"/body/maxHp","value":204}` adds or replaces a field or an array entry.
  - `{"op":"insert","document":…,"pointer":"/behaviorSets","index":1,"value":…}` inserts into the **array** at `pointer`. `index` is required; the array's length appends.
  - `{"op":"remove","document":…,"pointer":…}` removes a field or an array entry.
  - `{"op":"create","document":…,"value":{…}}` makes a new document. `{"op":"delete","document":…}` deletes one, and its file goes on save.
  - Terrain grids have `grid` and `patch` commands. Use the map tools instead.
- **Pointers** are JSON pointers: `~1` stands for `/` and `~0` for `~`. A text key such as `unit.ants.warrior.name` needs no escaping.
- **`problems`** waits for the loader's check of the latest edits, which loads the whole package in about 50–90 ms. Call it after every change, and fix what you broke.
- **`save`** writes every changed document in the file format: 2-space JSON, key order kept, a trailing newline.
  - It is refused while the check finds problems, unless `force` is set.
  - Never save unless the user asked.
- **`undo` and `redo`** take back or repeat the last step, whoever made it.
- **`find_uses`** answers before you remove an id. **`rename_id`** rewrites every use, text library keys included, in one step. It refuses an id that already exists.
- **`read_document`** includes unsaved edits. **`document_schema`** gives a document's shape: fields with `format: canopy-id` name another element, and `null` means the kind has no schema, such as text files.
- **`open`** shows a document to the user in its editor.

## The text library (D96)

- **Names and descriptions** live in `text/en/<area>.json`, not in the definitions. The areas are units, buildings, items, abilities, research and races.
  - The keys are `<id>.name` and `<id>.description` (`unit.ants.warrior.name`).
  - A definition with a `name` field is a problem: "text lives in the text library".
- **Campaign text** (D96, skill canopy-campaign) is also by key.
  - Steps' titles are keys such as `campaign.vanguard.prologue.title`, in the campaign's `text/en/campaign.json`.
  - Mission lines are `line.<mission>.<words>`, in the mission map's `text/en/mission.json`.
  - `campaign_steps` returns each title's key and its words (`titleText`).

## Maps (blocks, D80)

- **`create_map`** takes `{id, name, size, biome, folder}`. A map is a multiple of 32 cells from 128 to 2048. Leave `biome` out: the base game has one, `wood-grave` (D170), the default.
- **`map_blocks`** edits the blocks over a box (`from` and `to`), along a line (`points` with `radius`), or inside an outline (`points` with `fill`). Coordinates are **world cells `[x, z]`**, and a block is 4 × 4 cells.
  - **Shaping:** `raise`, `lower`, `level` (with `level`, 0–15: sixteen levels of 3 m, flat ground at 1), `paint` (`kind`).
  - **Kinds** (`paint`, `cells`, `fill`): `ground`, `wall` (forest floor), `rock`, `shallow`, `deep`, `ice`, `void`, or `none` to clear painted cells. A **void** is a bottomless chasm: nothing walks or builds there, no ground is drawn, and the ledges round it fall into the biome's abyss; its level does not matter. In the block editor they are Terrain's Kinds (ground, forest floor, rock, void) and Water (shallow, deep, ice), by whole blocks (Shift C) or cell by cell (C).
  - **Ramp objects and hills** (D160) have their own tool, **`map_ramps`**: `list` (each with its `index` and `levels` [top, bottom]); `place` with `at` (a world point near a cliff's edge: it locks onto the nearest spot where the ramp fits, its middle within 14 cells, falling straight out from the edge, diagonal edges of cut blocks too), `width`, `length` (blocks, 1–16, default 3 each; at least as many as the levels it climbs), `cut` (blocks of it cut into the plateau, 0 to `length`) and `edges` (`straight` or `natural`, a hill); `change` the ramp `index` (or the one under `at`) to new `width`, `length`, `cut` or `edges` (a width of the other parity moves its middle half a block along the edge, its ends staying on the lattice); `remove` it (the cliff as before). Each is one undo step making the ramp's ground again, refused with the reason ("Needs a cliff edge", "Too short: needs 3 blocks", "Overlaps another ramp"). `symmetry` lays the mirror's twin where it fits. In the block editor: Ramp (R; R again switches the edges, **[ ]** the width, Shift-click removes) and Select (a ramp picked by its ground, its panel's steppers and edges, Delete).
  - **Ramps of blocks** (D140, the authoring scripts): `ramp` stamps one centred on `at` (a world point), falling `direction` (`n`, `ne`, `e`, `se`, `s`, `sw`, `w`, `nw`; downhill, north is z = 0), `width` blocks across and `length` blocks along its fall (1–16; 4 and 3 by default). A diagonal counts the blocks along its edges, each a block's diagonal (5.7 cells). It fits only where the ground beyond its top is open (ground, shallow water, ice) and all one level higher than the open ground beyond its foot; then it joins them, its top level found by itself. Elsewhere it is refused with the reason ("Its foot must be one level below its top"): put `at` across the cliff's edge, the ramp reaching onto both levels. `unramp` takes the ramp at `at` away, its upper half back to its top's level and the rest to its foot's. The editor's Ramp tool lays ramp objects instead; its Shift-click still takes these away.
  - **Slopes** (D128): `slope` turns the blocks along a stroke across an edge (`points`, `radius` blocks each side) or inside an outline (`points` with `fill`) into a natural, walkable hill joining the edge's two levels, with no wall. `mode`: `rise` (the lower ground rises, default), `sink` (the upper sinks) or `meet` (halfway). A slope needs 2 blocks across per level: a narrower stroke is widened and the result's `note` says so; a narrower outline is refused. `unslope` levels every hill (slope region) that `points` or one point `at` touch, whole: flat ground at the lower of the two levels it joined, its sculpted shape cleared, one undo step (`radius` defaults to 0). The editor no longer makes slopes (its hills are ramps with natural edges, D160) and Rebuild hills is gone; its Slope tool (J) only removes old hills (hovering highlights the whole hill under the pointer, a click levels it). `slope` stays for the authoring scripts. A hill's flanks fall no steeper than 70 cm a cell; where it meets a cliff, the cliff stands on as a wall down to it. The Shape brushes work on top of a slope.
  - **Cuts:** `cut` and `uncut` work on the block at `to`; `corner` picks which corner.
  - **Corners:** `round` and `unround`.
  - **Cells:** `cells`, `uncells` and `fill` paint kinds cell by cell.
  - **`flat`** starts the map again.
  - **Symmetry:** `symmetry` (`point`, `x`, `z` or `off`) applies to this edit and later ones.
- **`map_shape`** sculpts the ground within its levels (D122): one offset per block corner, ±6 m, as the block editor's **Shape** mode (K) does; one undo step.
  - Ops along a stroke (`points` in world cells, `radius` in blocks, default 3; `falloff` 0–1, default 0.6): `raise` and `lower` by `amount` cm (default 100), `smooth` and `reset` (back to the level) by `strength` 0–1 (default 1), `flatten` to `height` metres (or to the surface where the stroke begins), `roughen` with seeded bumps of up to `amount` cm (`seed`).
  - `set` writes exact offsets: `values` (rows of cm along x, rows along z) from the corner nearest the world point `from`. For scripts and imports.
  - A stroke works once over all it sweeps (each corner by the most the brush reached it), so a longer stroke never raises more. The brushes keep neighbouring corners within a level per block (as steep as a ramp); `set` does not.
  - Corners touching water, ice, ramps or voids stay at their level; a cliff's top and foot share their corners, so cliffs keep their height. `symmetry` works as for `map_blocks`.
  - Slopes are walkable and change nothing in play but where buildings stand (a footprint's ground may vary by at most 1 m); `map_info` reports the shape's range (`shape`), `map_picture` does not show it.
- **`map_details`** lays and erases ground details (D133: stones, pebbles, cracked crust, sand ripples, stains, moss, wet sand, fallen leaves; pictures on the ground, shown only) as the block editor's **Detail** brush (N) does; one undo step.
  - `list`: the sets of the map's biome, their groups (in drawing order: stains under stones, leaves on top), each piece's name and range of sizes in metres, and how many details the map holds. Call it first.
  - `scatter`: lays `pick` (a group, its pieces mixed, or one piece by name) along `points` (world cells): `radius` metres (default 2), `density` 0–1 (how much of the ground under the brush is covered, default 0.2), `size` (against the pieces' own, default 1), `vary` 0–1 (how much of each piece's own size range), `turn` (degrees either way from the stroke's direction, default 180: any way; 0 lays trails along the stroke), `seed`. The same call lays the same details. Pieces of one group never sit in each other, so a second pass over the same ground adds little. A `radius` under 0.25 lays one piece at the first point, turned towards the last.
  - `place`: `items` `[{piece, x, z, yaw (degrees), size (metres across)}]`, exactly as given.
  - `erase`: what lies within `radius` of `points`: with `pick` only that group, else everything.
  - `symmetry` as for `map_blocks` (scatter and erase).
  - Keep the ground calm: a few groups of stones with pebbles trailing off them, a stain under a group, leaves near plants; wide empty sand between. Look with `canopy shot` (details draw in the Generated view and the game, not on the blocks).
- **`map_scatter`** brushes a scatter set's scenery on at a density, as the block editor's **Scatter** brush (U, Foliage) does (D164); one undo step. Every piece is ordinary scenery in `scenery.json`.
  - `list`: the sets (`landscape/scatter/<name>.json`): `id`, `name`, `water` (lays on water only), `scale`, the pieces with their weights. Call it first.
  - `scatter`: lays `set` (its id or name) along `points` (world cells; one point dabs a circle): `radius` metres (default 6, at most 32), `density` 0–1 (how much of the ground under the brush the pieces' footprints cover, default 0.5; pieces keep apart, so above about 0.6 adds little), `mode` (`area` anywhere, `rim` the upper side of a cliff's edge, `foot` a cliff's foot, `bank` beside water; a water set is always `water`, densest at the banks), `reach` (edge modes: cells from the edge, 1–8, default 3), `scale` `[smallest, largest]` (default the set's), `seed` (default 1: the same call lays the same pieces), `symmetry` as for `map_blocks`. It answers `laid` and the count of each piece, or `nothing changed` with why.
  - `erase`: takes the set's pieces whose middle lies within `radius` of `points` away (`erased`).
  - Pieces never land on ramps, hills, cliff faces, water (but water sets), ice or closed ground, keep out of starts (16 cells), buildings, units and camps and other scenery's blockers, and keep apart from the set's other pieces. Pieces with blockers of their own (the giants' moss) close ground: dress rims, banks, islands and the frame, not the fighting ground.
  - Look with `canopy shot` or the Generated view (scenery does not show on the blocks).
- **`map_patch`** makes procedural patches (D169) as the block editor's **Patch** tool (Shift U, Foliage) does: each patch is one object (an outline, a recipe, a seed, a density, in the map's `patches.json`) that lays ordinary scenery and ground details tagged with its id; one undo step each.
  - `list`: the recipes (`landscape/patches/<name>.json`: their bands and ground) and the map's patches (`id`, recipe, density, seed, area, bounds, how many pieces and details it made). Call it first.
  - `create`: a patch of `recipe` (id or name; default the first) with its outline brushed along `points` with `radius` metres (default 12, at most 48; one point is a round patch) or given as `outline` (rings of `[x, z]`, even-odd); `density` 0.1–3 (1, the recipe's own) and `seed` (1). It answers its `id`, `pieces`, `details` and `ms`.
  - `edit`: patch `id` with any of `recipe`, `density`, `seed`, `outline` (replaces it), a stroke `points` + `radius` added (`cut: true` takes it out) and `move` [dx, dz]; it is made again from its seed. Cutting it all away deletes it.
  - `delete`: patch `id` and everything it made.
  - The same patch makes the same pieces; painting onto it leaves the pieces far from the change where they were. Pieces follow the Scatter brush's rules (one ground and level under a footprint, off ramps, water and starts, out of other scenery's blockers). A piece moved or turned by hand (Select, Alt-click) leaves its patch. A recipe's soil is painted on `terrain/ground.grid` and owned by the patch (put back when it goes; a hand's later paint stays). A recipe naming a soil or detail set the map's biome lacks lays none of it (`without` says so).
  - Look with `canopy shot` or the Generated view. Patches dress the frame and the ground between lanes; their big pieces close ground with their blockers.
- **`map_lights`** reads and changes the map's lights and sun (the light layer, M7; one undo step):
  - Lists the placed scenery lights inside `from`/`to` (world cells `[x, z]`; the whole map without them): `id` (the scenery object's), `scenery`, `x`, `z`, `height` over the ground, the effective `color`, `intensity`, `range`, `reach` (range × scale), `falloff`, `flicker`, `out`, and `own` (the fields the placement sets). Also `total`, `out`, the renderer's `budget` (236), `densestGameView` (the most lights a game view at its farthest zoom would hold, and its focus) and the `sun` (`direction`, `height`, `hour`, `comesFrom` as a bearing, `elevation`, which fields the map sets).
  - `set` with `ids` (or every light in the box) changes `color`, `intensity` (0–64), `range` (0–48 m before scale), `falloff` (warcraft, linear, physical), `flickerAmount` (0–1), `flickerRate` (0.1–30), `out` (true puts out, false relights) or `reset: true` (back to the scenery's light). Each placement's `light` keeps only what differs from its scenery's.
  - `sun: {direction?, height?, reset?}` writes the map's `landscape.environment.light` `sunDirection` (−180–180) and `sunHeight` (15–85; 60 as the path is); nothing else of the environment changes.
- **Ground paint** (D125): the block editor's Ground brush (D) paints the biome's soils cell by cell (`terrain/ground.grid`); a script can write the grid with an `edit` `grid` command, or start from levels with `tools/terrain/paint_by_level.py`.
- **Ground textures** (D172): the biome's layers (`landscape/biomes/wood-grave.json`, `terrain`) are judged in the map editor's Ground textures window (Ground › Soil or Map › Visuals): scale in metres a tile (`tiling` = 12.5 ÷ metres: UV = world × tiling × 0.08), tint, blend, breakup, edge, fade, and Replace (another terrain material with a `-normal` partner). An agent changes them with `edit` on the biome document (`/terrain/<soil|grass|dirt|waterbed|stones|rock>/…`, `/terrain/extra/<k>/…`); every open map shows tiling, tint, blend, edge, breakup and a swapped `albedo`/`normal` at once without a new world, `fade` remakes it. Paint names a layer's slot, so a replaced texture shows on every cell painted with it; a patch recipe's `soil` names a texture, so check `landscape/patches/` before replacing one. Outside textures from disk are the user's, in memory only; never write third-party textures into the package.
- **Grass** (D127): the block editor's Grass brush (A) paints the biome's grass kinds cell by cell (`terrain/grass-cover.grid`, 0 none, n the biome's `grass[n - 1]`); Shift clears. A script writes the grid with an `edit` `grid` command as for the ground.
- **`map_place`** places a base (D167) or a camp, as the editor's clicks do: `kind` `main-base` (a player's start: hall spot and fruit; `player` 1–8, the next free one when absent, an existing main base of that player moves), `expansion` (the same, nobody's) or `camp` (`tier`: easy, medium or hard). A base's `x`, `z` is its hall spot's middle (snapped to the building lattice); `turn` (n ne e se s sw w nw, north z = 0) is the side of the hall its fruit sits on (towards the middle when absent); `fruit` a fruit kind (`building.neutral.physalis`, `…blackberry`, `…blueberry`; the first when absent); `nectar` its amount (the kind's own when absent); `decal` `{set, piece}` or "none" (the biome's first base decal when absent). Refused with the reason where it may not stand. **`map_convert_bases`** turns an older map's `playerStarts` and amber nodes into bases (`tools/maps/convert_bases.py` runs it over maps and saves). **`map_remove`** removes what lies within a radius of a point (`what`: bases, starts, entities, trees).
- **Looking at a map:**
  - `map_info` gives the layout and the check's problems for this map;
  - `map_picture` shows it from straight above;
  - `map_preview` writes the map picker's picture, and asks first.
- **Other placements** (units, buildings, scenery, items, cameras, a mission's regions) are edits of `map.json` and `scenery.json`. Read the map first, and follow skill canopy-maps.
- **Lock** (D175): a locked piece of scenery (`locked: true` in `scenery.json`), unit, building or base (`locked: true` in `map.json`'s entity or base; absent when unlocked) is passed over by the user's left clicks, hover and boxes; their right click locks and unlocks. An agent locks or unlocks with `edit` on that field (`set` true; for an entity or base, `remove` it to unlock). Nothing but the editor reads it.
- **Atmospheres** (D124): `map_atmosphere {map, atmosphere?}` sets the atmosphere a map is seen in (none: its biome's own), changing only that field. A shipped map keeps Wood Grave's own (D170: no one-off looks); tune `atmosphere.wood-grave` instead. `atmosphere_info {atmosphere}` gives an atmosphere as the renderer reads it: its base, moods and keys, the light on flat ground at night, dawn, day and dusk, its fog and weather, and who uses it. Change one with `edit` on `landscape/atmospheres/<name>.json`: a derived one (`base`) holds only its differences, and `daylight` is replaced whole (`{"keys": [...]}`, by ascending hour; a mood's `until` must end before the next key).

## Walking a map in third person (D180)

- **Third person** on the map view's switch, or **Shift J**, walks the Generated world through a unit's camera, the game's own (`canopy_scene::follow`: eye height, boom, look-up, 55°, the boom kept in front of ground, scenery and buildings). Esc or Shift J returns to the RTS camera over where the stand-in stands.
- **Keys**: W/S walk, A/D step sideways, a drag or ← → turns, Shift three times faster, at the stand-in's `movement.speed`; no pathing, so it goes anywhere on the terrain, in water on the bed.
- **The stand-in** is the walk panel's gallery at the top left (any unit that moves, heroes too). Use it to judge a map or an asset at the scale a unit sees it.
- It is a person's view: there is no MCP tool for it. In captures, `Editor::walk_probe` gives the stand-in's feet, eye and camera (`walk_flows` in `game/src/screens/capture_ui.rs`).

## Campaigns (D85)

- **`create_campaign`** takes `{id, name, race}`. **`campaign_steps`** lists the steps, each mission's map and tech, its problems, and the `missionMaps`.
- **Editing steps:**
  - `add_campaign_step`: `{campaign, kind, title, id?, at?, map?}`. A new mission gets its own flat map in `missions/`.
  - `move_campaign_step`: `{campaign, step, to}`.
  - `remove_campaign_step`: `{campaign, step}`.
  - `set_campaign_step`: `{campaign, step, fields: {…}}`, where `null` removes a field.
  - A `step` is its id or its index.
- **Tech:**
  - `set_mission_tech`: `{campaign, step, set: {"unit.x": "new" | "blocked" | "locked" | "available"}}`.
  - `mission_tech_tree`: `{campaign, step}` gives the Tech view as data.
- **Drafts and outlines (D110):** `add_campaign_step` takes `draft: true` (a draft mission gets no map) and the kind `earlyAccess` (one line in the whole game). `campaign_outline {campaign, step}` reads a step's outline; `set_campaign_outline {campaign, step, fields}` merges fields into it (null removes): purpose, cast, threads, tension, kinds, pitch, pillars, objectives, minutes, beats, sketch, location, madeAs, shots. The user's views: Steps, Outline (one-pager, tabletop, beats, pages, shots) and Read-through.
- **Players:** `set_mission_players` takes `{map, players}` (the mission map's id or package path) or `{campaign, step, players}`. It replaces the mission's computer players.
- **Outlines** (D110, D111; skill canopy-outlines has the format and how to ideate):
  - `campaign_outline {campaign, step}` gives one step's outline with its title, mission number and the steps before and after it.
  - `campaign_read_through {campaign?, from?, to?, sketches?}` gives the whole story in play order: every campaign (or one, or a stretch of one), each step's kind, title, draft and outline, the steps after the early access line marked. Sketches come counted unless `sketches: true`.
  - `set_campaign_outline {campaign, step, fields}` sets top-level fields as one undo step. An array is replaced whole, and `null` removes a field.
- **Pictures** (D111):
  - `generate_image {campaign, step, prompt, caption?, references?, model?, size?, quality?, count?}` paints concept pictures with OpenAI into the campaign's `outlines/images/` and the step's outline. It uses the OpenAI key in the assistant's Settings, costs money, takes up to two minutes and asks first.
  - `references` are earlier pictures' files or image asset ids.
  - `view_image {campaign, file}` or `{asset}` looks at a picture.
- **Before a mission is done,** prove it with skill canopy-campaign (autoplay, the mission check). That needs a shell; the editor cannot run it.

## Trying things

- **`encounter`** casts an ability with the real simulation, on a flat sandbox, as the Stage does.
  - Arguments: `ability`, plus `preset` (enemy-single, enemy-group, ally-single, ally-group, fallen-allies, neutral-camp, empty, self) or individual settings.
  - It returns the events, what the simulation refused, the timeline, and each unit's health and mana at the end.
- **`lab_run`** runs a Combat Lab scenario to its end, or for `ticks`, with `approach` (spots, direct or ring) and `lead`.
  - It returns the measures per group: arrivals, held up, flips, damage, the first swing, the most in reach, and the overlap.
  - Scenarios are documents: change one with `edit` on `@labs/<id>.lab.json`.
  - Its format is `canopy_content::lab`: size, duration, closed spans, units with groups, and orders by tick.
- **Test in game,** and Play on a campaign's step, are the user's buttons. Suggest them when a change wants playing. With the open map's edits unsaved, Test in game asks Save, Don't save or Cancel; in the test match the game menu's Back to editor returns at once (D175).

## Assets and sounds

- **`import_asset`** copies a `.glb` or `.png` in as a new asset folder, written at once. **`cook`** brings changed assets into the pack. Both ask first.
- **`unused_assets`** lists assets nothing names. Delete one with `edit` (`delete` its `asset.json`): the folder goes on save.
- **Sounds:**
  - `sound_events` lists the sound events.
  - `generate_sound`, `pick_sound` and `keep_voice` use ElevenLabs and cost credits: generate only what was asked for (skill canopy-sounds).

## Reading the repository

- **`read_skill`** lists the skills; `read_skill {name}` gives a skill's text and its files.
- **`read_doc {path}`** reads `AGENTS.md`, `docs/*.md` or a skill's file.
  - Agreed decisions in `docs/decisions.md` (D-numbers) are binding.
  - Decide nothing that players would see or feel (looks, balance, camera) without the user: bring options.

## The assistant

The sidebar on the right of every editor: Claude (Anthropic, the default) or OpenAI's GPT, chosen in its Settings and called with the user's key for that provider, working through these same tools (docs/editor.md, The assistant).
- **Context:** each message carries what the user is looking at, in an `<editor-context>` block: the editor, the open document and its other tabs, unsaved documents, problems. In a campaign it also gives the view, the selected step, what its outline holds and its neighbours; on a mission map, the step that plays it.
- **Approval:** `save`, `cook`, `import_asset`, `import_starcraft` (with a source), `map_preview`, the sound tools and `generate_image` wait for the user's Allow. Pictures can be allowed for the rest of the conversation. Everything else runs as undo steps.
- **Pictures in the conversation:** a tool answer with a picture (`map_picture`, `generate_image`, `view_image`) shows it under its row, and the model sees it with the answer's text.
- **Threads** are kept in the user folder's `assistant/threads/`, in one form either provider can carry on. The provider, the model for each, the effort and each provider's key (`ANTHROPIC_API_KEY` / `OPENAI_API_KEY`, or one entered there) are in the Settings.

## Recipes

- **Tweak a unit:**
  1. `read_document` it.
  2. `edit` the field, with a clear label.
  3. `problems`.
  4. Say what changed.
  5. Run `encounter` or `lab_run` if fighting changes.
- **A new unit:** follow canopy-definitions and canopy-icons.
  1. `create` its definition.
  2. Set its text in `text/en/units.json`.
  3. Add it to its race's `roster` and to what trains it.
  4. `problems`.
- **A map:**
  1. `create_map`.
  2. `map_blocks` for the plateaus, `map_ramps` for the ramps and hills.
  3. `map_place` the main bases, expansions and camps.
  4. `map_info` and `map_picture` to check it.
  5. `problems`: every base must be playable (a hall fits, the ground to its fruit open, every gnaw spot reached) and every site reachable.
- **Ideas for a step:** follow canopy-outlines.
  1. Read the context, `campaign_read_through` and docs/story.md.
  2. Pitch two or three takes and ask.
  3. `generate_image` the chosen one, and iterate.
  4. `set_campaign_outline`, then `problems`.
- **A mission:**
  1. `add_campaign_step` with `kind: mission`.
  2. Shape its map.
  3. `set_mission_tech`.
  4. `set_mission_players`.
  5. Write the script, following canopy-campaign.
  6. `problems`.
- **Movement:** `lab_run` the scenario that shows it, with each `approach`, and compare `stuckTicks`, `flips` and `mostInReach`.

## Changing the editor itself

- **After a change to the editor, run** `canopy capture-screens --only editor-ui`. It uses every workbench by hand (clicks, typing, keys, drags), on a copy of the base package, and fails with a picture and the widget list of each failed check.
- **Run** `--only editor`, `blocks`, `lab`, `editor-campaigns` and `cameras` for the pictures.
- **Label new hand-drawn widgets** (`response.widget_info(...)`), so screen readers and the test can find them.
- **Tabs and unsaved edits** (D175): closing a tab (its × or Cmd+W) with unsaved edits asks Save, Don't save or Cancel (`shell/prompts.rs`); Don't save gives that document's edits up (`Store::discard_where`). The Maps editor reopens the last map from the user folder's `editor/state.json`. A flow that leaves that file behind changes later captures: `editor-ui` removes it at the end of its last-map check.

## Previews (D176)

- **The map panel's galleries** show every placeable as a picture: block kinds, soils, wall faces, grass, detail pieces, patch recipes, scatter sets and their pieces, Place's catalog, the map's water. Sets and categories are dropdowns above them; the brush's settings come first. Camps are the content's camps (a leader and its followers, tagged Easy, Medium or Hard), not three strengths; MCP's `map_place` camp still takes a `tier`.
- **Regenerate the pictures** after adding or changing a patch recipe, scatter set, scenery piece, soil, grass kind, wall face or water profile: `just previews` (everything, a few minutes) or `just previews patch scatter` (only those kinds: scenery, patch, scatter, soil, grass, wall, kind, water, base); `--missing` renders only what has none. They land in `base/previews/<kind>/<id>.jpg` (192 px JPEGs on a zinc stage, not cooked or shipped); commit them with the content. An open editor shows them at once.
- New gallery widgets go through `world/gallery.rs` (`tile`, `grid`, `dropdown`, `picture_dropdown`), which label themselves for `capture-screens`.

## Pitfalls

- **Large answers:** `list_elements` with no editor lists everything, which is large. Name the editor (maps, campaigns, units, abilities, effects, buildings, races, assets, lab).
- **Map geometry:** placements snap as the simulation requires. Buildings and bases' hall spots go on the 4-cell building lattice, units on cell centres. A placement where it may not stand is refused, with the reason.
- **Failed steps:** a step that fails changes nothing (`edit` is all or nothing). Read the error, fix the command, and send it again.
- **Lost edits:** edits are lost if a headless server stops unsaved.
- **Files written at once:** imports and map previews write files immediately, outside the undo history.
