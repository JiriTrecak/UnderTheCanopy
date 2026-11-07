---
name: canopy-assets
description: How Under the Canopy stores art (models, textures, icons, portraits, sounds, ground textures) as asset folders, how definitions and maps reference them, placeable scenery, landscape files, and how assets reach the cooked pack. Use when adding, replacing, reviewing or referencing any art.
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
  - `wind`, `canopy`, `blocker`, `vegetationClearance`, `dimensions`.
- `shading: "building"` gives a structure the building material; the default is prop.
- **Buildings at work** (D65): a building model may declare the states `idle` (its rest pose: a still clip, nothing moves), `work` (loops while it works), `spawn` (once per trained unit) and, for a tower, `attack` (once per shot its crew fires; a node named `turret` turns to face the target, its sockets with it). A network node (D66) works while it powers the network. Moving parts are rigid nodes, not skins; event `time` is seconds into the clip. A material's glTF extra `activeGlow: {pulse, flow}` makes its emission dark at rest and alive while the building works. Built by `tools/buildings/<building>.py` from a segmented Tripo model; review on the `beetle-bench` map.

**Ground textures** (`terrain-material`) carry `terrain`: tile size, atlas, channel roles and packed runtime tiles.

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
- `light`;
- `editorHidden`.

## Landscape

A map's look is a **biome** (what the world is made of) under an **atmosphere** (how it feels), D118; `canopy_render::look` composes them.

- `landscape/biomes/<id>.json` (the id is the file's name) is what the world is made of: ground layers (`terrain`), the water, the floor and forest beyond the map (`surroundings`: `floorTexture`, `floorColor`, `forest`), `groundCover`, `motes` (dust in the canopy's light, falling leaves), the block recipe (`blocks`), `ambience`, and `atmosphere`: its default atmosphere's id. A biome may start as a copy of another, `"base": "<biome id>"`, and hold only what it changes (objects merge field by field, lists replace, `null` removes): that is how a data-only biome borrows a generator recipe (`blocks`) it does not write itself. Without any `blocks` a map's blocks keep their raw heights in the soil layer, with no cliffs, paint or scatter generated. Biomes of every loaded package count (the map's and its campaign's too); a map may name any of them, and the content check refuses one that does not exist.
- `landscape/atmospheres/<name>.json` (id `atmosphere.<name>`, layered across packages like definitions) is how a place feels, reusable across biomes: `daylight` (a profile of `config/lighting.json`: the day and night palettes, with the dawn, dusk and night toning), `light` (sun, ambient, sky and bounce tints and strengths, sun direction and height, shadow softness, `frost`, `shadowCeiling`, `nightUnits`), `canopy` (the crowns' dappled shade: `strength` is how much sun they take, `skyShade` the share of it that also falls on the sky's light, D94), `grade`, `bloom`, `contact`, `shafts` (volumetric haze and light shafts; `overheadStrength` and `shaftElevation` shape them per camera, D64), `haze` (`{color, start, end}`: distance haze over the floor and forest beyond the map), optional `fog` and `weather` (the default of maps that set none). Frozen Dream and Underleaf each have one named after them.
- **Fog** (`fog`, optional; none keeps the look as it was): `distance` fog in Warcraft III's styles, `{style: linear|exponential|exponentialSquared, from: eye|focus (eye by default, as Warcraft: zooming out fogs more; focus counts distances past the camera's distance to what it looks at, so every zoom fogs alike), color, start, end (linear), density (exponential styles, per metre past start: about 3 / the 95% distance for exponential, 1.7 / it for squared), max (0–1, what the farthest ground and the sky take)}`, and `height` fog, `{color?, top, falloff, density, max?}`: densest at and below world height `top` (cliff level n stands at 3n m), falling to a third every `falloff` metres above, integrated along the view, so chasms and low ground fill while ledges stay clear. It covers terrain, scenery, units, water, the floor and forest beyond the map, effects (additive light only dims) and the sky; the fog of war goes over it; the minimap and portrait never take it. `canopy shot --atmosphere <id>` previews a map under another atmosphere.

A dark mine (Reforged's green-grey mine fog over chasms; Frozen Dream's lowland lanes, level 2 at 6 m, drowned while its plateaus and mains stay clear):

```json atmosphere
{
  "id": "atmosphere.mine-fog",
  "name": "Mine fog",
  "description": "A dark mine: dim cold light, dense green-grey fog, chasms drowned in it.",
  "daylight": "temperate",
  "light": {
    "sunTint": "#fad6d6", "sunStrength": 1.3, "sunDirection": 118, "sunHeight": 55,
    "ambientTint": "#5a6a80", "ambientStrength": 0.22, "skyTint": "#3a4558", "bounceTint": "#4a4a40",
    "fillStrength": 0.3, "shadowSoftness": 4.5
  },
  "canopy": {
    "height": 150, "scale": 100, "coverage": 0.1, "softness": 0.12, "strength": 0,
    "sway": 1.2, "speed": 0.3, "cloudShadow": 0, "seed": 517
  },
  "grade": {
    "exposure": 1.0, "contrast": 1.12, "saturation": 1.0, "highlightShoulder": 0.5,
    "shadowTint": "#202838", "highlightTint": "#fff4ea", "splitStrength": 0.5, "shadowLift": 0.015,
    "vignette": 0.35, "daytimeLutStrength": 0
  },
  "bloom": { "strength": 0.2, "threshold": 1.0, "knee": 0.3, "radius": 3 },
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
- `landscape/water/<name>.json` is a water profile (a biome's water, or one a map's water flow names). An optional `glint` (0 none) adds sun glitter on the ripples.

```json water
{
  "id": "water.example-pond",
  "name": "Example pond",
  "water": {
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

## Reviewing art

AGENTS.md has the unit readability rules: check at game zoom, from above, and in every player colour.

```bash
just shot --map frozen-dream --gallery --camera 128,128,0.7 --out target/shots/units.png
```

`--gallery` places one of every unit and building around the middle of the map's starts.
