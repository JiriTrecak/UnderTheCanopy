---
name: canopy-assets
description: How Under the Canopy stores art (models, textures, icons, portraits, sounds, ground textures) as asset folders, how definitions and maps reference them, placeable scenery, landscape files, how assets reach the cooked pack, model budgets, the material set and its ranges, environment kits (shared texture sets, modular pieces, variants, hand-made LODs), and taking proportions from Reforged. Use when adding, replacing, reviewing or referencing any art.
---

# Assets

Read **canopy-packages** first. Assets live in a package's `assets/` folder:
- **one folder per asset**, anywhere below `assets/` (free organisation);
- each holds an `asset.json` and its files.

The id inside `asset.json` is the asset's only id. Everything references assets by it:
- definitions: `model`, `icon`;
- spells: `presentation.icon`;
- effects: `{asset, role, index}`;
- maps: placement `appearance.asset`;
- biomes, rules icons, `config/glow.json`.

Authority: `crates/content/src/assets/package.rs` (formats and the registries built from them) and `assets/models.rs` (capabilities).

## asset.json

```json asset
{
  "id": "asset.models.units.example-spearman",
  "name": "Example Spearman",
  "kind": "unit",
  "tags": ["example"],
  "race": "ants",
  "resources": [
    {"role": "geometry", "index": 1, "format": "glb"},
    {"role": "albedo", "index": 1, "format": "png"},
    {"role": "team_mask", "index": 1, "format": "png"},
    {"role": "source", "index": 1, "format": "blend"}
  ],
  "transform": {"scale": 1, "pivot": [0, 0, 0], "up": "Y", "forward": "+Z"},
  "capabilities": {
    "teamColor": {"mode": "mask", "slots": ["TC_TeamColor"], "mask": {"role": "team_mask", "index": 1}},
    "animations": [
      {"semantic": "idle", "clip": "idle", "loop": true, "events": []},
      {"semantic": "attack", "clip": "attack", "loop": false, "events": [{"name": "hit", "time": 0.5}]}
    ],
    "sockets": [{"name": "projectile", "node": "socket_projectile", "offset": [0, 0, 0]}],
    "groundContact": {"mode": "pivot"}
  },
  "display": {"scale": 2, "character": "base", "healthHeight": 2.2},
  "license": "Original artwork for Under the Canopy."
}
```

**Files** are named `<role>.<format>`, or `<role>_<n>.<format>` for the n-th file of a role. Every listed file must exist.
- Runtime roles: `geometry`, `albedo`, `normal`, `roughness`, `metalness`, `occlusion`, `team_mask`, `emissive`, `image`, `audio`, `data`.
- `source`, `recipe`, `build`, `generation` and `reference` are working files. They are kept in git but never cooked or shipped.

**Kinds:** `unit`, `creature`, `building`, `tree`, `foliage`, `prop`, `bridge`, `terrain-material`, `icon`, `interface`, `texture`, `audio`.
- An audio asset holds one clip as `audio.wav` (short sounds, cooked to PCM) or `audio.mp3`/`audio.ogg` (music and voice, streamed as they are). Content never names a clip: it names a sound event (skill **canopy-sounds**).
- An icon (or a portrait) is its own asset of kind `icon` with one `image` file; `tools/icons/icons.py` also keeps the painted foreground (`source.png`) and its request (`generation.json`) beside it, so a background change is a recompose. Making or changing an icon follows the **canopy-icons** skill. Model assets don't carry portraits.

**Model fields:**
- `transform` is applied when cooking.
- `display` is how the model is shown everywhere: runtime scale, animation profile (`character`), health bar height. A definition may override the health bar height and profile in its own `presentation`.
- `display.portrait` (optional): `{"focus": [x, y, z], "size": s, "turn": degrees}` in the model's own space. A model whose close dialogue portrait (a speaker's, in a scene) misses its face says what to frame: a cube of side `size` round `focus`, the model turned `turn` degrees (default −18) so a face hidden behind gear from the front shows. Scene singles favour that side too. Check it with a scene capture of the speaker's line.
- `capabilities`:
  - `teamColor`: which material slots take the player colour, through a mask or a whole slot;
  - `animations`: the semantic → clip map, with events such as the `hit`/`release` contact time as a share of the clip; a gait (`walk`, `run`, `charge`, `carry_walk`, `carry_run`) may declare `nominalSpeed`, the ground speed in the model's own metres per second at which its clip plays at rate 1 without sliding feet. The clip's rate is then the unit's measured ground speed ÷ (`nominalSpeed` × the scale it is drawn at), clamped to 0.4–3×. Without it, gaits play at the engine's 1.5×, as the ants do;
  - `sockets`: model nodes for missiles, cargo and effects;
  - `groundContact`: `pivot` or `terrain`;
  - `wind`, `canopy`, `blocker`, `vegetationClearance`, `dimensions`;
  - `materials`: per-material overrides, by glTF material name (below).
- `shading: "building"` gives a structure the building material; the default is prop.
- **Scenery that moves** (D118): a placed model (scenery, a standing tree) whose `animations` declare `idle` (or else `stand`) loops that clip where it stands, each placement from its own point in the clip (from where it stands; the same on every machine). Swinging lanterns, turning wheels, lifts: rigid nodes or a skin, baked like any clip. Nothing else of the model changes; trees with only `hit`/`fall`/`decay` stand still as before.
- **Material overrides** (D118), `capabilities.materials`, a list of `{"material": <glTF name>, …}`; unset fields keep the glTF's:
  - `blend`: `opaque`, `cutout` (alpha-tested at `alphaCutoff`), `alpha` (blended), `additive` (adds colour × alpha, unlit: glow cards, light shafts) or `modulate` (multiplies the scene by its colour faded to white by alpha, unlit: stains, shade). Blended materials cast no shadow and write no depth; additive and modulated ones need no sorting, alpha-blended ones sort by model (back to front), not by instance or triangle. In a glTF, `alphaMode` and `doubleSided` are read as usual, and the material extra `blend: "additive" | "modulate"` says what glTF can't; the override wins.
  - `doubleSided`, `castsShadow`, `alphaCutoff`.
  - `emissivePulse`: `{"period": s, "min": a, "max": b, "curve": [0–1 ×2–8], "sync": false}`: the emission (an additive material's whole colour) runs from `min` to `max` over `period` seconds along `curve` (evenly spaced, looped) or a sine; each placement at its own phase unless `sync`. Live models (units, buildings) pulse in step.
  - `uvScroll`: `[u, v]` texture lengths per second for every texture of the material: water, lava, conveyors.

```json
"capabilities": {
  "animations": [{"semantic": "idle", "clip": "sway", "loop": true, "events": []}],
  "materials": [
    {"material": "lamp", "emissivePulse": {"period": 1.3, "min": 0.6, "max": 2.2, "curve": [0.7, 1, 0.4, 0.9, 0.6, 1, 0.2, 0.8]}},
    {"material": "glow", "blend": "additive", "doubleSided": true},
    {"material": "lava", "uvScroll": [0, -0.35]}
  ]
}
```
- **Buildings at work** (D65): a building model may declare the states `idle` (its rest pose: a still clip, nothing moves), `work` (loops while it works), `spawn` (once per trained unit) and, for a tower, `attack` (once per shot its crew fires; a node named `turret` turns to face the target, its sockets with it). A network node (D66) works while it powers the network. Moving parts are rigid nodes, not skins; event `time` is seconds into the clip. A material's glTF extra `activeGlow: {pulse, flow}` makes its emission dark at rest and alive while the building works. Built by `tools/buildings/<building>.py` from a segmented Tripo model; review on the `beetle-bench` map.

**Ground textures** (`terrain-material`) carry `terrain`: tile size, atlas, channel roles and packed runtime tiles. `tools/terrain/pack_ground.py` packs one from a generated picture; for gpt-image's own tileable pictures use `--wrap mend --level 2 --flatten 0.6` (no doubled seam band, no edge grooves, no repeating blotches), then set the biome layer's `tint` until its median in a `canopy shot` matches the reference patch (D147). A layer that fades keeps its weight under later paint and its fade stops at walls; keep every layer's `blend` at 0.45 or under, or its low texels let the base ground through, and order the extras floors first, washes last (D150). A biome takes up to 32 extras (D162); only the ones a map paints cost GPU memory.

## Pack entries

`just cook` builds `target/cooked/canopy.pack` from the asset folders. Each runtime file becomes the entry `<asset id>/<file name>`, for example `asset.icons.command-attack/image.png`, wherever its folder sits. Code and UI config that name a file directly use that form: `config/ui/theme.json` images, biome textures. `just cook --inspect <asset id>` shows what an asset cooked to.

The cooker also stages the base package's documents into `target/cooked/base` for packaging.

## Placeable scenery

`scenery/<free folders>/<name>.json` is a piece maps place (objects in `scenery.json`) and biomes use (forest trunks). It names its model and its placement rules. A piece with `harvesting` (`{"definition": <resource>}`) becomes that resource where it stands on playable ground. In the base game trees are no resource (D62): a tree's trunk closes the ground with a `blocker` instead, so tree walls stay solid.

```json scenery
{
  "id": "scenery.example-pine",
  "name": "Example pine",
  "category": "foliage",
  "type": "prop",
  "model": "asset.models.environment.woodland-pine-a",
  "blocker": {"width": 3.3, "depth": 3.3, "shape": "ellipse"}
}
```

Optional fields:
- `blocker`/`blockers`: ground collision in the model's metres;
- `deck`: a walkable bridge deck;
- `light`: the point light it always gives (D118): `x, y, z` offset in model metres from the origin or from `socket` (a `socket_*` name or node of the model), `color` `#rrggbb`, `intensity` 0–64, `range` metres (above 0, at most 48; times the placement's scale), `falloff` (`warcraft`, the default since D121: Warcraft III's own lighting, `intensity · colour · (1 − d / range) · N·L` in display values, so intensity 1 lights a surface facing it as brightly as its own colour and the Warcraft lights on a surface together light it at most that brightly: tight pools with bright, saturated hearts that run to yellow-white, about 0.5 for a lantern's glow, 1–1.5 for a torch whose pool should read at night, Warcraft's light records as they are; `linear`: `intensity · (1 − d / range)` in light, broad, soft washes (D118); `physical`: the spells' windowed inverse square, `intensity / d²`), optional `flicker: {amount 0–1, rate 0.1–30 per second}` (shown only, each placement on its own phase). It lights the terrain, scenery, units and buildings, casts no shadow;
- `effects`: up to 4 looping effects it plays while on screen (D118), `{effect, socket?, x?, y?, z?}`: a torch's flame, a brazier's fire, spores. Each placement starts at its own phase. Particle, decal, ribbon and graph layers play; light, mesh and sound layers do not (the piece's light is its `light`: scenery lights scale to hundreds per map, while the 8 effect lights stay the spells'), so `effect.fire.torch` on a torch shows its flame and the torch's `light` lights the ground;
- `editorHidden`.
- `type`: `prop` (the default for placed pieces) or `water` (D164): a **water piece**, a flat card lying on the water's surface (lily pads, floating leaves). Its model is a card a metre across at scale 1 embedding its picture (`tools/props/water_pieces.py` makes them from gpt-image paintings: straight colour, alpha cut, colour bled past the edge); the water draws that picture riding its swells, not the scenery pass. It has no blockers, deck or harvesting, and shows only on water.

**Scatter sets** (D164), `landscape/scatter/<name>.json`, id `scatter.<name>`, are what the editor's Scatter brush lays: `{"id", "name", "pieces": [{"scenery", "weight"?, "radius"?}], "scale"?: [min, max]}`. `weight` is how often a piece is picked (1), `radius` how far other pieces keep from its middle in metres at scale 1 (half the widest side of its largest blocker, or 1 m; a water piece 0.45), `scale` the range pieces are laid at (0.7–1.3). A set is all ground pieces or all water pieces. Add one for each family of pieces that belong together (a map's ground cover, its pads):

```json
{"id": "scatter.example-cover", "name": "Example cover",
 "pieces": [{"scenery": "scenery.example-clover", "weight": 3}, {"scenery": "scenery.example-moss", "radius": 2.5}],
 "scale": [0.8, 1.2]}
```

**Patch recipes** (D169), `landscape/patches/<name>.json`, id `patch.<name>`, are what the editor's Patch tool lays inside a patch's outline, by the distance in from its edge in metres: `{"id", "name", "bands": [...], "ground"?: [...], "wander"?: 3, "fade"?: 2}`. A band is `{from?: 0, to?: (all the way in), blend?: 4, pieces: [{scenery, weight?, radius?}] | set: "scatter.<name>", cover, scale?, grow?, clump?, groups?}`: its pieces at `cover` (the share of ground their footprints cover where the band is whole), whole between `from` and `to` and blending over `blend` metres at each end; `grow` (0–1) makes the scale follow the depth into the band, `clump` (0–1) gathers pieces with clearings between, `groups` (metres) lets neighbours share one kind of piece. A ground band is `{set, group, from?, to?, blend?, cover, size?: [0, 1]}`: the map's biome's detail set's group (soft stains, moss, litter), sized within the pieces' range and smaller towards the edge. `soil: {texture, from}` paints a ground texture of the map's biome (`asset.terrain.<name>`) cell by cell from `from` metres in, its biome `fade` carrying it softly to the edge; the patch owns those cells and puts them back when it goes. `wander` jitters the depth so band borders wander; `fade` thins everything to nothing at the edge. Bands are laid in the recipe's order: put the big ones first and flat litter last. Put a band's radius at the piece's visible footprint (the giants' are 2–20 m), not its blocker. The content check refuses unknown scenery or sets, a band with both or neither, and windows or shares out of range. `patch.forest-grove` (the old Underleaf frame's look: moss, pebbles and clover at the edge, leaves and nuts, clover and sorrel, porcini, inkcaps, morels and glowing bonnets, ferns, cones, parasols and roots in the core) and `patch.leaf-litter` (leaves, needles, twigs and a few nuts) are the first.

A lit torch:

```json scenery
{
  "id": "scenery.example-torch",
  "name": "Example torch",
  "category": "landmark",
  "type": "prop",
  "model": "asset.models.environment.glass-road-lantern",
  "light": {"x": 0, "y": 0.3, "z": 0, "socket": "socket_flame", "color": "#ff8a35",
            "intensity": 1.5, "range": 9, "flicker": {"amount": 0.3, "rate": 7}},
  "effects": [{"effect": "effect.fire.torch", "socket": "socket_flame", "y": -1.2}],
  "blocker": {"width": 0.8, "depth": 0.8, "shape": "ellipse"}
}
```

A linear light's intensity is what it gives at its centre: about 1–2 for a torch or lantern pool, 0.1–0.5 for a faint glow. Every preset shows up to 236 scenery lights and 112 scenery effects at once (`Quality::scenery_lights`, `scenery_effects`), twice the densest view of Warcraft III's Forsaken mine, so real maps never reach the budget; past it the nearest win. A map's objects can change all of it per placement (skill **canopy-maps**).

## Landscape

A map's look is a **biome** (what the world is made of) under an **atmosphere** (how it feels), D118; `canopy_render::look` composes them.

- `landscape/biomes/<id>.json` (the id is the file's name) is what the world is made of. The base game has one biome, `wood-grave` (D170): every map names it, and a map never carries a look of its own. A biome holds ground layers (`terrain`), the `water` and an optional `shallowWater` (the profile of painted shallows: a thin sheet lying on the ground painted there, with rounded banks, D132; without it shallows are the biome's water over its waterbed layer), the floor and forest beyond the map (`surroundings`: `floorTexture`, `floorColor`, `forest`), `groundCover`, `motes` (dust in the canopy's light, falling leaves), the block recipe (`blocks`), `ambience`, and `atmosphere`: its default atmosphere's id. A biome may start as a copy of another, `"base": "<biome id>"`, and hold only what it changes (objects merge field by field, lists replace, `null` removes): that is how a data-only biome borrows a generator recipe (`blocks`) it does not write itself. Without any `blocks` a map's blocks keep their raw heights in the soil layer, with no cliffs, paint or scatter generated. Biomes of every loaded package count (the map's and its campaign's too); a map may name any of them, and the content check refuses one that does not exist.
- `landscape/atmospheres/<name>.json` (id `atmosphere.<name>`, layered across packages like definitions) is how a place feels, reusable across biomes: `daylight` (a profile of `config/lighting.json` by name, `temperate` or `winter`: the day and night palettes with the dawn, dusk and night toning; or its own moods, D124: `{"keys": [{hour, until?, mood?, sun, ambient, sky}]}`, a mood (`night`, `dawn`, `day`, `dusk`, `static`) holding from `hour` to `until` and blending linearly into the next key, a key without `until` a moment; 43 atmospheres such as `meadow-day`, `spring-day`, `golden-evening`, `catacomb` start from Warcraft III's lighting environments), optional `base` (another atmosphere this file holds only its differences from, D124), `light` (sun, ambient, sky tint and strengths, sun direction and height, shadow softness, `shadowSpread` (the sun's width in degrees, 0–12: shadow edges widen with the distance to their caster, D135), `canyonShade` (0–32: ambient and sky light fall towards `canyonShadeTint` where the terrain hides the sky, canyon floors and wall feet; 0 none, D135), `frost`, `shadowCeiling`, `units` (a light of their own on units and buildings, as Warcraft III's unit light rig, D121: `{keyTint, keyStrength, keyDirection?, keyHeight?, fillTint, fillStrength, followsDaylight?}`, tints and strengths over the daylight palette's sun and ambient like `sunTint`/`sunStrength` and `ambientTint`/`ambientStrength`; the key comes from the sun, with its shadows and canopy shade, unless `keyDirection` or `keyHeight` gives it its own; it replaces the sun, ambient, sky and environment on live models only, so a dark map keeps its army readable: about key 0.6 and fill 0.3 in a torch-lit mine; absent, units are lit as everything else), `environmentStrength`: the share of the environment's sky light and reflections surfaces take, 0–4, 1 when absent; that light is the ambient's shape (brightest from above) and follows the ambient's tint and strength and the hour, so a dark place with a dim ambient is dimly lit by it too, D121), `canopy` (the crowns' dappled shade: `strength` is how much sun they take, `skyShade` the share of it that also falls on the sky's light, D94), `grade`, `contact`, optional `bloom` (none when absent, disabled by D121: it added under 0.2 levels anywhere, spells included; glows belong in effect textures), `shafts` (volumetric haze and light shafts; `overheadStrength` and `shaftElevation` shape them per camera, D64), `haze` (`{color, start, end}`: distance haze over the floor and forest beyond the map), optional `fog` and `weather` (the default of maps that set none). Wood Grave's is `atmosphere.wood-grave`; the rest are the workbench's library.
- **Fog** (`fog`, optional; none keeps the look as it was): `distance` fog in Warcraft III's styles, `{style: linear|exponential|exponentialSquared, from: focus|eye (focus by default: distances count past the camera's distance to what it looks at, so every zoom fogs alike; eye is Warcraft's, where zooming out fogs more), color, start, end (linear), density (exponential styles, per metre past start: about 3 / the 95% distance for exponential, 1.7 / it for squared), max (0–1, what the farthest ground and the sky take)}`, and `height` fog, `{color?, top, falloff, density, max?}`: densest at and below world height `top` (cliff level n stands at 3n m), falling to a third every `falloff` metres above, integrated along the view, so chasms and low ground fill while ledges stay clear. It covers terrain, scenery, units, water, the floor and forest beyond the map, effects (additive light only dims) and the sky; the fog of war goes over it; the minimap and portrait never take it. `canopy shot --atmosphere <id>` previews a map under another atmosphere. Fog colours are authored by day and follow the hour's ambient light (darker and cooler at night, warm at dawn and dusk) unless the fog sets `followsDaylight: false` (fog that glows by itself). Surfaces mix with the fog in display values, as Warcraft III does (`blend: display`, the default since D121): a quarter of a dark fog over black shows as a quarter of the fog's colour, so a fogged dark place stays dark while the distance still sinks into the fog. `blend: linear` mixes in light instead, which lifts the same quarter to more than half again as bright and washes dark places out (D120); keep it for fog that should glow.

A dark mine (Reforged's green-grey mine fog over chasms; Frozen Dream's lowland lanes, level 2 at 6 m, drowned while its plateaus and mains stay clear):

```json atmosphere
{
  "id": "atmosphere.mine-fog",
  "name": "Mine fog",
  "description": "A dark mine: dim cold light, dense green-grey fog, chasms drowned in it.",
  "daylight": "temperate",
  "light": {
    "sunTint": "#fad6d6", "sunStrength": 1.3, "sunDirection": 118, "sunHeight": 55,
    "ambientTint": "#5a6a80", "ambientStrength": 0.22, "skyTint": "#3a4558",
    "fillStrength": 0.3, "shadowSoftness": 4.5
  },
  "canopy": {
    "height": 150, "scale": 100, "coverage": 0.1, "softness": 0.12, "strength": 0,
    "sway": 1.2, "speed": 0.3, "seed": 517
  },
  "grade": {
    "exposure": 1.0, "contrast": 1.12, "saturation": 1.0, "highlightShoulder": 0.5,
    "shadowTint": "#202838", "highlightTint": "#fff4ea", "splitStrength": 0.5,
    "vignette": 0.35
  },
  "contact": { "strength": 0.85, "radius": 2.0, "bias": 0.06 },
  "shafts": {
    "enabled": false, "color": "#3c463c", "density": 0, "shaftDensity": 0, "baseHeight": 0.5,
    "heightFalloff": 24, "sunStrength": 0, "noiseScale": 0.05, "noiseStrength": 0.8, "driftSpeed": 0.3
  },
  "haze": { "color": "#3c463c", "start": 0, "end": 109 },
  "fog": {
    "distance": { "style": "exponentialSquared", "from": "focus", "color": "#3c463c", "start": 0, "density": 0.02, "max": 0.95 },
    "height": { "color": "#2f3a31", "top": 6.5, "falloff": 1.5, "density": 0.4, "max": 0.95 }
  }
}
```
- `landscape/water/<name>.json` is a water profile (a biome's water, one a map chooses in `landscape.environment.water`, or one a map's water flow names). **Its designer's handles** (D171): `calm` (0 still to 1 wild: the swells' height and the small waves' strength, both written for 0.5 so `calm` scales them, the wind's cat's-paws on the open water and how much the reflections waver; absent: the fine fields as written, no wind), `shallowColor` (the tint of clear shallow water: what lies under the water keeps that hue longest as it sinks), `deepColor` (the body where nothing shows), `clarity` (metres of water the eye sees through: the bed shows clearly by the banks, where the water reads shallow, and blurs and sinks into the body towards the deep middle) and `reflectionStrength` (the share grows with the view's slant, D132: from above the water shows its body, at a slant it mirrors; walls out of view mirror mostly sky). Water by the banks and under walls stays glassy; the waves bend what the water mirrors, so walls and plants waver in it, smeared upright where it is rough. The presets maps and the editor pick: `water.still-pond`, `water.forest-pond` (Wood Grave's), `water.breezy-lake`, `water.wild-water`; copy one to make another. The fine fields under them: `rippleScale` sizes the small waves and `rippleStrength` sets their height; `waves` the swells; an optional `glint` (0 none) is the sun's sparkle (Wood Grave's waters keep it 0: no sparkle on water). Optional `sky` (`{"zenith": "#…", "horizon": "#…", "clouds": 0–1}`) is the sky it reflects, as its colour under white sky light: the atmosphere's sky light tints and scales it, so a rose dusk or a plum low sun shows in the water (D132; the shared woodland sky without one) and `bankColor` the colour banks and walls show in it (a dark earth by default). `cloudStrength` draws pale cloudy patches drifting on the surface; `foamStrength` is foam along banks, on crests and currents (`waves.shoreWidth` its reach) and, on calm water, a fringe clinging to rock at the waterline, in the optional `foamColor` (pale by default; a rusty one reads as scum); optional `motes` (0–1) scatters bright floating specks (D132). Optional `patches` (0–1) darkens the body in broad still blotches where it reads deeper, and `causticColor` colours the light the waves gather on the bed (`causticStrength`: soft-glowing streaks in a few drifting spots), sunlight tinted by the shallow colour without one. `water.forest-pond` is a full example. `canopy shot --water <id>` previews a map with another water.
- `landscape/details/<id>.json` is a **ground detail set** (D133): the flat things lying on a biome's ground (stones, pebbles, cracked crust, sand ripples, stains, moss, wet sand, leaves and twigs) as pieces of one atlas, laid by hand in a map's `details.json` (skill canopy-maps). A biome lists the sets its maps may use in `details` (at most 8). Fields: `albedo` (a pack texture: straight colour with the piece's coverage in alpha, colour bled past its edge), `relief` (optional: the normal in red and green, the height in blue), `cells` (the atlas is that many squares a side) and `pieces` (at most 256): `{name, group, cell, span, size: [min, max], relief}`: the `group` is the picker's heading and the layer (groups draw in the order they first appear), `cell` and `span` its squares in the atlas, `size` its range in metres across, `relief` its height per metre across (0 for stains). It is lit and shadowed as the ground is and casts a short contact shadow by its height.
  - Build a set with `tools/terrain/build_details.py <manifest>.json --sheets <folder>` (Wood Grave's manifest is `tools/terrain/wood_grave_details.json`, the base pads' `tools/terrain/base_pads.json`; a piece several metres across gets a set and atlas of its own): from sheets painted flat-lit from straight above on a transparent background it cuts the shapes apart, packs the atlas, derives each piece's height, normals and contact shade, and corrects each group's colour (`groups`: `tone`, `tint`, `saturation`, `opacity`, `soften`), then writes the texture's folder and the set. The source sheets stay out of the repository.
  - Few pieces, alike, quiet: they are repeated with turn and size, and their colour must sit in the biome's ground (compare in a `canopy shot`, correct in the manifest's groups, not by repainting).

```json water
{
  "id": "water.example-pond",
  "name": "Example pond",
  "water": {
    "calm": 0.3,
    "shallowColor": "#2b5c60", "deepColor": "#102832", "clarity": 0.85, "rippleScale": 0.15,
    "rippleStrength": 0.055, "foamStrength": 0.02, "reflectionStrength": 0.5, "causticStrength": 0.18,
    "cloudStrength": 0.03, "flowSpeed": 1
  }
}
```

## Grounding

A model with `groundContact: {"mode": "pivot"}` stands on its pivot: its rest pose's lowest
point must be at the origin (within 3 % of its height, at least 5 cm). The cook refuses a
model that floats above it, so `just cook` and `just check` fail instead of the game showing
units in the air. Ground the model in its tool (its feet at the origin), or set
`transform.pivot` to the height of its lowest point.

Clips play in place: the simulation moves a unit, so a skinned model's clips (all but `death`)
must not carry its skeleton across the ground. The cook refuses a clip whose root stands off
more than 15 % of the model's height on average or drifts that far from start to end (preset
walk and run clips carry root motion; a lunge that returns is fine). Fix a Blender source with
`tools/units/tripo_in_place.py` (re-exports it), or a GLB that must not be re-exported with
`tools/units/glb_in_place.py` (edits only the root's keys).

## Model budgets

Triangle budgets per class are in skill **canopy-tripo** (Retopo to the budget): agreed 2026-11-07 from the Reforged study (D119; docs/art-direction.md, Models). Environment pieces are cheap:
- a rock, small prop, plant or spire about 1k triangles;
- a large rock, wall or kit piece 2–3k;
- a landmark frame piece (a giant trunk, a parasol, a fern crown) 4–6k.

The chunky look comes from big flat facets and baked normal and ORM maps, not from triangles; the concept carries little shape detail (canopy-tripo, Inputs with less shape detail). `tools/props/*.json` hold these budgets per piece for `import_tripo.py`.

## Materials

**Every material carries the full set**: base colour, normal, and ORM (occlusion in R, roughness in G, metalness in B, as glTF packs its occlusion and metallic-roughness textures), plus an emissive map only where something glows. Ranges, as Reforged's materials have them (about 850 measured):
- **Occlusion**: baked and mild, a mean about 0.85 (216/255): crevices dark, open faces white.
- **Roughness**: matte, a mean about 0.7 (180/255). Glossy only on purpose (chitin, glass, wet resin), down to about 0.3.
- **Metalness**: 0 on everything that isn't metal (stone, wood, chitin, leaf). Reforged gives real metal (brass, steel, rivets) 0.2–0.55 (50–140/255); ours is 1 where declared (D119: brass at 1 and 0.5 look nearly alike in our light), never on a dark base colour.
- **Emissive**: on about one material in seven (lanterns, runes, magic, windows), black elsewhere. A building's working glow is `activeGlow` (above).

**Tripo's maps are fixed on import** (D119). Tripo gives metalness to things that aren't metal (a 9 m acorn 0.41, fieldstones 0.16), roughness from glossy (a bastion 0.28) to chalky (fieldstones 0.97), and no occlusion. `tools/assets/materials.py` turns each imported Tripo material's maps into one ORM image (occlusion R, roughness G, metalness B; the exporter writes it as both glTF textures). Every Tripo import path runs it: `tools/props/import_tripo.py` (an item's `"materials"`), the building and siege scripts (`kit.import_tripo(path, metal=…)`), `tools/units/tripo_unit.py` (the spec's `"materials"`, and each equipment item's) and `tools/props/neutral_features.py`. It works in two halves:
- **On import**, while Tripo's segment names are there: **metalness** becomes 0 except where the piece declares metal, which gets `metalness` (1 by default: metal is metal in PBR), fading to 0 where its base colour is darker than a value of 0.35 (dark metal renders black in our light, which has no sharp reflections). **Roughness** is remapped per class to a target mean and range, keeping Tripo's variation: `out = mean + (r − r̄)·k` with `k = min(1, range ÷ (p98 − p2))`, clipped, over the texels the model uses. Matte 0.72 in 0.55–0.95, glossy 0.42 in 0.3–0.6, metal 0.45 in 0.3–0.7.
- **On export** (`kit.export`, `import_tripo.py`; scripts that export themselves call `kit.materials.bake_occlusion()` first): **occlusion** is baked in Cycles on the CPU on the finished model, armatures in their rest pose, at half the texture's size (64 samples), rays out to 6 % of the model's largest dimension, into the ORM's red channel. A few seconds for a prop, about ten for a 2048² building.

The declaration, every field optional (a building script passes it as keyword arguments):

```json
{"metal": "none", "metalness": 1.0, "glossy": "none",
 "roughness": {"mean": 0.72, "range": [0.55, 0.95]},
 "glossyRoughness": {"mean": 0.42, "range": [0.3, 0.6]},
 "metalRoughness": {"mean": 0.45, "range": [0.3, 0.7]},
 "occlusion": {"distance": 0.06, "strength": 1.0, "samples": 64, "scale": 0.5}}
```

- `metal` and `glossy`: `"none"`, `"all"`, a list of Tripo segment (`tripo_part_3`) or material names, or a rule whose tests all hold: `parts` (names), `hue` ([from, to] degrees of the base colour, wrapping), `saturation`, `value` ([low, high]), `tripoMetal` (Tripo's metalness at least), `tripoRoughness` (Tripo's roughness at most: where Tripo saw a glossy surface). Glossy never overlaps metal.
- `metal: "auto"` keeps Tripo's metalness ≥ 0.6 where the base colour looks like steel (saturation under 0.22, value 0.3–0.85) or brass, gold and copper (hue 18–58°). Black chitin and grey stone look like steel to it, so a piece with both names its metal instead. The beetles' scripts use `auto`; the ants have no metal (canopy-units, Materials by race).
- `roughness: "keep"` leaves Tripo's matte roughness; `occlusion: false` bakes none.
- Glossy on purpose (art direction: the ants' and beetles' chitin, glass, wet resin): `"glossy": {"tripoRoughness": 0.5}` keeps Tripo's own glossy areas glossy, a `hue` rule or segment names pick them.

A material that already has an occlusion map (one of our models imported again) is left alone, and so is every material a script makes itself. Existing models keep their maps until their race is reworked; to see what the fix does to one, or to apply it later, `Blender -b -P tools/assets/materials.py -- fix <in.glb> <out.glb> '<declaration>'` writes a fixed copy and `-- measure <glb>…` prints each material's mean metalness, roughness and occlusion over the texels it uses.

**Texture sizes**: 1024² for props and units, 2048² for heroes, buildings and kit sets (Reforged: environment 1024–2048², soldiers 1024², heroes and every building 2048²).

## Environment kits

A kit is a family of pieces that share one texture set, like Reforged's rails (straight, curve, broken), modular rock walls, portcullis walls at 0° and 45° with end caps, and sewer pipes. Reforged ships over 200 such families: most have one piece, the largest twenty or more, and about 60 textures are shared between families.

Engine support: D118 (Kits). A kit is **one `texture` asset** holding the set and **one geometry-only model asset per piece** whose `textures` bind it:

```json asset
{
  "id": "asset.textures.mine-rail-kit",
  "name": "Mine rail kit",
  "kind": "texture",
  "resources": [
    {"role": "albedo", "index": 1, "format": "png"},
    {"role": "normal", "index": 1, "format": "png"},
    {"role": "occlusion", "index": 1, "format": "png"},
    {"role": "albedo", "index": 2, "format": "png"}
  ]
}
```

```json asset
{
  "id": "asset.models.environment.mine-rail-straight",
  "name": "Mine rail, straight",
  "kind": "prop",
  "resources": [
    {"role": "geometry", "index": 1, "format": "glb"},
    {"role": "geometry", "index": 2, "format": "glb"},
    {"role": "geometry", "index": 3, "format": "glb"}
  ],
  "transform": {"scale": 1, "pivot": [0, 0, 0], "up": "Y", "forward": "+Z"},
  "textures": [
    {"asset": "asset.textures.mine-rail-kit", "baseColor": "albedo", "normal": "normal", "metallicRoughness": "occlusion", "occlusion": "occlusion"},
    {"asset": "asset.textures.mine-rail-kit", "material": "Sleepers", "baseColor": "albedo_2", "normal": "normal"}
  ],
  "lods": [{"geometry": 2}, {"geometry": 3}]
}
```

- **`textures`**: each binding names images of a `texture` asset by file stem (`albedo`, `normal_2`) for the slots `baseColor`, `normal`, `metallicRoughness` (glTF layout: G roughness, B metalness, so an ORM image serves both it and `occlusion`), `occlusion` and `emissive`. With `material` it textures that glTF material; without, every material without a binding of its own. A bound slot replaces what the glb embeds, so export pieces **without images** (Blender: glTF, Images: None) and keep the material names. Factors, alpha mode and extras still come from the glb. The content check refuses an unknown asset, a non-`texture` asset, a missing image or two bindings for one material; the cook refuses a binding whose `material` the glb lacks.
- **One copy, wherever it is used**: the cooker stores each distinct texture once in the pack, whatever model or asset it came from, and a world uploads it once for every model and material that binds it (`canopy-cook --stats` shows entries against distinct blobs; `canopy shot` prints the resident model textures). A kit's 2048² set costs the same for one piece or forty.
- **`lods`**: hand-made levels, finest first, each a further `geometry` file (index 2 or more, at most four levels). They cook into the piece (no model of their own) and replace the levels the cooker would make. Each level's materials must have names of the full model's; an animated model's levels use its nodes and joints by name. Without `screenSize` a level switches like a cooked one, by its deviation from the full mesh, measured when cooked; with `screenSize` (every level or none, shrinking) a level is drawn while the model covers less than that share of the view's height (scaled with the graphics preset's level of detail). Live models switch levels; **placed scenery still draws its full mesh** (renderer §9: levels of detail for scenery are Jiri's call), so a piece's levels pay off only once that lands.

- **One texture set per kit**: 2048² base colour, normal and ORM (emissive if any). Every piece's UVs lie in it, so a run of pieces reads as one material with no colour seam at the joins, and the kit draws as one material.
- **Pieces snap to the 4-cell block grid**: lengths and widths in multiples of 4 cells, the pivot on a lattice point, both ends cut to the same profile so any piece joins any other. A wall kit has a straight piece (4 and 8 cells), a 90° corner, a 45° diagonal, an end cap and a broken or gap piece; a gate or ramp piece where the kit needs one.
- **Variants only where repetition shows**: two or three of the straight piece and of a rock; everything else one.
- **Hand-made LODs**: Reforged's environment ships four levels at about 100, 99, 85 and 59 % of the triangles (243 models); its units and buildings ship one. Make LOD 1 at about 85 % and LOD 2 at about 60 % from LOD 0 in Blender: keep the UVs (the texture is shared) and leave the join edges untouched, so neighbours meet at every distance; drop small bevels and inner loops first, never the silhouette. Models without authored levels keep the cooked ones (D42).
- **Budget**: a kit piece is a large prop, 2–3k triangles (canopy-tripo).

**Making a kit** (Jiri, 2026-11-07, D119): the whole kit at once, never piece by piece, or it comes out random.
1. **One sheet**: a concept with every piece of the kit side by side (front-left, about 35° down, light grey, the same light, the low-poly clause), one Tripo generation, Retopo to the sum of the pieces' budgets, Segment, then split and snap the pieces in Blender. Every piece keeps the generation's texture, so the kit is one texture set.
2. **Adding to a kit later**: the new sheet's concept request takes the kit's own references: its original sheet and captures of its existing pieces (front-left and from the game camera), with the prompt naming the pieces it must match (stone, planks, trim, palette, edge bevels). The new pieces become a second texture set of the same kit (`<kit>` texture asset `_2`), checked against the old pieces side by side in the game before they ship. Never generate a kit piece alone without the kit's references.

## Cliff kits

A biome's walls can be modelled rock instead of a texture (Wood Grave's mossy fieldstone, D165): `blocks.kit` (the biome's own wall) or `blocks.walls[n].kit` (a wall the Walls brush paints) names the pieces the generator stands along every wall run, and the wall's texture (`cliff`, or the entry's own) stays for whatever no piece fits (ramp sides, odd drops).

```json
"blocks": {
  "cliff": {"albedo": "…/data.bin", "tile": 3, "roughness": 0.85},
  "kit": {
    "name": "Mossy fieldstone",
    "manifest": "wood-grave",
    "rock": {"albedo": "asset.terrain.wall-mossy-stone/data.bin", "normal": "asset.terrain.wall-mossy-stone-normal/data.bin",
             "band": 3, "tile": 3, "roughness": 0.85, "paintDepth": 0.8, "lipSink": 0.45, "lipBite": 0.55}
  }
}
```

`manifest` names `landscape/kits/<id>.json` (`{"kit": id, "pieces": [{"model", "role", "turn"?, "levels", "length"}]}`, written by the kit's fitter, `tools/terrain/cliff_kit.py`), whose pieces the kit takes when it lists none itself; a kit may also list `pieces` inline (`model` and/or more variants in `models`, `mirrors` (default true), `turn` for diagonals, `plate` in metres).

- **Piece contract**: origin on the cells' edge at the wall's top, +X along the wall, +Z out over the drop; the top flat at y = 0 back to z = −2, the lip rounding over from z ≈ −0.3, the face down to y = −3 (`levels` 1) or −6 (2) and 0.3 m more, out to z ≤ 0.6 only below y = −0.8. A straight piece spans x 0…`length`; a corner's two arms, `length` together, meet at the origin: `outer` x −2…0 facing +Z then z 0…−2 facing +X, `inner` then z 0…+2 facing −X; a `diagonal` turns 45° after its first arm (toward −Z for `turn: outer`, +Z for `inner`). Ends of a family share one profile. **Textures** (preferred, as the masses have them): one mesh, one material, TEXCOORD_0 in 0…1, base colour + normal (OpenGL, +Y) + one occlusion/roughness image (R occlusion, G roughness), every image exactly 1024² (they become layers of the ground's tile arrays; another size draws the piece from COLOR_0 with a warning in the log); the authored normals are kept, hard breaks included. COLOR_0 (rgb, display values) is the piece's albedo × baked occlusion: an untextured piece is shaded from it (pieces without colour take the rock texture as it is), and a textured one keeps it as its fallback.
- **Placement** (`canopy_scene::generate::kit`, render only, a pure function of map and biome): runs of wall chained along one look; every right angle (sharp, or a convex corner's chamfer) takes one straight slab stack turned to the mean of the two runs (45°), filling a concave turn, its lip just behind a convex apex, so corners read rounded; a diagonal turning back along the cells (135°) takes a corner model; 45° turns fan the straight pieces round them; other sharp turns break the run; corners overlap their neighbours rather than leave a plain wall in a cove a block wide. Between them straight pieces of the kit's lengths (any number of models per role and length) in a hashed order, never the same model twice in a row, stretched within ±8 % to fill the run and reaching 0.3 m over their neighbours at both ends, each turned 3–5° about its middle (stepping back so its lip stays behind the edge), a step back and a depth of its own, plates lifted or sunk a centimetre at most (their tops meet flush), mirrored (`mirrors`, default true for straights). Each piece is its model under one affine transform (D144): laid on the chord of its stretch of the run (reaching a little further where the run turns at an end, so joins stay closed), its top at the wall's top (following a top that falls, as along a ramp's side), scaled down to the deeper end's drop, plates along a run leaning back 0.2 m to their backs (`PLATE_TILT`). Drops stack: one or two levels take one piece (or two), three and more a one-level rim over two-level pieces; a kit with only two-level pieces stands one in for a single level, its lower half under the foot's ground or water. Ramp sides and the walls falling beside slopes (D128) take pieces too, down to a 0.3 m drop. Where a wall's drop gives out (a ramp's foot, a slope beside it) it runs on as a tail along its line, up to 12 m: the same pieces, keeping the drop of the wall they end, their tops following the ground and sinking under it, never squashed or restacked; where the ground beside a wall's end falls more than a metre in a metre (a hill's flank, as where a mesa's rim gives way to a hill) the wall ends there instead, its last pieces whole against the flank (D156). Corners take the deepest drop round them (a T sinks the taller piece's foot into the higher ground). Wall tops stop 1.3 m behind the edge where pieces stand, a metre short of a plate's inner end where plated straights stand (each end of a segment takes the rock standing there), the drawn ground sinking a little under the plates and leaning back with them, the walls' tops with it.
- **Rock material** (`vs_rock` / `fs_rock` in `terrain.wgsl`, drawn instanced: one buffer of the kit's models, one record a piece, culled by 32 m chunks; D144): a textured piece is shaded as scenery rock is (base colour factor × albedo, the normal map, occlusion and roughness from its image). An untextured piece is its COLOR_0 with the `rock` texture (mapped by world height every `band` metres and `tile` across, triplanar) as a faint grain and relief and a faint drift of colour by height; ledges facing up are brighter, the drop darker. Over that, colour and roughness only (the rock's own normals, maps and light kept, so its cracks show): by how much a facet faces up, the kit's lighter top colour (the manifest's `top`: `{"tint": "#rrggbb", "strength": 1}`; none: 12 % lighter), and over it the colour of any ground layer painted there by how much it covers, its soft edge crossing the pieces as one line (D144). A facet facing up is lit as the terrain beside it is (the ground's ambient and probe, canyon shade and shadow, no sky fill), its normal turning to the ground's where the ground covers it, so a painted top differs from the floor only by its cracks; faces keep the rock's light (D154). The sheer ground behind the pieces is drawn in the kit rock's texture at 0.3, a crevice, and every piece's feet reach 0.5 m under the ground at its foot (D156). Walls, rock and terrain are one decision (D159, the rules at the top of `canopy_scene::generate`): a drop of `WALL_STEP` across a cell edge (`RAMP_STEP` beside a ramp, `SLOPE_STEP` on a hill) is a wall, the one `steep` test every pass reads; a wall stands as kit rock or as the plain wall; behind it, and only there, the ground drops as one sheer sheet that stands no higher than the wall's top before it; nothing softens the ground there; ground no wall stands on is eased to at most 1.2 m a cell edge. So the shader's backing only ever shades the sheet behind rock; along a wall on the cells' axes the sheet starts a cell further in, behind the pieces' feet. `CANOPY_SHOW_BACKING=1` (any `canopy` command) draws the backing pure magenta, to see and count what of it shows. The manifest's `face`, `{"gain": 2.0, "saturation": 0.75}`, grades the rock's own colour (faces, and what the top colour leaves; none: as the pieces are). Grass painted on those cells grows on the tops too, thinning to none half a metre from the edge (`Generated::lips`).
- **Kits of heaped stones** (Wood Grave's mossy fieldstone, D165; spec `tools/terrain/wood_grave_kit.json`): one gpt-image redraw per sheet piece, one Tripo generation each, reduced in the fit (static rock is never Retopo'd, D136). Concepts come out as long banks; a piece takes a `span` of one (or a corner a `crop`) so its stones keep their proportions at the 3 m drop (`fit` prints each straight's length at its own proportions; keep the vertical stretch under about 1.3). `"plateau": "grid"` measures and cuts the heaped top flat; the spec's `palette` (tools/assets/stone.py, `moss` included) is shared with the biome's loose rocks (`tools/props/wood_grave_rocks.json`), so bank and boulders are one stone. Pointed stones are loose scenery (`scenery/wood-grave/rocks`, tags `sharp`, `spire`), placed along the rims: anything above a piece's top is cut off.

## Taking proportions from Reforged

Reforged's footman is 4.7 m tall (120 Warcraft units of 5/128 m) and 11.3k triangles. Measured against the ground, Reforged's props are sized for a unit about 2.3× taller than ours, so a size taken from Reforged (a wall's height, a rock, a doorway, a tree) is divided by 2.3. Building footprints keep their own rule (Warcraft's tile ratios, canopy-buildings), and the forest-floor giants keep theirs (docs/art-direction.md, What big means).

## Reviewing art

AGENTS.md has the unit readability rules: check at game zoom, from above, and in every player colour.

```bash
just shot --map frozen-dream --gallery --camera 128,128,0.7 --out target/shots/units.png
```

`--gallery` places one of every unit and building around the middle of the map's starts.
