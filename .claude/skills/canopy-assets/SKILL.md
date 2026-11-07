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

- `landscape/biomes/<id>.json` sets each biome's look: lighting, fixed ground layers, water, forest pieces. The renderer reads the base package's biomes. Its optional `motes` adds dust in the canopy's light and falling leaves; `atmosphere.overheadStrength` and `shaftElevation` shape the light shafts per camera (D64). `canopy.strength` is how much sun the crowns take, `canopy.skyShade` the share of that shade that also falls on the sky's light (default 1; lower keeps the shade cool and lit, D94).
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
