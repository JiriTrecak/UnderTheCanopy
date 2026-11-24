# Presentation, events and effects

Authority: `Presentation` and `Animations` in `crates/content/src/abilities/definition.rs`; `crates/content/src/effects/mod.rs` (effects, layers, `EffectBinding`, `EffectEvent`) and `effects/rules.rs`; the graph nodes in `crates/fx/src/flow/nodes.rs`; `abilities/publication.rs` (every bound effect and asset exists); emission in `crates/sim/src/abilities/events.rs`; playback in `crates/scene/src/effects/` and `crates/render/src/effects.rs`, cooked by `crates/cook/src/effects.rs`. Presentation is cosmetic: it never applies damage, selects targets, picks chain hops or delays simulation events.

## The `presentation` object

Every ability carries its presentation inline:

```jsonc
"presentation": {
  "icon": "asset.example.fireball-icon",       // optional: an asset with an image
  "animations": {"prepare": "attack", "release": "attack", "recover": "idle", "fallback": "idle", "channel": "idle"},
  "effects": [ /* effect bindings, unique ids */ ]
}
```

- `icon` is the command-card icon: an asset id whose folder has an image (`image.png`). A binding's `command.icon` overrides it per unit.
- `animations` name animation states of the caster's model (its `asset.json` `capabilities.animations`, e.g. `idle`, `attack`, `cast`, `charge`). A missing state falls back to `fallback`, then `idle`. `channel` (optional) loops during channel waves (else `prepare`). When prepare, release and recover name the same state it plays once, with its contact point aligned to the release tick.
- `effects` may be empty while visuals are still missing.

## Effect binding

| Field | Meaning |
|---|---|
| `id` | Unique in the presentation (≤64 chars). |
| `effect` | An effect id; it must exist (the loader reports `Unknown visual effect`). |
| `event` | Simulation event that starts it (table below). |
| `anchor` | `target`: placed at the event point and attached to the event target entity; `caster`: at the event origin (the caster when the event fired). A layer with `anchor: "source"` always uses the caster side. A `travel` layer flies from origin to point; Beam and Path nodes run between the cue's caster and target ends. |
| `lifetime` | `finite` (default): plays its duration once. `status`: only with `event: "statusApplied"` and `anchor: "target"` (checked); lasts exactly as long as the status (expiry, dispel, death, shield exhaustion, aura range loss). |
| `statusId` | Restrict a `statusApplied` binding to one status id when the ability applies several. |
| `durationFrom: "delivery"` | Take the event's `durationTicks` (projectile flight, status duration, channel length, wave interval, vision/summon/containment lifetime, revival delay): a `travel` layer flies that long, and a finite binding ends its sustained or looping layers after it. |

Finite bindings bound sustained or looping layers to the effect duration (or the delivery duration with `durationFrom`). No binding scales an effect: make it at the size of the area it shows (the targeting radius, the line's width). Status bindings and aura statuses are owned by the status. Aura refreshes emit no events, but their statuses still drive `statusApplied` bindings.

## Events

Origin is the caster position at the event (or the stated point); point is the target position.

| Event | When | Point / payload |
|---|---|---|
| `accepted` | Cast accepted (preparation starts) | aim; radius for point aims |
| `released` | Release succeeded; also manual weapon casts at the shot | aim; `durationTicks` = channel length for channels |
| `cancelled` | Unreleased cast cancelled, charge obstructed | aim; `reason` |
| `finished` | Recovery ended, persistent instance ended, toggle off | aim/anchor; `reason` |
| `waveStarted` | Channel start and after each wave | aim; `durationTicks` until the next wave |
| `wave` | Each channel wave and each persistent pulse (not the release run) | aim/anchor; radius |
| `projectile` | Projectile, chain, line, charge launch; each swarm seeker launch | aim; `durationTicks` travel estimate; line radius = width |
| `impact` | Projectile arrival, each chain hop, charge contact, each swarm bite | hit unit; origin = launch point / previous hop / seeker position |
| `healed`, `damaged`, `drained`, `manaRestored` | Per recipient of that operation | recipient; `amount` actually applied |
| `statusApplied` | Per recipient that gained the status | recipient; `statusId`, `durationTicks`, `untilDeath` |
| `dispelled` | Per dispel recipient | recipient; `amount` = statuses removed |
| `summoned` | Per created group | group centre (corpse position for corpse summons); `amount`, `spawned` ids, duration |
| `resurrected` | Per raised unit | raised unit |
| `teleported` | Per moved unit | new position; origin = old position |
| `visionCreated` | Per vision sensor | sensor point; `durationTicks`, radius |
| `converted`, `contained`, `sacrificed` | Per successful recipient | recipient |
| `releasedContained`, `digested` | Each passenger release / digestion pulse | passenger |
| `revivalStarted`, `revived`, `revivalCancelled` | Hero return scheduled / completed / failed | hero; delay as `durationTicks` |
| `splitStarted`, `splitEnded` | Linked form begins / ends | original unit; `spawned` member ids |
| `returned` | A swarm seeker delivers its cargo home | caster |
| `death`, `kill`, `weaponRelease`, `interval` | A trigger of that event qualified and ran | death/kill: victim point; weaponRelease: victim; interval: holder |
| `criticalStrike`, `evaded`, `cleaved` | Weapon modifier outcome from this ability | victim; caster = attacker |
| `weaponEnhanced` | Melee release enhanced by an attack bonus | victim |
| `enhancedHit` | Enhanced weapon hit dealt damage | victim |
| `weaponOrdered`, `weaponOrderCancelled` | Manual weapon cast ordered / abandoned | target |

`weaponHit`, `damaged` and `meleeDamaged` triggers have no event of their own; bind the events of their operations (`damaged`, `statusApplied`, ...).

## Effect file

One file each, `effects/<free folders>/<name>.json`, reusable by any number of abilities:

```jsonc
{"id": "effect.example.burst", "name": "...", "description": "", "durationTicks": 40, "loop": false, "layers": [ /* unique ids */ ]}
```

`id` must start with `effect.`. `name` is trimmed and must not be empty; `description` defaults to `""`, `loop` to `false`. `durationTicks` (positive) is the effect period; `loop` repeats it while an owner keeps it alive. Complete examples: `examples.md` §1. How to make an effect look good (layer roles, timing, colour, motion, recipes) is skill **canopy-effect-design**; the graph model is `docs/effect-graph.md` (D113, D115).

### Layer fields

A layer is where and when one graph plays:

| Field | Meaning |
|---|---|
| `id` | Unique in the effect (required). |
| `name`, `enabled` | A label; `false` skips the layer (default `true`). |
| `startTick` | Ticks after the effect starts before the layer's clock starts (0). |
| `anchor` | `target` (default) or `source`: which end of the cue the layer plays at. |
| `follow` | The emitter moves with the bound actor (default `true`); `false` stays where the event happened. |
| `offset` | `{x, y, z}` metres from the anchor, y up. |
| `sustain` | Plays as long as its cue (a status, a finite binding's end) rather than the effect's duration. |
| `space` | `world`: particles stay where they are born as the emitter moves on (a trail); `local` (default): they move with it. |
| `travel` | `{durationTicks, arcHeight?}`: the emitter flies from the caster to the target, or with the delivery in flight (`durationFrom: "delivery"`); `arcHeight` metres high in the middle. |
| `graph` | `{nodes, wires}` (required). |

### The graph

Each node is `{"id", "kind", "inputs"}`: `inputs` holds the settings that differ from the node's defaults. The flow nodes form one chain from the Spawner to a renderer, wired `{"from": "<id>.out", "to": "<id>.in"}` in the order things happen to the particles; a value node drives a setting, `{"from": "<id>.value", "to": "<node>.<setting>"}`. Times are seconds, distances metres, angles degrees; sizes are full widths; colours are linear RGBA keys `{"t", "v": [r, g, b, a]}` (above 1 glows). Curves are `{"keys": [{"t", "v": [..]}]}`, `t` 0–1 over the particle's life; ranges are `[min, max]` per particle.

| Group | Nodes (`kind`) |
|---|---|
| Spawn | `spawner` (one per layer, first): burst, stream or event (another layer's `emit`); life; ends with its life or the effect |
| Birth | `shape` (point, sphere, disc, ring, cylinder, box, ellipsoid; offset; follow none, parent, emitter, target), `launch` |
| Motion | `physics`, `turbulence`, `orbit`, `path` (emitter, caster or target to another, with an arc), `beam` (along the caster–target line), `bounce` |
| Appearance | `sizeOverLife`, `colourOverLife` (gradient, brightness, HSV `shift`, `team`, `opacity`), `spin`, `flipbook`, `shading` (ramp, heat, erosion, additive) |
| Events | `emit` (birth, death, interval, distance, step, bounce, end): fires another layer's event Spawner |
| Draw | `billboard` (texture; additive, alpha or distort; facing camera, ground, axis or velocity), `ribbon`, `light`, `mesh`, `sound` |
| Values | `randomRange`, `curveOverLife`, `curveOverTime` (repeating every `period`), `gradientOverLife`, `particleValue` |

Every setting and its default: skill **canopy-effect-design** (node table) and `crates/fx/src/flow/nodes.rs`. Content holds only these nodes; a layer that does not start with a Spawner is an error.

### Light, Mesh and Sound

The CPU plays these three renderers from the same chain. A layer with one may hold only `spawner`, `shape`, `path`, `sizeOverLife`, `colourOverLife`, `spin` and renderers; its ranges take their middle, and it is never born of events.

- **Light** (`strength`): a point light at each particle; its colour is Colour over life's colour × alpha × `strength`, its reach Size over life's size in metres. A flash is a one-particle burst with a short life; a fire's flicker is a sustained light whose Colour over life `opacity` a `curveOverTime` drives.
- **Mesh** (`model`, `index`, `rotation` degrees, `clip`, `speed`, `loop`, `facing` `fixed`|`travel`): a model at each particle, scaled by Size over life, tinted by Colour over life (alpha its opacity), turned by `rotation` and Spin, or along its flight with `facing: travel`; the clip must exist in the model.
- **Sound** (`sound`): a sound event (`sound.<scope>.<name>`, a file under `sounds/` with `category: "effect"`, skill **canopy-sounds**) plays as each particle is born, where it is; a looping sound holds while the particle lives. Volume, pitch, distance and fades live in the sound event.

### Asset references

- A Billboard's or Ribbon's `texture` is an asset id; it draws the folder's first image (`image.<ext>`). Greyscale textures take their colour from Colour over life; transparent sprites need real alpha and edge padding.
- A Mesh's `model` is an asset id and `index` its model: 1 is `geometry.<ext>`, 2 `geometry_2.<ext>`.
- A Sound's `sound` is a sound event id, never a clip.

The loader checks that each texture and model of every enabled layer of every bound effect exists (`Missing published effect …`). Effect rule errors are reported as `<file> · <effect id>/layers/<layer id>: …`; parse errors name the file.

### The spell recipe (D76–D78)

Forgefall (`effects/beetles/forgemaster/forgefall-*.json`) is the reference. Every spell gets the same treatment, scaled to its weight (hero ultimates biggest, unit abilities smaller, passives and auras quietest):
1. **Wind-up** on `accepted` at the caster (already in place for every spell): keep it, sharpen it.
2. **Release or telegraph**: a flash at the caster and, for delayed areas, a stable high-contrast ground footprint (the gameplay edge is the clearest element; darken the ground under big threats).
3. **Travel**: anything that moves trails in world space (a `travel` layer with `space: world`, or an `emit` every so many metres).
4. **Impact**, layered and fast (flash and light 1–2 frames, a body that pops to ~80 % in 3–4 frames then spreads slowly): a ramp-coloured body (Shading `ramp` and `heat`, partly covering with `additive` ≈ 0.6–0.7 so it reads on sand), a ground ring or decal growing by Size over life, debris or drops that land (Bounce), sparkles with Turbulence, and a cool-down into covering smoke or motes.
5. **Linger and status marks**: decals that appear, hold and fade (Colour over life's alpha), status loops that read as the spell's colour on the unit without hiding it.

**One idea per spell** (D78): before any layer, decide what the spell *does* and the one picture that says it (Holy Light: a symbol, a cone and a pulse; Resurrection: an angel and light; a mana drain: motes spiralling out into an orb), and write it in `docs/spell-visuals.md`. Generic pieces (dust, sparks, smoke, debris) only support the idea. A disc or ring is used only where the mechanic is a ring (a pulse, an aura's edge); a pale additive disc on sand is the most common failure, so check every spell for one. Colours that sit near the ground's (sand dust, mid-brown rock) vanish: dust is pale, rocks and clods are dark, and spells darken their ground first (an alpha-blended dark decal under them).

Rules of thumb: every layer earns its place; at the game camera a metre is about 10–13 px, so particles under 0.15 m and strips under 0.3 m vanish; strip and puff textures must be bright with the shape in alpha; Billboard `soft` fades sprites where they meet the scene (decals cut hard); the race palettes stay (ants: violet liquid magic, gold royalty, amber nectar, scent violet-blue; beetles: substance violet-blue, fire orange, steam white). Review each spell at the game camera on its bench (`test-ants`, `test-beetles`, `test-effects`) with `shot --play` casts, `--effect id,age`, `--flight` and `--sequence`, against the before. `python3 tools/effects/review.py <out> [--only <ability id text>]` renders a looping clip of every effect of every ability (with its icon, casters and description) for the spell review page (`tools/effects/review.html`, published beside the clips).

### Visual guidance

- Visual sustain/loop is not a spell lifetime. A finite binding bounds sustained layers to the effect duration; status bindings end with their status. For a finite particle area, stop emission early enough that particle tails finish when the area ends.
- Use fixed (`follow: false`) Beam layers for chain-hop flashes whose source is a previous recipient.
- Keep readable silhouettes and restrained bloom: a small purposeful stack beats noise. Use restrained volume for sustained sounds, especially auras on many units.
- Art should fit the miniature woodland/ant RTS: broad painterly shapes, clear at 32–48 px icons, natural materials.
- **Fire on bright ground** (D76): purely additive warm colours wash out to white on sunlit sand. Darken first (an alpha shadow or scorch under the spell), keep the fire body partly covering (Shading `additive` about 0.6–0.7 while hot), colour a grey puff through a fire `ramp` with `heat` falling, and let it cool into dark covering smoke (`additive` → 0, Colour over life → dark grey, `erosion` rising). Lay out an impact as WC3 does: a 1–2 frame flash and light, a fast pop then a slow spread (Size over life), a ground ring, debris that lands, then lingering smoke or marks. Keep it short; the gameplay footprint (the warning ring, the pool) stays the clearest element.
- **Ranged attacks** (D77): every shot trails something. A unit's `launchEffect` flies the projectile's path: its layers `travel` with the delivery (`arcHeight` equal to the projectile's), the head a Billboard or Mesh following the emitter and the trail in `space: world`. Physical shots leave a faint wake (`effect.weapons.thorn-flight`); magical shots a glowing head, a coloured tail (a Ribbon, Shading `additive` about 0.6) and sparkles; shells fire puffs, smoke and embers. Trail strips and puffs need bright textures (grey values near white, the shape in alpha): additive light on sand vanishes otherwise. Review flights with `shot --flight <id>,<age>,<metres>,<ticks>` and fights on the `test-effects` map.
- **Shared grey textures** (`asset.effects.vfx.*`, `tools/content/vfx_art.py`): `puff` (four cloud puffs, 2 × 2: fire, smoke, dust; alpha graded for erosion), `flame-strip` (flame tongues repeating along a strip: ribbons), `ash` (four flakes, 2 × 2), `chunk` (four debris lumps, 2 × 2), `blast-ring` (a ground shock ring smeared outwards), `mote` (a soft dot with a dense heart: sparkles, drops, glowing heads), `wake` (a soft band repeating along a strip: air wakes), `bolt` (lightning along a strip: beams), `vortex` (four spiral arms around an empty eye: storms and drains, turned by Spin), `shell` (a force shell face on: a bright rim and a bulging hexagon lattice, camera-facing shields and domes). The FX library (`asset.effects.fx.*`, `tools/effects/fx_textures.py`: glows, glints, rings, beams, flames, smoke) is the rest; skill **canopy-effect-design** has the texture vocabulary.

### Budgets

- **Cues**: 256 live cues for ability events (`MAX_CUES`) and 768 more for weapon launches, trails, impacts and building states (`MAX_PLAY_CUES`); further events show nothing.
- **Lights**: 8 effect lights at once (`MAX_LIGHTS`), shared with the looping state effects of buildings and units, which hold at most 5 of them (`AMBIENT_LIGHTS`).
- **Models**: 16 effect model instances at once (`MAX_MODELS`), 80,000 triangles between them (`MAX_MODEL_TRIANGLES`), 10,000 per model (`MAX_TRIANGLES_PER_MODEL`).
- **Particles**: a layer instance holds at most 4096 particles (`canopy_fx::compile::MAX_CAPACITY`); a frame simulates at most 2048 layer steps and makes 2048 draws.
- **Images**: at most 2048 px a side and 8 MB each, 512 px is normal; 128 MB resident on the GPU (`crates/cook/src/effects.rs`).
