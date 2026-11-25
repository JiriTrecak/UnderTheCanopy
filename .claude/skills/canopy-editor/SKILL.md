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
| Maps | `maps/<group>/<id>.utcm`; campaigns' mission maps under each campaign | The block editor (D80, its layout D142): maps load from the header's Load dialog and are renamed in place there; three modes at the view's top (Layout, Terrain, Detail; F1–F3), each with its own toolbar on the left (1–9 in order) and flyouts for categories of several subtools; the right panel holds the chosen tool's settings, the selection, Map's settings (meta, size, visuals, players, Tech, symmetry, the Lua script) or Debug's views; Blocks, Generated and Split beside the modes (Layout: its readouts, mirror and Fit) |
| Campaigns | `campaigns/<id>.utcc` | The steps list (chapters, stories, missions, cinematics) and its panel |
| Units | `units/**` (heroes under `heroes/`) | Overview: stat card, a hero's levels, bound abilities with hotkeys, trained by |
| Abilities | `abilities/**` | Overview (ranks, the cast to scale, targeting, bound by) and **Stage** (the real simulation casting it) |
| Effects | `effects/**` | **Stage**: the effect playing by itself, again after each end (where it plays, the units, their player colour, the ground); **Graph**: every layer a row of nodes into the Effect node, each node's settings in its inspector, a layer's placement (Enabled, Starts after, Plays at, Offset, Follows, Space, Sustains, Travels) under its name, the effect's name, description, length and loop on the Effect node; Overview: layers on a timeline |
| Buildings | `buildings/**`, `items/**`, `loot-pools/**` | Overview: trains, researches, cost, footprint; an item's stats |
| Races | `races/`, `research/`, `resources/`, `behaviors/`, `rules/` | A race's roster and starting setup |
| Assets | `assets/**/asset.json`, `sounds/`, `scenery/`, `landscape/biomes/`, `landscape/water/` | An asset's files, clips and users; Import…, Cook, unused assets |
| Atmosphere | `landscape/atmospheres/` | The workbench (D124, D182): the atmosphere on any map alone or A/B; every field of its light, bloom, fog and weather by section; scopes, Pick; New, Clone, Derive |
| Lab | `labs/*.lab.json` beside the package (documents under `@labs/`) | The Combat Lab: a grid, units, orders, the run, tuning, measures and debug layers |

Every document also has **Form** (from its schema) and **JSON** (its text) in the tab bar.

## The tools

Every tool, by area (the editor's one table, `crates/editor/src/tools.rs`; the server's instructions list them the same way). † waits for the check of the latest edits; ‡ runs on a thread and answers when it finishes (callers wait up to 15 minutes, for the others 90 seconds); * the assistant asks the user first.

- **Documents:** `status`, `list_elements`, `read_document`, `document_schema`, `edit`, `undo`, `redo`, `save`†*, `problems`†, `find_uses`, `rename_id`, `delete_element`, `open`.
- **Maps:** `create_map`, `map_info`, `map_picture`, `map_blocks`, `map_ramps`, `map_outlines`, `map_rivers`, `map_hills`, `map_shape`, `map_paint`, `map_details`, `map_scatter`, `map_patch`, `map_lights`, `map_place`, `map_convert_bases`, `map_remove`, `map_atmosphere`, `atmosphere_info`, `map_preview`*, `map_resize`.
- **Campaigns, outlines and their pictures:** `create_campaign`, `campaign_steps`, `add_campaign_step`, `move_campaign_step`, `remove_campaign_step`, `set_campaign_step`, `set_mission_tech`, `mission_tech_tree`, `set_mission_players`, `campaign_outline`, `set_campaign_outline`, `campaign_read_through`, `generate_image`‡*, `view_image`.
- **Sounds:** `sound_events`, `generate_sound`‡*, `pick_sound`‡*, `keep_voice`‡*.
- **Assets:** `unused_assets`, `import_asset`*, `cook`‡*, `import_starcraft`*.
- **Trying things:** `encounter`†, `lab_run`‡.
- **The repository:** `read_skill`, `read_doc`.

- **`status`** gives the editor's state: the package, the open editor and document, unsaved documents, what undo and redo would do, the last check's problem count and whether a check is running.

## Documents and commands

- **Paths** go from the package root, as `list_elements` gives them: `units/ants/warrior.json`, `maps/test/test-match.utcm/map.json`, `campaigns/vanguard.utcc/campaign.json`. Lab scenarios are `@labs/<id>.lab.json`.
- **`edit`** takes `label` and `commands`, applied in order as **one undo step**: all of them happen or none does. Each command:
  - `{"op":"set","document":…,"pointer":"/body/maxHp","value":204}` adds or replaces a field or an array entry.
  - `{"op":"insert","document":…,"pointer":"/behaviorSets","index":1,"value":…}` inserts into the **array** at `pointer`. `index` is required; the array's length appends.
  - `{"op":"remove","document":…,"pointer":…}` removes a field or an array entry.
  - `{"op":"create","document":…,"value":{…}}` makes a new document. `{"op":"delete","document":…}` deletes one, and its file goes on save.
  - Terrain grids have `grid` and `patch` commands. Use the map tools instead.
- **Pointers** are JSON pointers: `~1` stands for `/` and `~0` for `~`. A text key such as `unit.ants.warrior.name` needs no escaping.
- **`problems`** waits for the loader's check of the latest edits, which loads the whole package in about 50–90 ms. Call it after every change, and fix what you broke. Every other call made before the package's first check has finished (a headless server just started) waits for that check too.
- **`save`** writes every changed document in the file format: 2-space JSON, key order kept, a trailing newline.
  - It waits for the check of the latest edits (those of calls sent just before it too), and is refused while that check finds problems, unless `force` is set. Cmd+S waits the same way.
  - Never save unless the user asked.
- **`undo` and `redo`** take back or repeat the last step, whoever made it.
- **`find_uses`** answers before you remove an id. **`rename_id`** rewrites every use, text library keys included, in one step. It refuses an id that already exists.
- **`delete_element`** `{document}` deletes an element as the rail's Delete does: its document and its own name and description in the text library, in one step. It is refused while anything else uses it (the answer names the first use). A raw `edit` `delete` does neither, so prefer this.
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

- **Modes** (D191): the map editor has three, along the top of its view, each with its own toolbar: **Layout** (F1: the map from above as a map sheet drawn from the cells; Select, **Measure** (Shift S: Select with the walk between what is selected, or from one alone to every start, each labelled with its length and "Walk time" at the content's middle hero speed), Outlines, Ramps, Rivers, Hills, Place; the bar's Narrow gaps, **Keep detail** (V, a checkbox: the sheet beside the generated world, each pane worked in where the pointer is, the selection shown in both), Mirror and Fit; pan with the middle or right button or Space-drag, wheel zooms, 0 fits; a base's panel gives its hall spot's distance to the playable area's nearer side across and down; with Ramps a click on a ramp holds it instead of laying another, a ramp on an outline passing to the Outlines tool; Select picks ramps by their ground), **Terrain** (F2: the blocks; Levels, Edges, Sculpt, Kinds, Water; Keep detail (V) shows the generated world beside them) and **Detail** (F3: the generated world; Ground, Foliage, Doodads). The mode alone picks the view (no Blocks/Generated switch, no G); Pathing (H) shows over it; captures' `set_block_view("blocks" | "generated" | "split")` pick Terrain, Detail or Terrain with Keep detail. The number keys pick the mode's toolbar in order; a tool's own key takes its mode with it. Captures can pick a mode by name with `set_block_tool("layout")` and place Layout's view with `set_layout_view(centre, points a metre)`; `map_screen_point` works in Layout too.
- **Selecting** (D192): Select's click takes units, buildings, cameras and starts before scenery, scenery before a base's area; the ray's hits first, then what stands within reach on the ground, then anything within 8 points on screen. The hover outlines what a click takes and says "1 of 3" where several lie; a click again on the same spot takes the next; Escape lets go. In the curve tools a press on any curve's point drags it without a click first (the hover rings that point), and a click on a curve's line holds it before the area round it. Captures: `map_hovered()`, `curve_hover(kind)`, `curve_held(kind)`, `hold_curve(kind, id)`.
- **`map_resize`** `{map, playable?: [w, h], border?}` gives the map a new playable area (multiples of 4 cells) and border, as the Map panel's Size does: the map grows or shrinks round its playable area and everything on it keeps its place (blocks, paint, curves, ramps, scenery, details, patches, bases, starts, camps; a mission's regions and cameras keep to the map's edge). One undo step; it answers the map's new `size`.
- **`create_map`** takes `{id, name, size, biome, folder}`. A map is a multiple of 32 cells from 128 to 2048. Leave `biome` out: the base game offers one, `enchanted-forest` (D194), the default. The new map is flat, with players 1 and 2's main bases (D167) in opposite corners: move them with `map_place`, or clear `/bases` with `edit` for a map without players.
- **`map_blocks`** edits the blocks over a box (`from` and `to`), along a line (`points` with `radius`), or inside an outline (`points` with `fill`). Coordinates are **world cells `[x, z]`**, and a block is one cell (D190), so a box or a stroke changes every cell it covers; `radius` is in metres (default 6; for `cells` and `fill`, default 1).
  - **Shaping:** `raise`, `lower`, `level` (with `level`, 0–15: sixteen levels of 3 m, flat ground at 1), `paint` (`kind`).
  - **Kinds** (`paint`, `cells`, `fill`): `ground`, `wall` (forest floor), `rock`, `shallow`, `deep`, `ice`, `void`, or `none` (ground). A **void** is a bottomless chasm: nothing walks or builds there, no ground is drawn, and the ledges round it fall into the biome's abyss; its level does not matter. In the block editor they are Terrain's Kinds (ground, forest floor, rock, void) and Water (shallow, deep, ice), over a box or stroke (Shift C) or with the fine brush (C).
  - **Ramp objects and hills** (D160) have their own tool, **`map_ramps`**: `list` (each with its `index` and `levels` [top, bottom]); `place` with `at` (a world point near a cliff's edge: it locks onto the nearest spot where the ramp fits, its middle within 14 cells, falling straight out from the edge, diagonal edges of cut blocks too), `width`, `length` (cells, 4–64, default 12 each; the width even; a diagonal counts cells' diagonals; at least 8 cells per level it climbs), `cut` (cells of it cut into the plateau, 0 to `length`) and `edges` (`straight` or `natural`, a hill); `change` the ramp `index` (or the one under `at`) to new `width`, `length`, `cut` or `edges` (its middle stays where it is); `remove` it (the cliff as before). Each is one undo step making the ramp's ground again, refused with the reason ("Needs a cliff edge", "Too short: needs 16 cells", "Needs an even width", "Overlaps another ramp"). `symmetry` lays the mirror's twin where it fits. In the block editor: Ramp (R; R again switches the edges, **[ ]** the width, Shift-click removes) and Select (a ramp picked by its ground, its panel's steppers and edges, Delete).
  - **Outlines** (D191) have their own tool, **`map_outlines`**: cliffs and plateaus as closed curves at a block level. `list` (bottom to top, each with its `id`, `points`, `sharp`, `level`, `kind`, `settings` and `index`); `create` with `points` (at least 3 `[x, z]` in world metres), `level` (0–15, default 2), `kind` (`ground` by default, `closed` for rock, `void`) and `sharp` (point indices that are corners; every other point is smooth), answering its `id`; `change` outline `id`'s `points`, `sharp`, `level` or `kind`; `remove` it (what lay under it shows again); `reorder` it to place `to` (0 the bottom; the last is on top); `reroll` the heap rocks of the stretch from control point `point` to the next (that stretch's `seed` one up, the stretches after it keeping theirs). Each is one undo step laying the outlines into the cells again, refused with the map check's reason ("needs at least 3 points", "encloses no area", "lies off the map"). `symmetry` makes the mirror's twin on `create`, and changes then keep the twin in step. A cell takes the topmost outline its middle lies in (a diagonal cut where the curve crosses it corner to corner), so the walkable edge lies within about half a metre of the curve; `map_blocks` edits the base layer under the outlines (an edit under one stays hidden until it moves). In the map editor: Layout › Outlines (Shift O), drawn from above: a click on open ground (or Shift-click anywhere, or New outline) starts one, clicks add points, the first point or Enter closes, Escape cancels; a click selects an outline by its area, a point by its handle, a stretch by its curve; handles drag; Alt-click on the curve adds a point; Delete removes the point (or the outline); the panel's kind (Ground, Rock, Void, Water), the level dropdown ("Level 2 · 6 m"; reached by Tab, the up and down arrows step it; a water outline has a lake's Surface and Depth sliders instead, each a number to type too), Bring forward and Send back, a point's Sharp corner and a stretch's Reroll. A held outline's **Ramps**: Add ramp, then a click on its curve lays one there (gold where it fits, red with the reason); a click picks a ramp by its ground, a drag slides it along the curve, Delete removes it; the panel holds a new or held ramp's Width, Length, Cut in, Out or In and Straight or Natural, and where the held one falls.
  - **Lakes and ramps on outlines** (D191, `terrain/curves.json`), through `map_outlines` too. A lake is an outline of `kind` `water` with `surface` (metres, free) and `depth` (metres; 0.5 or less is shallow): `create` with them (answering its `id`; the outline's level follows the surface) or `change` them on a water outline; without them a water outline is deep water at its level. `add_ramp` lays a ramp on outline `id`'s edge `at` a share of its length (0–1 from its first point) or a world point near its curve, falling straight out of it (`direction` `out`, default) or into it (`in`, a hollow's way in), `width` and `length` in metres (4–64, defaults 12 and 16; 8 m of length a level), `cut` metres into the higher side, `edges` `straight` or `natural`; refused with the reason ("Too short: needs 16 m", "Needs lower open ground outside the outline", "Overlaps another ramp"). `change_ramp` and `remove_ramp` take `id` and `ramp` (the index among that outline's ramps in `list`, which shows each ramp's world `at`, its `falls` direction and its `levels` or `problem`). Ramps follow their outline's points. Example: `map_outlines {map, op: "add_ramp", id: "outline-1", at: [52, 78], width: 10, length: 16}`.
  - **Rivers** (D191) have their own tool, **`map_rivers`**: `list` (each with its `waterfalls`: from, to, drop); `create` with `points` (at least 2 `[x, z]`, one end to the other), `surface`, `width` and `depth` per point (metres; a shorter list repeats its last value: `width: [6]` holds all along; defaults width 6, depth 1.5), answering its `id`; `change` river `id`'s `points`, `sharp`, `surface`, `width` or `depth`; `remove`. Its cells take water, the surface sloping along it and flowing downhill; where its surface drops more than a metre within two metres along the course it is a waterfall there (a straight stretch between two points falls when they lie closer than twice its drop): put two points a couple of metres apart with surfaces a level apart (`[67.5, 49]` at 5.15 and `[70, 50]` at 2.3 over a plateau's rim). `list` also gives `steep`: each stretch between two points that drops a metre or more and still does not fall (`from`, `to` point indices, `drop`, `run`), a sheer step in the river: bring its points closer or spread the drop. A stretch no deeper than wading depth (0.5 m) is a **ford** (`fords: true`): shallow water whose surface lies 15 cm under its level's ground (the surface you give is replaced there, eased back over the next 0.5 m of depth), so its banks meet the water without a step and units wade across. Example: `map_rivers {map, op: "create", points: [[14,34],[58,46],[67.5,49],[70,50],[90,76]], surface: [5.3,5.2,5.15,2.3,2.1], width: [5], depth: [1.2]}`.
  - **Hills** (D191) have their own tool, **`map_hills`**: `list`; `create` with `points` (a closed loop, at least 3), `height` (metres, ±6, default 2) and `falloff` (metres in from the curve to full height, at least 1, default 8), answering its `id`; `change`; `remove` (the brushed shape stays exactly). Hills add to the Shape brushes' work and ease out before water, ice, ramps and voids. Example: `map_hills {map, op: "create", points: [[20,104],[34,94],[48,104],[34,114]], height: 3, falloff: 8}`.
    - In the map editor: **Layout › Rivers** (Shift W) and **Layout › Hills** (Shift K) draw them from above as the Outline tool does: a click on open ground (or Shift-click, or New river / New hill) starts one, clicks add points; a hill closes on its first point, a river ends on its last point or Enter; a click picks a hill by its area, a river by its curve, a point by its handle; handles drag, Alt-click on the curve adds a point, Delete removes the point or the whole. A river's panel sets a held point's Surface, Width and Depth (sliders with typed numbers), Slope (surfaces evenly from the first point to the last) and counts its waterfalls; a hill's its Height and Falloff; both a point's Sharp corner and Remove. Layout draws lakes and rivers blue (darker deeper), flow arrows downstream, waterfalls as white bars, hills as warm tinted areas (hollows cool) with their heights, ramps on outlines as bands with a downhill arrow.
  - These curve ops (MCP and the tools) are one undo step each, a slider's drag or a typed number one step, and write `curves.json` and `water-flow.grid` besides the block grids; every other block edit, undo and the map's resize keep them too (a resize moves rivers, hills and the shape with the ground). The editor's tools make the mirror's twin on create and keep it in step (lakes and ramps on the twin outline too); MCP's curve ops make none.
  - **Ramps of blocks** (D140, the authoring scripts): `ramp` stamps one centred on `at` (a world point), falling `direction` (`n`, `ne`, `e`, `se`, `s`, `sw`, `w`, `nw`; downhill, north is z = 0), `width` cells across and `length` cells along its fall (4–64; 16 and 12 by default). A diagonal counts the blocks along its edges, each a cell's diagonal (1.41 m). It fits only where the ground beyond its top is open (ground, shallow water, ice) and all one level higher than the open ground beyond its foot; then it joins them, its top level found by itself. Elsewhere it is refused with the reason ("Its foot must be one level below its top"): put `at` across the cliff's edge, the ramp reaching onto both levels. `unramp` takes the ramp at `at` away, its upper half back to its top's level and the rest to its foot's. The editor's Ramp tool lays ramp objects instead; its Shift-click still takes these away.
  - **Slopes** (D128): `slope` turns the blocks along a stroke across an edge (`points`, `radius` metres each side) or inside an outline (`points` with `fill`) into a natural, walkable hill joining the edge's two levels, with no wall. `mode`: `rise` (the lower ground rises, default), `sink` (the upper sinks) or `meet` (halfway). A slope needs 8 cells across per level: a narrower stroke is widened and the result's `note` says so; a narrower outline is refused. `unslope` levels every hill (slope region) that `points` or one point `at` touch, whole: flat ground at the lower of the two levels it joined, its sculpted shape cleared, one undo step (`radius` defaults to 0). The editor no longer makes slopes (its hills are ramps with natural edges, D160) and Rebuild hills is gone; its Slope tool (J) only removes old hills (hovering highlights the whole hill under the pointer, a click levels it). `slope` stays for the authoring scripts. A hill's flanks fall no steeper than 70 cm a cell; where it meets a cliff, the cliff stands on as a wall down to it. The Shape brushes work on top of a slope.
  - **Cuts:** `cut` and `uncut` work on the block (cell) at `to`; `corner` picks which corner; a 45° outline is a staircase of cut cells.
  - **Corners:** `round` and `unround`.
  - **Cells:** `cells` and `fill` set the kind of the blocks within `radius` cells of `points` (or inside the outline), levels kept; `uncells` sets them back to ground. There is no separate paint layer any more (`block-paint.grid` is gone, D190).
  - **`flat`** starts the map again.
  - **Symmetry:** `symmetry` (`point`, `x`, `z` or `off`) applies to this edit and later ones.
- **`map_shape`** sculpts the ground within its levels (D122): one offset at every cell corner (D190), ±6 m, as the block editor's **Shape** mode (K) does; one undo step.
  - Ops along a stroke (`points` in world cells, `radius` in metres, default 12; `falloff` 0–1, default 0.6): `raise` and `lower` by `amount` cm (default 100), `smooth` and `reset` (back to the level) by `strength` 0–1 (default 1), `flatten` to `height` metres (or to the surface where the stroke begins), `roughen` with seeded bumps of up to `amount` cm (`seed`).
  - `set` writes exact offsets: `values` (rows of cm along x, rows along z) from the corner nearest the world point `from`. For scripts and imports.
  - A stroke works once over all it sweeps (each corner by the most the brush reached it), so a longer stroke never raises more. The brushes keep neighbouring corners within 75 cm (a level over 4 m, as steep as a ramp); `set` does not.
  - Corners touching water, ice, ramps or voids stay at their level; a cliff's top and foot share their corners, so cliffs keep their height. `symmetry` works as for `map_blocks`.
  - Slopes are walkable and change nothing in play but where buildings stand (a footprint's ground may vary by at most 1 m); `map_info` reports the shape's range (`shape`); `map_picture` shows it as contours.
- **`map_paint`** paints the ground (D188) as the block editor's **Ground** brush (D) does; one undo step writing `terrain/paint.grid`.
  - `op: "list"`: the biome's soils, each `layer` (its index; 0 is the base, which takes what the painted soils leave), `name` and `texture`. Call it first.
  - Otherwise it paints `layer` (an index from `list`, or a texture id or name: `"asset.terrain.moss"`, `"Moss"`) along `points` (world metres; one point dabs) within `radius` metres (default 3), by `strength` 0–1 (default 0.5) and `falloff` 0–1 (default 0.6), the other soils giving way by as much; or inside the polygon `fill` (at least 3 points). `erase: true` takes every soil back towards the base (as Shift). `symmetry` as for `map_blocks`. Example: `map_paint {map, layer: 2, points: [[60,60],[80,64]], radius: 4, strength: 0.6}`.
- **`map_details`** lays and erases ground details (D133: stones, pebbles, cracked crust, sand ripples, stains, moss, wet sand, fallen leaves; pictures on the ground, shown only) as the block editor's **Detail** brush (N) does; one undo step.
  - `list`: the sets of the map's biome, their groups (in drawing order: stains under stones, leaves on top), each piece's name and range of sizes in metres, and how many details the map holds. Call it first.
  - `scatter`: lays `pick` (a group, its pieces mixed, or one piece by name) along `points` (world cells): `radius` metres (default 2), `density` 0–1 (how much of the ground under the brush is covered, default 0.2), `size` (against the pieces' own, default 1), `vary` 0–1 (how much of each piece's own size range), `turn` (degrees either way from the stroke's direction, default 180: any way; 0 lays trails along the stroke), `seed`. The same call lays the same details. Pieces of one group never sit in each other, so a second pass over the same ground adds little. A `radius` under 0.25 lays one piece at the first point, turned towards the last.
  - `place`: `items` `[{piece, x, z, yaw (degrees), size (metres across)}]`, exactly as given.
  - `erase`: what lies within `radius` of `points`: with `pick` only that group, else everything.
  - `symmetry` as for `map_blocks` (scatter and erase).
  - Keep the ground calm: a few groups of stones with pebbles trailing off them, a stain under a group, leaves near plants; wide empty sand between. Look with `just shot` (details draw in the Generated view and the game, not on the blocks).
- **`map_scatter`** brushes a scatter set's scenery on at a density, as the block editor's **Scatter** brush (U, Foliage) does (D164); one undo step. Every piece is ordinary scenery in `scenery.json`.
  - `list`: the sets (`landscape/scatter/<name>.json`): `id`, `name`, `scale`, `onClosed`, the pieces with their weights and scale ranges (a piece's own `scale` `[min, max]`, else the set's). Call it first.
  - `scatter`: lays `set` (its id or name) along `points` (world cells; one point dabs a circle): `radius` metres (default 6, at most 32), `density` 0–1 (how much of the ground under the brush the pieces' footprints cover, default 0.5; pieces keep apart, so above about 0.6 adds little), `mode` (`area` anywhere, `rim` the upper side of a cliff's edge, `foot` a cliff's foot, `bank` beside water; nothing lays on water), `reach` (edge modes: cells from the edge, 1–8, default 3), `scale` `[smallest, largest]` for every piece (default each piece's own range, else the set's), `seed` (default 1: the same call lays the same pieces), `symmetry` as for `map_blocks`. It answers `laid` and the count of each piece, or `nothing changed` with why.
  - `erase`: takes the set's pieces whose middle lies within `radius` of `points` away (`erased`).
  - Pieces never land on ramps, hills, cliff faces, water (but water sets), ice or closed ground (a set with `"onClosed": true` dresses rock and the frame's tops too, never water or the void), keep out of starts (16 cells), buildings, units and camps and other scenery's blockers, and keep apart from the set's other pieces. Pieces with blockers of their own (the giants' moss) close ground: dress rims, banks, islands and the frame, not the fighting ground.
  - Look with `just shot` or the Generated view (scenery does not show on the blocks).
- **`map_patch`** makes procedural patches (D169) as the block editor's **Patch** tool (Shift U, Foliage) does: each patch is one object (an outline, a recipe, a seed, a density, in the map's `patches.json`) that lays ordinary scenery and ground details tagged with its id; one undo step each.
  - `list`: the recipes (`landscape/patches/<name>.json`: their bands and ground) and the map's patches (`id`, recipe, density, seed, area, bounds, how many pieces and details it made). Call it first.
  - `create`: a patch of `recipe` (id or name; default the first) with its outline brushed along `points` with `radius` metres (default 12, at most 48; one point is a round patch) or given as `outline` (rings of `[x, z]`, even-odd); `density` 0.1–3 (1, the recipe's own) and `seed` (1). It answers its `id`, `pieces`, `details` and `ms`.
  - `edit`: patch `id` with any of `recipe`, `density`, `seed`, `outline` (replaces it), a stroke `points` + `radius` added (`cut: true` takes it out) and `move` [dx, dz]; it is made again from its seed. Cutting it all away deletes it.
  - `delete`: patch `id` and everything it made.
  - The same patch makes the same pieces; painting onto it leaves the pieces far from the change where they were. Pieces follow the Scatter brush's rules (one ground and level under a footprint, off ramps, water and starts, out of other scenery's blockers). A piece moved or turned by hand (Select, Alt-click) leaves its patch. A recipe's soil is painted on `terrain/ground.grid` and owned by the patch (put back when it goes; a hand's later paint stays). A recipe naming a soil or detail set the map's biome lacks lays none of it (`without` says so).
  - Look with `just shot` or the Generated view. Patches dress the frame and the ground between lanes; their big pieces close ground with their blockers.
- **`map_lights`** reads and changes the map's placed lights (the light layer, M7; one undo step):
  - Lists the placed scenery lights inside `from`/`to` (world cells `[x, z]`; the whole map without them): `id` (the scenery object's), `scenery`, `x`, `z`, `height` over the ground, the effective `color`, `intensity`, `range`, `reach` (range × scale), `falloff`, `flicker`, `out`, and `own` (the fields the placement sets). Also `total`, `out`, the renderer's `budget` (236) and `densestGameView` (the most lights a game view at its farthest zoom would hold, and its focus).
  - `set` with `ids` (or every light in the box) changes `color`, `intensity` (0–64), `range` (0–48 m before scale), `falloff` (warcraft, linear, physical), `flickerAmount` (0–1), `flickerRate` (0.1–30), `out` (true puts out, false relights) or `reset: true` (back to the scenery's light). Each placement's `light` keeps only what differs from its scenery's.
- **Ground paint** (D188): the block editor's Ground brush (D) paints the biome's soils as smooth weights, two samples a cell (`terrain/paint.grid`), with a radius in metres, strength and falloff, or inside a lasso; Shift takes the ground back to the base. A script can write the grid with an `edit` `grid` command (`tools/terrain/grids.py` `paint_from_cells` turns a layer per cell into weights). **`map_paint`** paints as the brush does (`points`, `radius`, `strength`, `falloff`, and `noise` 0–1 for the Speckle preset's flecks).
- **Ground textures** (D172): the biome's layers (`landscape/biomes/enchanted-forest.json`, `terrain`) are judged in the map editor's Ground textures window (Ground › Soil or Map › Visuals): scale in metres a tile (`tiling` = 12.5 ÷ metres: UV = world × tiling × 0.08), tint, rotation (degrees) and offset (repeats), blend, breakup, edge, fade, and Replace (another terrain material with a `-normal` partner). An agent changes them with `edit` on the biome document (`/terrain/<soil|grass|dirt|waterbed|stones|rock>/…`, `/terrain/extra/<k>/…`); every open map shows tiling, tint, blend, edge, breakup and a swapped `albedo`/`normal` at once without a new world, `fade` remakes it. Paint names a layer's slot, so a replaced texture shows on every cell painted with it; a patch recipe's `soil` names a texture, so check `landscape/patches/` before replacing one. Outside textures from disk are the user's, in memory only; never write third-party textures into the package.
- **Grass** (D127): the block editor's Grass brush (A) paints the biome's grass kinds cell by cell (`terrain/grass-cover.grid`, 0 none, n the biome's `grass[n - 1]`); Shift clears. A script writes the grid with an `edit` `grid` command as for the ground.
- **`map_place`** places a base (D167) or a camp, as the editor's clicks do: `kind` `main-base` (a player's start: hall spot and fruit; `player` 1–32, the next free one when absent, an existing main base of that player moves), `expansion` (the same, nobody's) or `camp` (`tier`: easy, medium or hard). A base's `x`, `z` is its hall spot's middle (snapped to the building lattice); `turn` (n ne e se s sw w nw, north z = 0) is the side of the hall its fruit sits on (towards the middle when absent); `fruit` a fruit kind (`building.neutral.physalis`, `…blackberry`, `…blueberry`; the first when absent); `nectar` its amount (the kind's own when absent); `decal` `{set, piece}` or "none" (the biome's first base decal when absent). Refused with the reason where it may not stand. On an older map a main base takes the place of its player's start in `playerStarts` (`replacedStart`), and a call whose change the map would not load is taken back and refused, never answered as done. `create_map` lays players 1 and 2's main bases in opposite corners (no decal): move them with `map_place`. **`map_convert_bases`** turns an older map's `playerStarts` and amber nodes into bases (`tools/maps/convert_bases.py` runs it over maps and saves). **`map_remove`** removes what lies within a radius of a point (`what`: bases, starts, entities, trees).
- **Looking at a map:**
  - `map_info` gives the layout and the check's problems for this map, `unreachableFromPlayer1` (every start, camp and site armies cannot walk to, as the map check finds them, with `armyClearance`: armies keep 2 cells clear of cliffs, deep water and trees either side, so a way narrower than 5 cells closes), and `readouts`, Layout's own: `narrowCells` and `passages` (walkable ground narrower than the widest unit, `widestUnit` metres, the largest 20 with their middle `at` and box) and `walks` (the shortest walk between each start and the next, `metres` and `straight`; null metres: no way through);
  - `map_picture` shows it from straight above as Layout's map sheet (levels, cliffs, contours over sculpted ground, ramps, water by depth with lakes and rivers), hills and hollows tinted with their edge, waterfalls white, then trees, sites, camps and starts;
  - `map_preview` writes the map picker's picture, and asks first.
- **Other placements** (units, buildings, scenery, items, cameras, a mission's regions) are edits of `map.json` and `scenery.json`. Read the map first, and follow skill canopy-maps.
- **Lock** (D175): a locked piece of scenery (`locked: true` in `scenery.json`), unit, building or base (`locked: true` in `map.json`'s entity or base; absent when unlocked) is passed over by the user's left clicks, hover and boxes; their right click locks and unlocks. An agent locks or unlocks with `edit` on that field (`set` true; for an entity or base, `remove` it to unlock). Nothing but the editor reads it.
- **Atmospheres** (D124): `map_atmosphere {map, atmosphere?}` sets the atmosphere a map is seen in (none: its biome's own), changing only that field. A shipped map keeps its biome's own (D170: no one-off looks); tune the biome's atmosphere instead. `atmosphere_info {atmosphere}` gives an atmosphere as the renderer reads it: its base, its light (the sun as a compass bearing and height besides its vector, colours, lux, exposure, shadows, occlusion, fog of war, finish, the defaults filled in), bloom, fog, weather, and who uses it. Change one with `edit` on `landscape/atmospheres/<name>.json` (skill **canopy-assets**): a derived one (`base`) holds only its differences. Nothing in it depends on the hour.

## Campaigns (D85)

- **`create_campaign`** takes `{id, name, race}`. **`campaign_steps`** lists the steps, each mission's map and tech, its problems, and the `missionMaps`.
- **Editing steps:**
  - `add_campaign_step`: `{campaign, kind, title, id?, at?, map?}`. As the Steps view's Add does: the title goes into the campaign's text library and the step holds its key; a new mission gets its own flat map in `missions/`.
  - `move_campaign_step`: `{campaign, step, to}`.
  - `remove_campaign_step`: `{campaign, step}`.
  - `set_campaign_step`: `{campaign, step, fields: {…}}`, where `null` removes a field.
  - A `step` is its id or its index.
- **Tech:**
  - `set_mission_tech`: `{campaign, step, set: {"unit.x": "new" | "blocked" | "locked" | "available"}}`.
  - `mission_tech_tree`: `{campaign, step}` gives the Tech view as data.
- **Drafts and outlines (D110):** `add_campaign_step` takes `draft: true` (a draft mission gets no map) and the kind `earlyAccess` (one line in the whole game). `campaign_outline {campaign, step}` reads a step's outline; `set_campaign_outline {campaign, step, fields}` merges fields into it (null removes): purpose, cast, threads, tension, kinds, pitch, pillars, objectives, minutes, beats, sketch, location, madeAs, shots. The user's views: Steps, Outline (one-pager, tabletop, beats, pages, shots) and Read-through.
- **Players:** `set_mission_players` takes `{map, players}` (any map's id or package path, D198) or `{campaign, step, players}`. It replaces the map's computer players as the map's Players panel does; a map without a mission section gets one (a campaign's mission from its step, any other map playing by skirmish rules).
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
  2. `map_outlines` (or `map_blocks`) for the plateaus, `map_ramps` for the ramps and hills.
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

- **After a change to the editor, run** `just capture-screens --out <folder> --only editor-ui`. It uses every workbench by hand (clicks, typing, keys, drags), on a copy of the base package, and fails with a picture and the widget list of each failed check. Its flows are `game/src/screens/capture/ui/`.
- **Run** `--only editor`, `blocks`, `lab`, `editor-campaigns` and `effect-graph` for the pictures.
- **A new tool** (MCP and the assistant) is one row of `crate::tools::TOOLS` (`crates/editor/src/tools.rs`): its name, group, timing (`Now`; `AfterCheck` for answers that depend on the check; `Later` for work on a thread, waited for 15 minutes), whether the assistant asks first, its description, its arguments' type (beside the feature that answers it) and its answer, a method of the shell. The server's list and instructions, the assistant's tools and prompt, and the dispatch all read the table. Add the tool to this skill.
- **An operation users and agents both perform** (rename, delete, add a campaign step, a mission's map, a map's players) lives once in `ops.rs` or `campaign/ops.rs`; the dialog or panel and the tool both call it.
- **A new map tool** (a block-editor tool) is a row of `world::tool::TOOLS` and its hooks in its own module (docs/editor.md, Adding a map tool).
- **Label new hand-drawn widgets** (`response.widget_info(...)`), so screen readers and the test can find them.
- **Tabs and unsaved edits** (D175): closing a tab (its × or Cmd+W) with unsaved edits asks Save, Don't save or Cancel (`shell/prompts.rs`); Don't save gives that document's edits up (`Store::discard_where`). The Maps editor reopens the last map from the user folder's `editor/settings.json`. A flow that leaves that file behind changes later captures: `editor-ui` removes it at the end of its last-map check.

## Previews (D176)

- **The map panel's galleries** show every placeable as a picture: block kinds, soils, wall faces, grass, detail pieces, patch recipes, scatter sets and their pieces, Place's catalog, the map's water. Sets and categories are dropdowns above them; the brush's settings come first. Camps are the content's camps (a leader and its followers, tagged Easy, Medium or Hard), not three strengths; MCP's `map_place` camp still takes a `tier`.
- **Regenerate the pictures** after adding or changing a patch recipe, scatter set, scenery piece, soil, grass kind, wall face or water profile: `just previews` (everything, a few minutes) or `just previews patch scatter` (only those kinds: scenery, patch, scatter, soil, grass, wall, kind, water, base); `--missing` renders only what has none. They land in `base/previews/<kind>/<id>.jpg` (192 px JPEGs on a zinc stage, not cooked or shipped); commit them with the content. An open editor shows them at once.
- New gallery widgets go through `world/gallery.rs` (`tile`, `grid`, `dropdown`, `picture_dropdown`), which label themselves for `capture-screens`.
- **Brush presets and preview** (D176 addendum): Soil, Shape, Scatter and Details have preset chips under their Size (`world/presets.rs`; the numbers under Custom), and hovering shows what a click lays at half opacity (`world/brush_preview.rs`; Scatter's ghosts are the very pieces a click lays). A new brush with strength or falloff gets a preset row (`presets::row`, `presets::custom`) and a preview; `Editor::map_brush` reports the brushes' values, presets and what the preview shows to `capture-screens`.

## Pitfalls

- **Large answers:** `list_elements` with no editor lists everything, which is large. Name the editor (maps, campaigns, units, abilities, effects, buildings, races, assets, lab).
- **Map geometry:** placements snap as the simulation requires. Buildings and bases' hall spots go on the 2-cell building lattice, units on cell centres. A placement where it may not stand is refused, with the reason.
- **Failed steps:** a step that fails changes nothing (`edit` is all or nothing). Read the error, fix the command, and send it again.
- **Lost edits:** edits are lost if a headless server stops unsaved.
- **Files written at once:** imports and map previews write files immediately, outside the undo history.
