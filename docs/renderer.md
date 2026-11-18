# Native renderer

Status: agreed direction, 2026-10-14. Based on a read-only audit of the old game's `src/render/` (in the old repository; summarised in §1). Implementation follows [the plan](plan.md), milestone M3. §7 was decided with Jiri on 2026-10-14: every recommendation accepted (D24).

## Decision in brief

The game moves from TypeScript + Three.js in a Tauri webview to a native Rust engine on **wgpu** (Metal first; Windows/D3D12 kept compiling from day one). The renderer is a **rewrite with its own architecture**, not a port. The current game is the *visual reference*: the target is "looks very close", and lighting is expected to be retuned. Priorities, in order: performance, predictable behaviour across machines, simple tweaking, full control.

The visual direction stays: stylized, readable, classic-RTS forest-floor game ([art direction](reference/game/art.md)).

## 1. What the audit found

The current renderer is about 13.6k dense lines in 144 files. Three.js itself provides relatively little; most features are custom. The problems come from many layered experiments built on top of Three.js internals.

### Cross-cutting problems

1. **Three different tone pipelines.** Outdoor biomes skip tone mapping entirely (`src/render/atmosphere/shaders.ts:297`: `sourceReference` is true whenever a day cycle exists), so HDR clips. Interiors and the selection portrait use ACES at exposure 1.15. A second, legacy grading system (day-cycle LUTs and height fog) is disabled in every biome (`src/content/biomes.ts:37`) but still loaded and compiled. The `0.28` exposure in `src/render/display/display.ts:120` has no effect. This is a likely root of "lighting feels wrong".
2. **Shader surgery on Three.js internals.** Roughly 55 `onBeforeCompile` patches string-replace Three's shader chunks, chained up to 5–8 per material. Fog of war is injected into every material by monkey-patching `shadowMap.render` and reading internal render lists. Programs are pinned by incrementing Three's private `usedTimes`. The look depends on patch order and is hard to reason about.
3. **Emulating another engine's lighting.** The "source"/"reference" material path recreates a different game's FX lighting (cube-map IBL, BRDF LUT, custom GGX, `RE_Direct_Physical` body rewrite) inside Three's PBR. It also drives terrain, grass and water.
4. **Light count changes shaders.** Changing the number of lights recompiles every lit program, which forced fixed pools of 4 effect lights and 4 scenery lights, a separate portrait warm-up, and dummy-mesh warm-up of every material permutation.
5. **Draw calls and CPU work scale per entity.** Health bars, status badges, selection circles, rally flags, command rings and decals each cost at least one draw per instance; circles and grids are re-draped on the CPU every frame. Buildings clone every material per instance and are never batched. Spell particles have one material each and are updated on the CPU.
6. **Duplicated truths.** Terrain colour is computed three times (shader, CPU foliage-tint bake, minimap name-matching palette) and they disagree. The asset contract is split across `asset.json` capabilities, glTF extras and material/asset names (`TC_TeamColor`, wind, grounding and the retired seasons by regex); `capabilities.teamColor` and `capabilities.wind` are validated but never read.
7. **Renderer guesses gameplay.** Hit sparks are inferred from HP decreases (with an O(N²) attacker search), aura pulses from tick rounding, melee trail windows are hard-coded (0.43–0.69).
8. **Expensive full-resolution work.** At native Retina there is no upscaling. The composite reconstructs world position about nine times per pixel. Water does full-screen colour and depth copies, a 64-tap SSR march, caustics regeneration and 60+ fetches per pixel. VSM shadows run two blur passes every frame. Fog changes rescan every cell and re-upload the whole texture (about 16 MB on a 2048 map).
9. **Terrain has no LOD.** One vertex per world unit, about 8.5M triangles on a 2048 map, and the fragment cost scales with the total number of layers on the map rather than the local ones. `terrainDisplace` runs the whole layer loop in the vertex shader and discards it (`src/render/terrain/sourceTerrainShader.ts:135`).
10. **Dead or unreachable code in hot paths.** Scenery LOD runs every frame with no data; imported "source" terrain, occlusion rasters, dew, resin shimmer, vivid foliage, underlays, `ReferenceTerrain`, the legacy effect-layer format (`src/content/effectLayers.ts`) and `Renderer.mountInspectionSubject` have no live producer.

### Good ideas worth carrying over

| Concept | Where today | Native form |
|---|---|---|
| Baked crowd animation (bone matrices in a texture, instanced per unit type) | `characters/bakedCrowd.ts` | Bake offline; per-instance bone palette from a compute pass; one draw per mesh×material |
| Animation phase-locked to sim ticks (contact frames match gameplay) | `characters/attackPhase.ts`, `abilities/castAnimation.ts` | Same pure functions |
| Analytic, seekable effects: playback is a function of `(tick − start, seed)` | `abilities/effectPlayer.ts`, `cueMotion.ts`, `flipbook.ts` | Stateless GPU particles evaluated in the vertex shader |
| Analytic projectile flight from launch/impact ticks | `settlement/projectileEffects.ts` | Effect "delivery" transform driver |
| Water ripples / unit wakes | `water/waterDisturbances.ts`, `waterInteraction.ts` | Dropped: the water is Unreal's Single Layer Water (D182, §4.6) |
| Classic RTS camera framing and clamping | `camera/camera.ts` | Pure `CameraController`, reverse-Z |
| Texel-snapped, view-fitted sun shadow | `sky/sky.ts:112-135` | Same, with PCF |
| Day-cycle palette and canopy light pattern | `sky/`, `atmosphere/canopyLayer.ts` | One lighting environment; canopy as a sun light cookie |
| Masked team colour: luminance-preserving recolour of albedo alpha | `settlement/maskedTeamColor.js` | Same formula, per-instance colour, explicit mask flag |
| Screen-door concealment, scenery cutaway stipple | `characters/concealment.ts`, `visibility/sceneryCutaway.ts` | Shared dither function |
| Multi-floor fog (bridges, decks) and the fog look | `visibility/` | Shared fog function, dirty-rect uploads |
| Terrain concept: height-blended layers, corner-tile terrain atlases, slope-projected cliffs | `terrain/` | Texture-array splat, CPU-resolved tile ids, triplanar cliffs |
| Capsule unit picking with deterministic tie-break | `settlement/unitPicking.ts` | CPU picking service, decoupled from rendering |
| Per-instance budgets and leases for effects | `abilities/` | One global effect budget |

## 2. Goals and non-goals

**Goals**

- One explicit frame graph; every pass has named inputs and outputs.
- One lighting model and one shared shader library. No patching.
- Draw calls do not grow with unit, building, health-bar or particle counts.
- Pipelines do not depend on the number of lights or on the render target.
- All tunables are data, hot-reloadable, with live in-game controls.
- Rendering consumes a declared input contract; it never mutates or infers game state.
- The same renderer later powers the asset workbench and spell preview (natively, or compiled to WASM/WebGPU inside the existing tools).

**Non-goals for v1**

- Physically based metal/roughness, IBL cube maps, screen-space reflections.
- Imported "source" maps and their occlusion/sway/shading paths.
- Volumetric light shafts and depth of field (possible later quality tier).
- Dew, resin shimmer and speech jaw animation.

## 3. Engine layout

The crates are listed in [structure](structure.md). For rendering:

| Crate | Owns |
|---|---|
| `canopy-render` | wgpu device, frame graph, passes, materials, shader library. No game logic, no windowing. |
| `canopy-scene` | `RenderWorld`: flat tables (units, statics, effects, world UI, decals) built from simulation snapshots; interpolation; animation state selection. |
| `canopy-assets` / `canopy-cook` | Runtime asset format and loader / offline cooker (glTF → runtime format, textures → BC7). |
| `canopy-ui` | Game HUD and menus: layout, text, widgets, drawn through `canopy-render`. |
| `game/` | winit window, input, camera control, audio, settings, egui debug overlay. |

The renderer receives a `FrameData` value per frame (camera, lighting environment, render-world tables, overlays) and allocates nothing in the steady state.

## 4. Rendering design

### 4.1 Frame graph (v1)

1. **Upload**: dirty ranges only (instance buffers, fog rects, terrain edits).
2. **Compute**: bone palettes for visible units; scenery/grass culling and indirect-argument compaction.
3. **Shadow**: the sun's two texel-snapped cascades (Unreal's, D182). Separate depth-only vertex streams for skinned and wind-animated meshes.
4. **Opaque forward pass** (HDR, one sample a pixel after a depth prepass): terrain, statics, units, scenery, grass.
5. **Water**: samples one copy of the opaque scene's colour and linear depth.
6. **Transparent and effects**: GPU particles, ribbons, effect meshes, ground decals.
7. **World UI**: one instanced screen-space quad pass for health/mana bars, badges, labels, selection and command rings, rally routes.
8. **Post**: bloom mip chain, then one *fog of war + exposure + tone map + grade* pass, then FXAA and a sharpen.
9. **Game UI**: HUD, minimap and portrait textures, tooltips.
11. **Debug**: egui and debug-draw lines.

Render scale is a setting (with a sharpening upscale) so Retina displays need not render every pixel.

### 4.2 Lighting and colour

One lighting model, Unreal's (D182): see "The lighting model" in §9. Every value it lights with is authored in the map's atmosphere; nothing derives the light from the hour (the map's hour only times its ambience sounds). Point lights live in a buffer with a count; light count never changes pipelines. One tone mapper (AgX) for everything, followed by the atmosphere's grading table.

### 4.3 Shared shader library (WGSL)

`scene_out(color, world_pos)` (frame shade, abyss, world fog), `team_color(albedo, mask, instance_color)`, `wind_offset(...)`, `dither_discard(alpha, frag_coord)`, `cutaway(...)`, `surface_light(...)`, `terrain_height(...)`. Every material includes the library; no material is patched by another system.

### 4.4 Terrain

- Heightfield as an R16/R32F texture; chunked grid, vertex-pulled heights, chunk LOD (CDLOD or geomipmaps, chosen by maximum map size: Q9).
- Normals computed on the GPU or baked when terrain changes.
- Layer weights in RGBA8 weight textures (4 layers each); a per-cell "top 4 layers" index bounds per-pixel cost.
- Corner-tile terrain atlases resolved on the CPU into a per-cell tile-id texture: no corner maths per pixel.
- Cliffs use slope-triplanar projection.
- One GPU bake of terrain albedo after each edit feeds grass/tree ground tint and the minimap: one source of truth.
- Editor grid, brush and navigation overlay become terrain-shader overlay uniforms, not geometry.

### 4.5 Units, buildings and scenery

- **Units:** offline-baked clips (30 Hz, model-space 3×4 matrices in v1). A compute pass blends up to the current and one fading pose into a per-instance palette. One `draw_indexed` per mesh×material plus one depth draw. Instance data comes straight from the render world: transform, palette offset, team colour, dither alpha, flags.
- **Buildings and props:** always instanced per mesh×material; team colour and emissive masks per instance or per material. No material clones. Construction scaffold uses a per-instance clip height; placement ghost is a pipeline variant.
- **Scenery:** POD placement records in persistent GPU buffers sorted by prototype and cell; GPU frustum culling with compacted indirect draws per view. Felled trees use the unit animation path as rigid one-bone skins. A placement may lean (`pitch`, `roll`, the full rotation reaches the instance; blockers and pathing keep the yaw) and carry an albedo tint (`StaticInstance::tint`, 16 bytes per instance), D118.
- **Moving scenery (D118):** a static model with an `idle`/`stand` clip keeps the static path; its vertex shader samples the clip's baked matrices itself (skin and frames in two storage buffers of the static scene, one shared uniform branch per model), at a phase hashed from the instance's position. No CPU work per frame, no compute pass, GPU culling and shadows as for any static model; the cull bounds already hold every baked frame.
- **Grass:** per-chunk instance buffers, one indirect draw per asset, distance density fade, shared wind and ground tint.
- **Map border:** only what the map itself places in its frame; nothing is generated beyond the map's edge (the game has the RTS camera only). Camera far plane and background are explicit renderer settings.

### 4.6 Water

Unreal's Single Layer Water (D182), the only water: a flat surface on the water's level that only reflects, over the scene behind it, refracted by the surface's ripples, dimmed through the water's depth and lit by the sun scattered in it. Shallow and deep are one formula. A water profile (`landscape/water/<id>.json`, its `unreal` block) holds the material's values in metres; the biome names its water and a map may choose another. The old water (stylised shading, swells, caustics, the woodland reflection cube, the mirror, the medium every surface was seen through, shallows sheets, pieces lying on the surface and the unit wakes) is gone.

### 4.7 Fog of war

The simulation sends fog changes with dirty rectangles. The renderer writes only those rects into an R8 state texture (one layer per stacked floor); smoothing happens on the GPU. The final pass lays it over the scene's light (`unreal_fog_of_war`, the atmosphere's `light.fogOfWar`). The minimap samples the same texture.

### 4.8 Effects

A data-driven GPU effect system with six primitives: **particle emitter** (stateless, evaluated from seed and age with curves), **ground decal**, **mesh layer**, **ribbon** (trails, beams and melee trails), **light**, **sound**. Missiles, wavefronts and beams become *delivery drivers* that move layers. The 170 shipped effects (307 layers) use only these building blocks; a converter migrates the current JSON to a v2 format, checked against reference captures. One global budget replaces the three per-player budgets.

As built (`crates/render/src/effects.rs`, `shaders/effects.wgsl`, `crates/scene/src/effects/frame.rs`, D69, D76):
- Particles are stateless: the vertex shader evaluates each from its emitter record (304 bytes), index, seed and age. Curves over life live in curve blocks (3 rows of 32 samples: colour and opacity; size, additivity, erosion and heat; the ramp) loaded once; world-space emitters carry 32 samples of their path (where the emitter was over the births still alive), written each frame, from which each particle finds its birth point and inherited velocity.
- Effects draw in their own pass after the forward pass, into the resolved HDR colour without a depth attachment, reading the resolved linear depth: hidden behind surfaces, soft where they meet them (ground decals cut hard). Every part blends premultiplied (`one, one − src alpha`) with its additivity; buckets keep additive parts first, then covering parts back to front.
- Ribbons: trails and beams (camera-facing segments), melee blade quads, and textured strips grouped by texture. Beams are jittered segments redrawn 15 times a second.
- Rain draws shards (or models) falling onto a disc, a flash and splashes where each lands.
- Effect lights: 8 (`MAX_EFFECT_LIGHTS`), shared with working buildings (D65).
- Scenery effects (D118): looping effects of scenery definitions and placements, played on the render thread (`EffectEvaluator::set_scenery_view`) for the spots inside the camera's frustum (8 m radius), the nearest to the eye first up to `Quality::scenery_effects` (112 on every preset), after every cue so spells keep the part budgets first; each at a phase of its seed. Their light, mesh and sound layers do not play (the scenery's `light` lights it).

### 4.9 World UI and interpolation

- All in-world UI (bars, badges, rings, labels, rally routes, ability aim, placement grid) is one instanced quad/decal pass. Per-instance data: world anchor, pixel offset and size, kind, values, colour, icon layer. The current health-bar fragment logic ports as is.
- Transforms interpolate between the two latest snapshots using the fractional render tick (a fixed one-tick delay) instead of exponential chasing. `render_tick: f64` is the only time input for every system.
- The simulation emits explicit presentation events (hit with source and direction, aura pulse) instead of the renderer inferring them.

## 5. Asset contract and cooker

The runtime never loads glTF or matches names. An offline cook step produces, per asset:

- Mesh streams: quantized positions, octahedral normals, UVs, optional AO/tint, wind pivot data; joints and weights for skins.
- Material sections with a material-model enum and numeric parameters (replaces `referenceEnvironment`, `painted`, `foliage`, `TC_TeamColor` and similar extras).
- Pivot, scale and soil-line offset folded in.
- A merged depth-only stream (positions plus skin).
- Skeleton, clips, animation state table with loop flags and normalized event times, socket tracks.
- Team-colour mask channel and flag; local bounds with animation/wind padding.
- Per-prototype data: blockers, lights, wind.
- BC7 textures, with ownership masks preserved losslessly.

`asset.json` capabilities become the single source of these declarations; glTF extras and name conventions are import-time inputs only. In phase 1 the cook reads the published outputs mirrored into `assets/` from the old repository.

## 6. UI

- **Game HUD and menus:** custom, drawn by `canopy_render` in one batched quad pass. Layout with `taffy`, text shaping with `cosmic-text`, layouts in hot-reloaded data files. The UI reads renderer-neutral presentation models (the old game's `src/presentation/` is the behaviour reference) and issues commands; it holds no gameplay logic. Widgets: command cell/button, icon slot, bar, label/rich text, tooltip, scroll list, text field, slider/checkbox/dropdown.
- **Minimap and portrait:** rendered to textures on the same device and composited by the UI. The portrait uses the world tone mapper.
- **Debug and tuning:** egui. Performance scopes, AI debug, and live lighting/grading/water controls.
- **Editor, Asset Studio, Spell Editor:** stay web/React initially; adopt the native renderer later (Q12).

## 7. Open decisions

Decided 2026-10-14 (D24): every recommendation in **bold** is accepted.

| # | Question | Recommendation |
|---|---|---|
| Q1 | Tone mapper | **One filmic curve (AgX or tuned ACES) for everything, plus per-biome LUT** |
| Q2 | Antialiasing | **FXAA after the tone curve**, one sample a pixel (D182; MSAA 4× until then); TAA only if foliage shimmer requires it |
| Q3 | Shadows | **Single view-fitted map with PCF**; cascades only if close unit cameras need them |
| Q4 | Volumetric shafts, depth of field | **Defer to a later quality tier** |
| Q5 | Imported "source" maps and their shading | **Cut** |
| Q6 | Dew, resin, vivid foliage, speech rigs | **Cut** |
| Q7 | Terrain layer cap | **4 blended layers per cell plus atlas tiles and cliffs** |
| Q8 | Rock displacement | **Normal-mapped only in v1**, real displacement later if missed |
| Q9 | Largest map size and weakest target GPU | Decided: maps up to 1024×1024 (D24), raised to 2048×2048 (D117); weakest GPU base M1 (7-core), Apple Silicon only (D24) |
| Q10 | Seasons and tree colour variants | Decided: no seasons, ever. A biome is the whole configuration; a "winter forest" is just another biome (D24) |
| Q11 | Effect format | **v2 primitives with an automatic converter from v1** |
| Q12 | Workbench and spell preview renderer | Decided: editors stay in the old repository with TS previews until phase 2; the renderer stays WebGPU-compatible so they can embed it then |
| Q13 | Animation clips | **Model-space matrices in v1**; local TRS later for additive/IK |
| Q14 | Portrait | **Live 3D render to texture** |
| Q15 | Interpolation | **Two-snapshot interpolation with a one-tick delay** |
| Q16 | Presentation events from the simulation | **Yes**: hits with direction, aura pulses |

## 8. Delivery plan

Superseded by [the plan](plan.md): the renderer is milestone M3, after the Rust simulation (M2), so there is no snapshot recorder for the old game and no TypeScript bridge. Each step is still measured on the reference machine (base M1) with fixed scenes, and reference screenshots from the old game are captured before work starts.

## 9. Implementation status (M3.5 effects, fog and world UI; M3.4 water and post; M3.3 live world)

What exists, in `crates/render` (`canopy-render`), `crates/scene` (`canopy-scene`), `config/` and `game/`:

- **Device** (`device.rs`): WebGPU default limits; optional WebGPU features `texture-compression-bc` (D26, CPU decode without it) and `timestamp-query` (pass timings, none without it). Nothing native-only.
- **Frame graph** (`graph.rs`): ordered passes with named inputs and outputs, checked when built (no read before write, no dead writes, one output); the renderer records exactly that list, with a tracing span and a GPU timestamp pair per pass. The graph is rebuilt when the world, the biome or the quality settings change: passes exist only when they run (`FrameFeatures`).

  | Pass | Kind | Reads | Writes | When |
  |---|---|---|---|---|
  | `cull` | compute | — | visible statics (camera and sun lists, indirect counts), the grass blades in view (D127) | always |
  | `skin` | compute | — | joint palettes of the visible live models | always |
  | `shadow` | render ×2 | visible statics, palettes | the sun's two cascades (a depth array, the atmosphere's resolution) | always |
  | `forward` | render, HDR, one sample a pixel | visible statics, palettes, shadow map | scene colour and linear depth, depth (after the occlusion prepass when the atmosphere has ambient occlusion) | always |
  | `bloom` | render ×4 | scene colour | four bloom levels (½ the scene's size and down by halves) | atmosphere bloom strength > 0 and the setting on |
  | `post` | render | everything above | output (surface or capture) | always |
  | `ui` | render | output | output (through a non-sRGB view) | always (draws when the game submitted a HUD frame; `ui::UiLayer`, D36) |

  Colour, depth and linear depth are ordinary targets at the scene's size, one sample a pixel (D182; the anti-aliasing is FXAA after the tone curve). A depth prepass only for the opaque sections of canopy scenery the cutaway or the RTS ceiling may cut this frame (see Statics). **Linear depth** is a second colour target of the forward pass (`targets::LINEAR_DEPTH_FORMAT`, RG16F holding the view depth rounded to 11 significant bits and the remainder). Every pipeline drawn in the forward pass declares `targets::forward_targets(blend, writes_depth)` and opaque shaders return `scene_out(colour, world)` (`frame.wgsl`); transparent ones mask the depth target. Cut-outs are alpha-tested against their material's cutoff (or Unreal's dithered opacity mask, `mask_coverage`). The water writes its surface, so post effects stop at the water.
- **Shared WGSL library** (`shaders/lib/`, `shader.rs`): `frame` (group 0: frame uniform, shadow cascades, samplers, point lights, `SceneOut`), `lighting` (`surface_light`), `material` (group 1: cooked materials and `shade_material`, shared by statics and live models; `material.rs` builds the bind groups and caches textures), `team`, `wind`, `dither`, `packing`, `color` (sRGB and the AgX tone curve), `view` (post passes: view uniform, linear depth, surface reconstruction, full-screen vertex). A shader is library modules followed by its own source; every shader is validated by naga in the tests.
- **One lighting model** (`lighting.wgsl`, `surface_light`; see "The lighting model" below). Painted materials drop specular; foliage wraps light (`backside`). Point lights come from a buffer with a count; light count never changes pipelines. The buffer holds 256 lights and a light grid over the ground (`frame::light_buffer_contents`, at most 64×64 cells over the lights' reach, a 256-bit mask per cell of the lights whose range reaches it): a surface sums only its cell's lights, in their order, so the sum is the same as over all of them. **Scenery lights** (D118, `scenery_lights.rs`): the world holds every light its scenery gives (`MapLight`, hundreds per map are normal); each frame the renderer keeps those whose range sphere touches the camera's frustum, the nearest to the camera's focus first up to `Quality::scenery_lights` (236 = 256 − 8 effect − 12 mark lights on every preset, twice the densest view of Warcraft III's Forsaken mine), in map order, then the marks' and the effects'. Scenery lights light as Warcraft III's by default (D121, `color.w` 2, `warcraft_light`: `intensity · colour · (1 − d / range) · N·L` in display values, the Warcraft lights on a surface summed and clamped at its own colour), or fade linearly in light (`linear`, `color.w` 1); spells', effects' and marks' take the windowed inverse square. Flickering lights waver on the CPU from the render time and the placement's seed (presentation only); when only colours change, only the list is uploaded, and the grid is rebuilt when the set changes. Scenery lights cast no shadow.
- **Final pass** (`post.rs`, `post.wgsl`, `finish.wgsl`): upscale from the render scale (bilinear with a light unsharp mask; one texel at native scale), the fog of war on the scene's light, bloom (levels weighted 0.2/0.3/0.5; none unless the atmosphere sets `bloom`), then the exposure, the natural vignette, the AgX tone curve, display encoding and the grading table (32³, baked on the CPU from the atmosphere's `lut`, the identity without one); with the atmosphere's `finish`, FXAA and a luma sharpen after it (see "The lighting model" below).
- **Bloom** (`post.rs`, `bloom.wgsl`): a soft-threshold prefilter at half the scene's size, then down by halves (each level a proper 2× step of the one before), three 3×3 tents read back in the final pass.
- **World fog** (D118, `world_fog.rs`, `world_fog` in `frame.wgsl`): an atmosphere's (or a map's) distance fog (linear, exponential, exponential squared) and height fog (density integrated exactly along the view ray, full below `top`, exponential above), applied per surface in the forward pass: `scene_out` mixes opaque and straight-alpha colour to it (in display values by default, as Warcraft III; `blend: linear` mixes in light, D121), `scene_out_premultiplied` and the effects keep premultiplied colour (additive light only dims), what lies under water is seen through it before the fog, and the clear colour takes the fog at its farthest. The fog of war goes over it; the minimap bake and the portrait pass none. Its colours are as authored, whatever the hour. Off, the uniform's style and height share are 0 and every shader takes the same arithmetic as before. `abyss_color()` is the colour below the ground for voids. A map's look is composed by `look.rs` from its biome and atmosphere (D118).
- **Quality** (`quality.rs`, `Renderer::set_quality`): render scale 0.5–1 (the scene renders at the scaled size; the final passes upsample it), upscale sharpening, bloom on/off, levels of detail, grass. `canopy` and `canopy shot` take `--render-scale`, `--no-bloom`, `--preset`, `--lod-pixels`. The shadow cascades take the atmosphere's resolution on High and Ultra, at most 2048 on Medium and 1024 on Low (`shadow_cap`, D184).
- **Terrain** (`terrain/`): one vertex per unit over map and halo, 32-cell chunks with 4 geometric mip levels chosen by projected height error (≤ 1 px), heights pulled from a texture, edges stitched to coarser neighbours in the vertex shader (no cracks), frustum-culled on the CPU (≤ 1089 chunks on a 1024 map); one draw per level. Layers (old `authoredTerrain`): six built-in biome layers, the map's atlas grounds (corner tiles per texture cell, full-tile variants) and biplanar cliffs; each one-unit cell lists at most 4 layers starting from the lowest that covers it completely (Q7). Masks, atlas codes and layer lists are computed once at load (`canopy-scene` + `terrain::select_layers`). Tile textures are 2D arrays of the packed runtime tiles. Bridge decks need nothing special: terrain under them renders as everywhere (the deck is a model).
- **Water** (`water/`, `water.wgsl`; D182):
  - *Data*: the terrain's bed and water heights per vertex and the water's material (`WaterDesc`, `UnrealWater`): the map's chosen water profile (`landscape.environment.water`), else its biome's. The map file's per-cell `waterFlow` and `waterProfiles` are kept in the format but not drawn.
  - *Mesh*: the cells the old water drew (centre or a corner within 0.15 of the water) and that have the water's level at every corner, as one u32 index list over the terrain's vertex grid, split in 32-cell chunks culled on the CPU and merged into contiguous draws. The surface lies flat on the water's plane (`water/medium.rs`: the level reaches three vertices in under banks and walls), never down to a dry vertex's own water height, which drew sloping glass sheets in cell steps along banks and under walls (D126). The vertex stage pulls the levels (R32F) and nothing moves them.
  - *Drawing*: the forward pass ends after the opaque surfaces, the scene and its linear depth are copied (`Targets::scene_copy`, `linear_copy`), and a second pass draws the water (its own colour and depth) and then what is blended (`draw_after_water`). `--without water` (D121's audit) leaves it out, in one forward pass, to measure what it costs.
  - *Look* (`water.wgsl`): see the lighting model below.
- **Weather** (`motes.rs`, `motes.wgsl`): a map's snow, rain and fireflies (`Environment::with_weather`), generated on the GPU from the instance index in fields that follow the camera and wrap around it. Nothing is drawn beyond the map's edge but the background colour.
- **Statics** (`statics.rs`): every scenery stamp and every tree of the map in one instance buffer (the live scene hides struck and gone trees with a 16-byte write each, `set_hidden`); a compute pass culls them against the camera and the sun and builds per-model visible lists and indirect counts; one indirect draw per model section (+ depth-stream and alpha-tested shadow draws). Opaque sections draw without a discard, so the GPU shades only visible surfaces; a canopy instance the cutaway or the RTS ceiling may cut this frame draws a depth prepass carrying those discards first (`vs_prepass`/`fs_prepass_cut`), then shades with depth equal (`vs_lit`/`fs_lit`, invariant positions). The culling pass decides per instance and puts those in a third list of their model: it reaches the RTS ceiling, or a unit stands more than the cutaway's 0.4 m behind its nearest point in a block of the cutaway mask its screen rectangle reads (`CutawayMask::block_depths`, 8×8-texel blocks of the farthest covering unit's depth). The CPU keeps the instances bucketed into 32 m ground cells (`ModelCells`): a model none of whose cells touches the camera's or the sun's frustum records no draws at all instead of empty indirect ones. The sun's list keeps only casters whose shadow can reach the camera's view (`shadow::CasterCull`: the bounding sphere, grown by every offset a shadow read takes, swept away from the sun to the map's far plane or below the lowest ground, against the camera's side and near planes); depth-only shadow draws have no fragment stage unless a giant reaches the atmosphere's shadow ceiling (`light.shadowCeiling`, D64). Live models cull their casters the same way, and opaque sections of fully opaque live instances draw without the screen-door discard. Without `indirect-first-instance` each list is reached through a dynamic storage offset. Foliage is alpha-tested (or dithered, Unreal's opacity mask) and sways (old "source" trunk sway + leaf flutter, same in the shadow pass). Team colour is the old masked formula; owner colours come from `config/players.json`. Data-driven deposit glow (`config/glow.json`). Static poses only.
- **Live models** (`actors.rs`, `shaders/actors.wgsl`, `shaders/skin.wgsl`; D35): units, buildings, deposits, items, construction scaffolds, carried goods, corpses, felled trees, missiles and shells. The caller hands over posed instances (model, affine transform, owner colour, opacity, up to three clip poses); each frame they are culled on the CPU against the camera and the sun, sorted by model with the camera-visible ones first, and uploaded with one skinning job each; the `skin` pass blends each instance's joint palette from the baked 30 Hz model-space clips (two frames per pose, three poses); one instanced draw per model section (one depth-stream draw and the alpha-tested sections for shadows) reads its contiguous range. Rigid models skin with one identity joint. Draw calls follow the models in view, never the instance count. Models load when first listed (the scene preloads the match's rosters).
- **Live scene** (`canopy-scene`: `live.rs`, `animation.rs`, `interpolate.rs`, `models.rs`; D35): every simulation tick the presenter turns the view into posed models on the simulation thread, with the old game's animation state choice and clocks advanced per tick; the render thread interpolates the two presentations around its clock, one tick behind the simulation (Q15).
- **Camera** (`camera.rs`): the old play camera as a pure controller (see "Reference captures"); `game/` adds input: arrow keys and edge scrolling in screen widths a second (1.5 by default, so the same on screen at any zoom; keyboard and edge speeds are separate settings, 25–300%, D173), wheel and PageUp/PageDown zoom with the old momentum, middle-drag grab pan; as a spectator also Q/E to turn and zoom out to 6×.
- **Configuration** (`config/`, D30): `players.json`, `glow.json`. A map's look is its biome (`base/landscape/biomes/<id>.json`: ground layers, water, ground cover, blocks, grass, details, ambience) under an atmosphere (`base/landscape/atmospheres/<name>.json`: the light, bloom, fog and weather), composed by `look.rs` (D118).

### Performance (M3.4)

Measured on the development machine (M4 Max, 40-core GPU; no base M1 was available) with `canopy shot --frames 120`: the median submit-to-idle time of a frame, best of three runs, before this step and after it, on three views (echo-isles player start 117.5,225.5 zoom 1; echo-isles shallow channels 200,360 zoom 1; turtle-rock west edge 20,320 zoom 1.25 over deep water). Submit-to-idle includes about 1 ms of fixed CPU and synchronisation cost; per-pass GPU timestamps on Apple GPUs attribute work to neighbouring passes (the final pass always reads 0 ms), so they are only indicative.

| Setting | Before | After |
|---|---|---|
| 1920×1080 | 1.80–1.92 ms | 1.96–2.07 ms |
| 2560×1600 | 2.42–2.51 ms | 2.78–3.18 ms |
| 2560×1600, render scale 0.75 | — | 2.25–2.36 ms |
| 2560×1600, deep forest, render scale 0.75 | — | 2.64–2.89 ms |

What it costs: the old water (before D182) with its two draws, ripple field and caustics about 0.1–0.2 ms in a view that is 60 % water (the full old shading cost 0.75 ms until shore foam was evaluated only where it can show and the water took one shadow tap); the forest nothing at play pitch (CPU-culled); the linear depth target nothing measurable. Bloom and medium haze add about 0.4 ms, low haze 0.25 ms. Scaled to the base M1 (about 7× less GPU throughput and 8× less bandwidth), the vibrant forest's additions are roughly 1–2 ms at 1080p and 3–5 ms at 2560×1600 native; at render scale 0.75 a Retina frame costs less than before this step. Budget recommendation (D34): render scale 1 at 1080p, 0.75 on Retina panels, haze low.

### Effects, fog of war, world UI, minimap and portrait (M3.5, D40)

- **Effect conversion** (`canopy-cook`, `effects.rs`; Q11): the cooker reads the base package's effects (`base/effects/`) unchanged and writes `@effects` (`canopy_assets::EffectTable`): every enabled layer becomes a runtime primitive — *particle* (camera-facing sprites, or soft spheres when untextured), *decal* (quads on the ground: textured `orientation: ground` layers, untextured rings and glows), *mesh* (mesh layers and model missiles), *light*, *sound* — with a *motion* (billboard, burst, streaks, emitter, ring, glow, pillar, missile, wavefront, model, light, sound) and a *ribbon* when it leaves a trail. Ticks become seconds, colours linear RGB, degrees radians, texture and model references pack entry names. The old `EFFECT_IMAGE_LIMITS` are checked at cook time (2048 px a side, 8 MB a file, 64 MB resident); model triangles (`EFFECT_MODEL_LIMITS`) at run time. `rain` and `beam` (no shipped effect uses them) are converted but not drawn (cook warning).
- **Cues** (`canopy-scene`, `effects/mod.rs`, simulation thread, part of the presenter): recipes bind the table to each ability's presentation; every tick the director plays the view's new ability events, follows statuses (aura pulses every 200 ticks), deliveries in flight (with their trail history), returning heroes and landed shells (impact effects), and keeps each cue's root on its anchor (`follow`), socket (attachments) or the weapon missile carrying its cast. The presenter adds construction dust (three puffs per interval while work advances in sight, old seeds), hit sparks on confirmed health loss (8 sparks over 12 ticks, direction from the swinging attacker), dust along the swing on melee blows that take health, fires on damaged buildings in sight (D46, `damage.rs`) and blade ribbons (the `socket_blade_base`/`socket_blade_tip` sockets through phase 0.43–0.69 of a swing, four samples per tick). Timing is the old player's exactly: start delays, durations (`durationFrom: delivery`), finite ends of sustained or looping layers, loops, status lifetimes, `cancelled`, lifetimes plus particle life. Budgets: 256 cues, 4 lights, 16 effect models and 80,000 of their triangles, 10,000 per model.
- **Evaluation** (`effects/frame.rs`, render thread): the cues of the two presentations around the render time are blended (positions) and evaluated at that exact time — the old envelope, cue motion pulses, ring growth, pillar taper, emitter emission count — into compact `Emitter` records (224 bytes); effect models become live models with a tint (`ActorInstance::tint`: alpha below 1 blends over the scene and casts no shadow), lights join the frame's point lights after the map's own.
- **GPU** (`canopy-render`, `effects.rs`, `shaders/effects.wgsl`): each part's position, size, rotation, colour and alpha are computed in the vertex shader from its emitter, index and the old player's seeded `noise` (the same integer hash, so a cast looks the same every time): burst spirals, streak columns, emitter cones with drag and downward gravity (particles may stretch into streaks along their velocity), rain (shards falling onto a disc, each landing in a flash and splash fragments; model rain draws the model per drop as an effect model), flipbooks, hit sparks, travelling sprites (elongated heads follow their flight), and the damage effects (D46: flame licks with noise-torn edges and a base glow, light smoke wisps and hit dust, all with procedural masks; flames drawn last; the nearest 28 fire spots and 64 dust bursts within 2,048 parts after the cues); the fragment applies the shape (texture, soft sphere drawn as its two faces, fresnel missile, ring band, glow falloff, pillar fade), a layer's white-hot `core` and the fog. Untextured rings and glows lie flat unless authored facing the camera. Parts are grouped by geometry (quads, the 24-sided pillar), blend (additive, normal; normal ones back to front by emitter) and texture: one instanced draw per group, plus one for every ribbon. Budgets: 2,048 emitters, 16,384 parts, 4,096 ribbon quads, fixed buffers.
- **Fog of war** (`fog.rs`, `canopy-scene` `fog.rs`): the presentation carries the viewer's `FogView`; the render thread follows it by revision (`changes_since`), folds bridge decks into the ground cell under them, and the renderer keeps the old raster (in sight 255, explored 90, unexplored 0, 5×5 box filter) incrementally: only the rectangle around changed cells is filtered and uploaded into an R8 texture sampled bilinearly. Every forward surface goes through it in `scene_out` (old look: `mix(grey·(0.82, 0.91, 1), colour, smoothstep(0.25, 0.85, light))·light`, black outside the map), so terrain, water, scenery, units, remembered structures and effects all darken alike. Since D182 the final pass draws it instead (`unreal_fog_of_war`, the atmosphere's `light.fogOfWar`; none without one). Observers have none (a white texel; the function returns the colour).
- **World UI** (`world_ui.rs`, `shaders/world_ui.wgsl`, `canopy-scene` `world_ui.rs`): the presentation lists every unit and building's facts (`Body`: health, mana, radius, pick height, rally, workforce, item badges, progress, cast, footprint); the game fills a plain `WorldUiInput` (selected and hovered ids, health-bar mode, order markers, placement, viewer, DPI) — in play from `play::WorldUi`. One shader, two draws: *ground* triangles inside the forward pass, depth-tested (selection rings draped on the walking surface with the old radial profile per pixel, rally routes, the rally ring, the placement grid and entrance), and the *overlay* in pixels after the final pass and before the HUD (the old vital bar shader with 100-HP separators, mana, item badges, the mine's "Workers n/m" label in the bundled HUD font rasterised once with cosmic-text, rally flags, order markers, optional progress and cast bars). Draw calls do not depend on how much is shown. Buildings' contact shadows are draped once and kept while the building and the ground stay (`WorldUiInput::ground_revision`), culled to the view and passed as the frame's `under` list, shared, which the renderer uploads only when it changes (D104).
- **Minimap** (`minimap.rs`): its background is the world rendered once straight down with an orthographic camera when the match starts (no post effects, fog, vignette or shadows); each frame a composite darkens it by the fog (old overlay: explored 65 %, unexplored black) and draws markers (units 2 px, buildings at their footprint, player colours lifted ×1.4, deposits yellow, remembered at half strength) and the camera's ground quad. 256² sRGB, premultiplied.
- **Portrait** (`portrait.rs`): the selected unit's live model (the same buffers, skinning and materials, its idle clip playing) rendered alone into a 256² HDR target with the old portrait's framing (orthographic, front and a little above, turned −0.32 rad), lit by the one lighting model under a fixed portrait light (a warm 10-lux sun from the upper left front, a cool sky over a warm ground), then toned as the world is (its exposure and the AgX tone curve) into sRGB with premultiplied alpha.
- **Frame graph**: `cull`, `skin`, `shadow`, `forward` (… water, world UI ground), `effects`, [`bloom`], `post`, `world_ui`, [`minimap`, `portrait`], `ui`.
- **Measured** (M4 Max, 1080p, `--frames 120`, median submit-to-idle): an open echo-isles view at zoom 0.6, 1.49–1.55 ms without effects and 1.81–1.85 ms with Holy Light, Crownfall and Faultline's impact filling the middle (149 parts, 2 lights, 6 draws); twelve Crownfall impacts at zoom 1.25 (72 emitters, 1,260 parts, 4 lights, 5 draws) 2.19–2.23 ms against 2.08–2.11 ms; the 8 × 50 crowd battle with 256 cues 2.27 ms. CPU on the render thread (interpolation, effect evaluation, world UI): 0.05–0.1 ms a frame, 0.5 ms with all 450 units of the crowd selected. Scaled to the base M1 (about 7× less GPU) effects-heavy views add 1–2 ms; within budget.

### Performance and presets (D42)

`just bench-render` measures fixed scenes at 1920×1080 and 2560×1600 (wall time from recording to idle, and every pass alone in its own submit minus the submit floor; the fastest fifth of 60 frames) and writes a table to `target/bench-render/latest`; `--preset`, `--scenes` and `--label` select and name runs. Its *Live CPU* column is the shot's live-scene cost (`LiveScene::show` and `draw_world_ui` on the shown pair, `CANOPY_SHOT_LIVE_LOOPS` times, 20 by default). `menu` reports paced frames (their GPU share includes the GPU's wake-up between frames, about 0.45 ms on the M4 Max) and the UI pass back to back minus the floor. `--scenes match` (not a default) plays a skirmish on the first battlefield through the real game headless and reports the main thread's CPU per frame and, built with `--features count-allocs`, its heap allocations per frame (D104; most of what remains is wgpu's own per-submit bookkeeping). Live models draw cooked levels of detail chosen by on-screen error (`Quality::lod_pixels`), or an asset's hand-made levels (D118, Kits: by their measured error, or by the share of the view's height they cover, scaled by the same setting); a world's model textures live in one `TextureTable` keyed by pack blob, so statics and live models hold one copy of each texture however many entries and materials share it; the shadow taps rotate a fixed Vogel disk once per pixel and are skipped on surfaces facing away from the sun. Presets (`Preset`, Low/Medium/High/Ultra) set render scale budget, contact shading, bloom, haze, LOD error and shadow map size; the adapter picks one on first run (base Apple chips Medium).

M4 Max, frame ms (GPU ms):

| Scene | High 1080p | High 2560×1600 | Medium 1080p | Medium 2560×1600 |
|---|---|---|---|---|
| player base (echo-isles, zoom 1) | 2.08 (1.74) | 2.87 (2.56) | 1.43 (1.17) | 1.51 (1.26) |
| spectator (zoom 3) | 3.47 (3.07) | 4.81 (4.36) | 2.60 (2.26) | 2.67 (2.33) |
| 8 × 50 crowd battle, 256 cues | 3.03 (2.59) | 4.13 (3.64) | 2.00 (1.62) | 2.19 (1.80) |
| deep water | 1.80 (1.56) | 2.95 (2.69) | 1.43 (1.19) | 1.50 (1.27) |
| deep forest (bloom, and the old haze) | 2.34 (2.04) | 3.38 (3.07) | 1.69 (1.40) | 1.87 (1.55) |

A base M1 has about a seventh of this GPU: Medium's worst view (spectator) lands near 16 ms, player views near 10 ms. The spectator view is vertex-bound (about 1 M forward and 1 M shadow triangles). Unmeasured on a base M1.

### GPU frame cost on the campaign forests (2026-10-25)

`just bench-render` also covers the campaign's Underleaf forests: `forest-road` (The Glass Road at 200,200 zoom 1), `forest-road-east` (its densest giant scenery, 330,150 zoom 1) and `forest-hollow` (The Hollow Brood at 200,200 zoom 1). They carry about 1,700 static instances, 100 forward draws, the forest's 88 trunks and 34k leaves, water, haze and bloom.

M4 Max, 1920×1080, frame ms from recording to idle (`just bench-render`, the fastest of three interleaved runs), before and after the same-picture work of D103:

| Scene | High before | High after | Medium before | Medium after |
|---|---|---|---|---|
| default | 2.68 | 2.26 | 1.89 | 1.76 |
| spectator | 3.69 | 3.26 | 2.91 | 2.68 |
| crowd | 4.06 | 3.65 | 3.03 | 2.60 |
| forest-road | 4.34 | 2.65 | 3.35 | 2.05 |
| forest-road-east | 5.78 | 2.99 | 4.36 | 2.51 |
| forest-hollow | 5.19 | 3.47 | 3.95 | 2.60–2.90 |

Where it went: on the forests the forward pass halves (opaque scenery shaded only where visible, point lights summed only where they reach) and the shadow pass loses 30–60 % of its triangles (casters that cannot shade the view). Every capture matches the build before at float-noise level (at most 0.004 % of pixels differ by more than 2/255). What is left on the forests is mostly geometry: the Tripo giants draw their full 9,000-triangle meshes everywhere (their cooked levels of detail serve live models only), about 1.2 M triangles in view and 2 M in the sun's map on The Hollow Brood. Targets on this machine: forest views ≤ 2.4 ms Medium (about 60 FPS on a base M1) and ≤ 3.0 ms High, the default view ≤ 1.8 ms, the crowd ≤ 3.0 ms.

The second same-picture pass (D103, after the CPU frame pass of D104):

M4 Max, 1920×1080, frame ms from recording to idle, the fastest of five interleaved runs of each build:

| Scene | High before | High after | Medium before | Medium after |
|---|---|---|---|---|
| default | 2.02 | 1.96 | 1.48 | 1.42 |
| spectator | 3.07 | 3.03 | 2.46 | 2.39 |
| crowd | 3.40 | 3.28 | 2.35 | 2.23 |
| forest-road | 2.51 | 2.37 | 1.90 | 1.75 |
| forest-road-east | 2.89 | 2.81 | 2.20 | 2.06 |
| forest-hollow | 3.37 | 3.18 | 2.63 | 2.44 |

What it changed: the canopy prepass now covers only the instances a unit stands behind (on The Hollow Brood about every giant took it before, since a unit is always on screen); models with nothing in a view record no draws (The Hollow Brood 236 → 177 draws, The Glass Road 222 → 159), which saves the GPU about 1.5 µs per empty indirect draw and the CPU its encoding; frame buffer writes go through a reused staging belt (`upload.rs`, `Uploads`) instead of a staging buffer each; skinning shares the culling's compute pass and the empty ripple and UI passes are no longer begun outside timed frames.

Captures against the build before: crowd identical, default 1–2 pixels off by 1/255, the forests and the spectator view at most 0.0024 % of pixels off by more than 2/255 (canopy instances that left the prepass, edge pixels). Still above the targets: The Hollow Brood (High 3.18, Medium 2.44), the crowd at High (3.28) and the default view's GPU share (about 1.65 ms); what would close them changes the picture (Jiri's call): levels of detail for scenery (the giants' cooked LODs), fewer PCF taps (8 → 4 saves about 0.2 ms on the crowd), or back-face culling of closed casters.

Where a frame goes now, from Metal System Trace (`xctrace record --template 'Metal System Trace' --all-processes` while a shot benchmarks; per-encoder GPU time): on The Hollow Brood the forward pass is about 0.4 ms of vertex and 1.2 ms of fragment work, the shadow pass 0.25 + 0.25 ms, the final pass 0.24, the haze march 0.18. Fragment work dominates everywhere, and within it the sun's 8-tap PCF: without the taps the crowd's forward pass is 0.55 ms shorter, the forests' and the default view's 0.4 ms; each tap costs about 0.05 ms on the crowd. Measured and ruled out (no gain or not the same picture): skipping the PCF on 8×8-texel tiles whose depth range proves the result (the receiver's own surface spans each tile's range, so almost no tile decides), reordering opaque and discarding draws, dropping the linear-depth target, fewer varyings, cheaper skinning, vertex-cache reordering (the Tripo meshes are already near optimal, ACMR 0.71), oriented-box culling (1–2 % fewer triangles), and culling back faces of closed meshes in the shadow pass (half the forests' shadow fragment time, but 0.1 % of pixels shift along self-shadowed edges). On the CPU, `CommandEncoder::finish` (wgpu's encoding into Metal) is most of a frame's recording: render-pass begins about a fifth, bind groups and indirect draws a sixth each, wgpu's indirect validation 6 %.

The third same-picture pass (2026-11-07, after effect graphs and ragdolls): a block map's cliff meshes (dressing: every cliff, rock and stone of the map, about 900,000 triangles on test-match, never counted by the benchmark before) went into the sun's map whole every frame; their index lists are now cut at load into runs of consecutive neighbouring triangles (at most 16 m across, 1,024 triangles), and the shadow pass draws only the runs inside the sun's frustum whose shadow can reach the view (`CasterCull`). The camera's view still draws each mesh whole in one call: leaving runs out (or splitting the draw) changes up to 0.2 % of pixels where rocks meet on Apple GPUs even with the triangles in order, and collapsing them in place (degenerate triangles) keeps the picture but saves nothing. The world UI overlay draws inside the final pass (same view), so the output is no longer loaded and stored again for it (33 MB a frame at 2560×1600; the M1's Medium preset renders the final pass, overlay and HUD at the display's size). Measured and dropped: evaluating effect parts once in a compute pass instead of in each vertex (the effects pass's vertex time is mostly tiling of overlapping quads: −0.017 ms vertex, +0.011 ms compute on the crowd).

### Building foundations (D44)

Buildings stand at their centre's ground height; `terrain/foundations.rs` keeps them from floating. The game passes the presentation's footprints each frame (`canopy_scene::live::foundations` → `Renderer::set_foundations`; an equal list costs a comparison). The terrain owns the drawing: a pad (rounded corners) and a mound per footprint, vertex-pulled from the height texture (`vs_foundation`, 80 spokes × 8 bands + the pad's fan = 4,080 vertices), smoothstep-profiled into the ground with normals turning into the terrain's at the toe, and shaded by `ground_at` — the terrain's own layer composite at that place, nothing added — in one instanced forward draw and one shadow draw for the footprints in view (CPU-culled). Buried where the ground is level or higher. The world UI drapes its ground marks over mounds through `canopy_scene::live::FoundationGround` (the mound height on the CPU, `Foundation::surface`). `canopy shot` prints the count.

### Grass (D127)

A map's grass (`terrain/grass-cover.grid`, the biome's `grass` kinds) is part of the terrain (`terrain/grass.rs`). At load the terrain bakes its own layer composite from above into a ground-colour texture (`fs_bake` in `terrain.wgsl`, at most 4 texels a metre and 4096² — the roots' colour, one source of truth with the ground) and uploads the grass's cells (kind and a flat flag for wall tops), its share per vertex (`fade`: full inside, smooth over 1.5 m in and 2.5 m out of a painted area) and the ground it stands on (the heights before the walls sink). Each frame `GrassGpu::prepare` lists the 8 × 8-cell patches holding grass in the camera's frustum and reach; in the `cull` compute pass `grass_cull.wgsl` places one workgroup per patch, one thread per cell: tufts at hashed places (1–8 blades fanning from one root by the kind's `clump`), kept by the share, the kind (read a little away, through two noise wanders and a jitter) and soft density patches, thinned with distance by pixels per metre (last candidates first), culled per blade, appended with their root colour to a list of at most 2²⁰ blades (32 bytes each); a one-thread dispatch clamps the indirect count. The forward pass draws them right after the terrain in one `draw_indirect` of seven-vertex strips (`grass.wgsl`): curved by lean and wind (gusts rolling across the field, a flutter per blade), tapering, at least 0.7 px wide, lit with the ground's model and its normal mostly the ground's, taking the sun's PCF shadow. No alpha, no shadow casting. `canopy shot` reports the patches in view (`FrameReport::grass_patches`).

### The lighting model (D182)

The one shading model for every surface, as Unreal 4.26 lights a scene, fed the values a map's atmosphere gives it, every pass rebuilt from Unreal's own formulas and checked against reference frames value for value. There is no other: no daylight palettes or hour-driven light (the map's hour only times its ambience), no canopy, canyon or frost shading, no unit light, no contact shading, volumetric haze or old grade curve, no multisampling. Every value is authored; only the sky light's harmonics are derived (from its upper colour over its lower) when the atmosphere gives none.

**The atmosphere's `light`** (`content::atmosphere::Light`, `environment::Light`, resolved into `environment::Lighting`):
- `sunDirection` (a unit vector towards the sun), `sunColor` (linear, the light's colour times its temperature's), `sunIntensity` (lux); `skyColor`, `skyIntensity`, `lowerColor` (the sky light's lower hemisphere), `skySh` (the sky as 9 harmonics, optional); `exposure` (scene light times this before the tone curve: Unreal's manual exposure formula).
- `reflectionAverage`: reflections scale by a surface's indirect light over this (Unreal's normalisation).
- `ambientOcclusion`: Unreal's screen-space occlusion (`intensity`, `radius` in 400ths of the depth, `power`, `bias`, `fadeDistance`, `fadeRadius`, `mipBlend`, `mipScale`, `mipThreshold`, `quality` 0–100).
- `dynamicShadowDistance` (metres, 140 when absent): live shadows inside it, baked ones beyond, the fade over the last tenth squared.
- `shadowCascades` (`resolution`, `exponent`, `transition`; 2048, 3 and 0.1 when absent): the sun's live shadow as two cascades, its only shadow.
- `fogOfWar` (`color`, `ring`, `noiseTile`, `strengthMultiplier`, `strengthSum`): how ground out of sight is drawn (as in sight without it).
- `finish` (`sharpenIntensity`, `sharpenClamp`, `sharpenRelaxation`, `sharpenDepthThreshold`): the passes after the tone curve (none without it).
- `shadowCeiling` (metres over a giant's base above which it casts no shadow, D64; 30 when absent), `vignette` (Unreal's natural vignette, 0–1), `lut` (a 16³ grading table on the tone curve's display output; the identity without it).

Beside `light` an atmosphere holds `bloom` (added before the exposure), the world `fog` and a default `weather` (snow, rain or fireflies: motes only, never a change of light).

**Lighting** (`lighting.wgsl`, `surface_light`): Lambert over π and GGX (Smith joint, Schlick) for the sun; the sky light's harmonics for diffuse (bent normal and occlusion from baked data where a surface has it) and split-sum reflections scaled by `reflectionAverage`; foliage's subsurface light from the sun and from the sky behind; a surface's baked light from Unreal's high-quality lightmaps (log luminance with its residual, colour, the directional terms on the shading normal) and its stationary shadow (`stationary_shadow`: the live map within the dynamic shadow distance, the baked shadow beyond). Point lights from the light grid (scenery, spells, effects, marks).

**Live shadows** (`shadow.rs cascades`, `lighting.wgsl cascade_shadow`): Unreal's directional cascades by its rules: two cascades, the split at 1 / (1 + exponent) of the distance, each a square map round the sphere of its slice of the view, snapped to whole texels, with a four-texel border; the shadow map is a two-layer array, a render pass a layer, the same casters into both. The read is Unreal's projection pass at shadow quality 3 (a 3 × 3 texel box over 4 × 4 texels; the light takes its square): nine filtered comparisons a texel apart give the same weights. The near cascade gives way to the far by a dither.

**Ambient occlusion** (`occlusion.rs`, `occlusion.wgsl`): a prepass of everything opaque the forward pass shades (the landscape or the blocks' terrain with its cliff kit's rock, the dressing's cliffs, placed models, units and buildings: their shading normal and view depth, as Unreal's normal buffer holds them), then Unreal's passes as compute: setup (farthest depth and normals at half resolution), the levels by quality (above 70: quarter, half and full with six directions; otherwise half with six and full with three), each its horizon samples against the normal, bilateral upsampling, fade, power and intensity. The result goes into the frame's volume buffer a word a pixel, read while surfaces are lit (on baked and sky light; reflections by Unreal's specular occlusion).

**The landscape** (`landscape.rs`, `landscape.wgsl`): a map may name a landscape asset (`landscape.ground` in `map.json`) instead of block terrain: one heightmap with its stored normals; up to 8 layers (albedo, normal, mask) mixed per pixel by painted weights with Unreal's height blend, tile rotation and per-layer roughness, specular, tint, brightness and occlusion; decals (level planes, premultiplied, holes); lightmaps and sky occlusion per section; a volume of baked light for objects without lightmaps; a fog slab. The layer and decal mix is the virtual texture pass's, evaluated per pixel (nothing is baked ahead). Its specular follows Unreal's orthographic view vector (`virtualTextureView`).

**The ground's picture** (`landscape.rs GroundPicture`, Unreal's runtime virtual texture of the ground): the landscape's material drawn from above into one four-layer 4096² texture (each level's colour and specular, then its normal, roughness and coverage), two levels round the view's focus (the virtual texture's texel, 63 m; twice it, 126 m). Each scrolls as a ring over the world: when the view moves only the strips that came into it are drawn, and a point's place is its world position modulo the square (`frame.wgsl ground_picture_at`). The landscape's forward and occlusion passes read it where it holds the ground (its material is evaluated per pixel only outside it), and layered rock lerps to it.

**Layered rock** (`material.wgsl rock_material`, its own fragment program `MODEL_ROCK`: one program holding both materials is more than Apple's GPU compiler takes): a base set (albedo, normal, mask) on the model's UVs and a world-aligned overlay set (albedo, normal, mask in the `overlayMask` binding) on two planes mixed by the normal, the base's share from the slope and the overlay mask's height; reoriented normal mapping on the vertex tangents (format 12 stores them); desaturation, brightness, tint, occlusion, specular and roughness contrast per set (`Material.rock`, eight rows from the glTF extra `rock`); then a lerp to the ground's picture by 1 − the placement's painted vertex red. **Stand-in** (agreed 2026-11-16): the ground's colour, specular and roughness are taken, but not its normal: with it, slab aprons over a cliff's top slope go dark where the reference does not; the cause is not found.

**Foliage** (`lighting.wgsl`, material extras `subsurface`, `subsurfaceTint`, `ditheredOpacity`, `KHR_materials_specular`): two-sided with a subsurface colour, specular level, dithered opacity for grass.

**Water** (`water.wgsl`, a water profile's `unreal` block: absorption and scattering per metre, anisotropy, the refraction index near and far, roughness, specular, the ripples' normal map, scales and strengths, bend): Unreal's Single Layer Water. The forward pass stops before the water and the scene and its linear depth are copied (`Targets::scene_copy`, `linear_copy`); a second pass draws the water, then what is blended. The surface only reflects (sun and sky, Unreal's environment BRDF); under it the scene behind is refracted by the ripples' slope, dimmed through the water to the bed (exp of −extinction × the depth) and lit by the sun scattered inside it (Schlick's phase). The ripples are three taps of one tiling normal at golden-ratio offsets, a coarser scale far off, bent towards the view's forward axis. It is the only water.

**Fog cards and fog**: lit translucent effect layers (`lit`, `subsurface`), the world fog from Unreal's volumetric fog (density, colour from the sun's isotropic share and the sky's constant band).

**After the scene** (`post.wgsl`, `finish.wgsl`):
1. Fog of war (`unreal_fog_of_war`, on the scene's light): out of sight the light becomes saturate(0.8 × light + 0.1) × `color`, a quarter desaturated; the sight blurred over 16 rings of three taps (`ring` metres apart) × 1.3 (the blur depends on the sight alone, so `fs_sight` draws it once a frame at a texel a fog texel, read with one filtered tap from a buffer: the stage's sixteen sampled textures are taken), pushed by a drifting noise (`--sight-noise` in shots; the post stack's `set_fog_noise`), display-encoded, × `strengthMultiplier` + `strengthSum`. The game's own fog of war texture feeds it.
2. Bloom, added before exposure.
3. Exposure, the natural (cos⁴) vignette, the AgX tone curve inside AP1, display encoding, the grade's table; a luma into alpha.
4. With `finish`: FXAA 3.11's console pass on the 8-bit display picture, then a luma sharpen held back where the four neighbours' depths differ by more than the threshold, both at the scene's size (as Unreal's post-process materials run before its upscale); below the output's size, then a bilinear upscale with the render scale's light unsharp mask (`fs_upscale`).

**The light bake** (D186, `bake.rs`, `bake.wgsl`): a world without an imported bake is baked before its first frame (`Renderer::bake_light`; the game keeps bakes in the user's cache by `bake::bake_key`, `game/src/light_bake.rs`; the editor bakes again whenever it installs an edited world). The static scene (ground at full detail, placed models at their coarsest level, the cliffs' rock; never units or buildings) is drawn as depth with the shadow pipelines from 128 cosine-weighted sky directions, eight maps a batch; every ground texel (0.5 m) and probe (2 m) counts the sky it sees in them (sky visibility and bent normal). One bounce marches 16 of those directions (and, for probes, their mirrors downwards) over the scene's top surface from straight above until they enter it; what they enter sends back the ground's albedo (`terrain.wgsl fs_bake`) times the sun on it, shadowed by a depth map along the sun. The runtime formats: the ground's light (`bake::GroundLight`, eight half floats a texel: bounce rgb, sky seen, bent normal, the height it was baked at) in the frame's volume buffer, read by the ground and wall tops as a lightmap (`lighting.wgsl with_ground_light`; a fragment more than half a metre off a texel's height, a wall, takes the probes); the probes in the landscape volume's format (`VolumeFile`: linear harmonics of the bounce per colour, sky seen and bent normal), read by everything else. With our bake installed (`audit::OWN_BAKE`) a landscape's and placed models' imported lightmaps are passed by; `canopy shot --own-bake [--bake-out <file>]` bakes ours over an imported one, for comparing.

**Placed models**: lightmap UVs (glTF TEXCOORD_1), tangents and painted vertex colours are kept by the cook (pack format 12); a scenery placement may carry `baked` (its entry in the landscape's mesh lightmap pages and its lightmap and shadow map offsets).

**Shots** (`canopy shot`): `--without` measures a term's share (below); `--sight <png>` (a square greyscale sight picture over the map) and `--sight-noise <png>` stand in for a viewer's fog of war; the shot prints its camera (`camera eye … view-projection …`).

**Not ported or not exact**: wind (grass tips 1–3 cm, plants sway), reflection captures, the fog cards' distortion, the moon's shadow in the translucency volume, bloom's exact chain, a coloured outline pass; the dynamic shadow distance and the soft comparison's depth are native values (assumed).

**Its frame, and what keeps it fast** (2026-11-16; three reference views at 1920 × 1080 on an M4 Max went from 21.3, 13.1 and 18.5 ms whole frames to 4.4, 3.3 and 4.6 ms of GPU a frame and 1.3 ms of CPU, the pictures unchanged but for what is noted):
- *One sample a pixel*: the scene draws once a pixel and FXAA smooths it, as Unreal's does.
- *One prepass* (Unreal's depth prepass): the occlusion prepass draws into the scene's own depth, which the forward pass keeps, so the ground and everything opaque is shaded once a pixel. Their vertex positions are `@invariant` and the forward pipelines test greater-or-equal (`targets::scene_depth_prepassed`). Flat pieces lying exactly on the ground now win the depth tie they used to lose (single pixels, under 3 % brightness).
- *Levels of detail by screen size*: a placed model's levels switch by Unreal's rule, the share of the screen its bounding sphere covers against each level's screen size (`statics.rs StaticLevel`, the cull's `stream_of`); each level is a stream of its own, culled and drawn apart. Scenery visibly simplifies with distance where its asset has levels.
- *The ground's picture* as a ring (above): the landscape's eight-layer material runs only where the picture does not hold the ground.
- *Each shadow cascade draws what can reach its map*: the near cascade's casters are culled to its box.
- *Painted placements share their geometry*: a placement painted with its own vertex colours is a model of its own in the pack; models alike in all but their colours (textures compared by content) draw as one, each instance reading its colours from a storage buffer (`statics.rs geometry_key`, `paints`). Draws fell from 4,944 to 1,564 and the CPU's frame from 3.8 to 1.3 ms.
- *The fog of war's edge blur once a frame* (above), not 48 taps a pixel.

### Not yet (later M3 steps)

Terrain displacement (no shipped map uses rock coverage), egui tuning, hot reload of `config/`. Mist regions (`atmosphere.regions`, used by no biome) are not carried; the old surroundings forest, its floor and its close-camera depth of field went with the third-person camera (the RTS camera only). Rain and beam effect layers (no shipped effect uses them) are not drawn. Fog of war on stacked floors: bridge decks fold into the ground cell under them (in sight when any floor is) rather than keeping the old per-floor atlas. The portrait has no rim light (one sun light in the lighting model). The graphics presets no longer lower the shadow map: the cascades take the atmosphere's resolution on every preset.

## 10. Reference captures

`just shot --map <id> --camera <x,z,zoom[,yaw]> --out <png> [--size 1920x1080] [--hour 12] (the ambience's hour) [--time 12] [--frames n] [--no-shadows] [--pitch <deg>] [--biome <id>] [--atmosphere <id>] [--render-scale <0.5–1>] [--no-bloom]` renders one view offscreen (no window) and writes a PNG, printing draws, terrain triangles, water and forest counts, memory, CPU recording time, the median submit-to-idle time of a frame and GPU time per pass (from `--frames` frames). `--pitch` frees the camera from the map fit (views past the border; a `--camera` zoom is taken as given, down to 0.05, as the editor's view presets give it), `--biome` previews the map in another biome's look, `--atmosphere` under another atmosphere (D118), `--without <term,…>` with lighting and post terms switched off to measure what each adds (`canopy_render::audit::TERMS`: sun, environment (the sky light on surfaces), reflections, specular, occlusion, all-but-occlusion (the occlusion alone), all-but-albedo (every surface's base colour, unlit and untoned, to compare two maps' materials), baked-shadow, point-lights, frame-shade, fog, motes, bloom, vignette, water; D121), `--fov <degrees>` through another lens (below; the game takes it too, over the setting). Effects, fog and world UI (M3.5): `--effect <id>[,<age>[,<radius>]]` (repeatable) plays effects standalone at the focus, 8 m apart, started `age` ticks before the shot, travelling layers from 6 m west (the old `EffectPlayer.play`); `--flight <id>,<age>,<metres>,<ticks>` (repeatable) flies a weapon's launch effect towards the focus over that distance and flight time, in rows 4 m apart, as a shooter's would be (trails, D77); `--sequence <frames>,<step>` then advances the simulation `step` ticks per frame and writes `<out stem>-001.png` onwards (the spell review clips, D78); `--tour <file>` renders one more picture of the same world per line of the file (`x,z,zoom,yaw name`, written as `<out stem>-<name>.png`; the shot's `--pitch` and lens), so a sweep of a whole map loads it once; `--viewer <slot>` shows that player's view and fog; `--select all|player:<slot>|<ids>` and `--health damaged|always|selected` feed the world UI; `--damage <percent>[,…]` sets every built building to those shares of its health in turn before the shot (fires, D46); `--kill <text>[,<ticks>]` kills every unit whose definition id contains the text that many ticks (40) before the shot (death clips and their effects); `--crowd <n> --races <a,b>` stages a crowd battle of those races within range of each other, each with its towers and a network source behind them (weapons and towers under review); `CANOPY_SHOT_HUD=1` also writes the minimap and portrait images (`<out>-minimap.png`, `-portrait.png`); `CANOPY_SHOT_EFFECTS=1` lists the cues by effect layer. The old game's effects are captured with the same placement by injecting the old `EffectPlayer` into the reference stage through Chrome's DevTools protocol (`docs/captures/README.md`).

The view is a match's start: computer players on every start (or the first `--players n`). `--tick N` first simulates the match to tick N on the same thread, presenting every tick, so the picture of a tick is always the same; `--camera battle[,zoom]` looks at the densest group of swinging units at that tick; `--crowd N` replaces the match by eight players with N animated soldiers each around the middle of the starts (the stress view); `--colors i,j,…` gives slot k the k-th listed player colour. The output adds the simulation's cost per tick, the live scene's counts and where corpses, felled trees, missiles and scaffolds are. `CANOPY_SHOT_MODELS=1` lists the live models in view.

`just play --spectate <map> [--players n] [--tick N]` watches the match in a window (B jumps to the largest fight); every two seconds the log has a `frame` line (fps, slowest frame, CPU and GPU time, live models in view) and a `simulation` line (tick, the tick shown, step, view and presentation cost per tick, frames that had to hold the newest tick, schedule slowdowns, counts).

### Camera parameters

They are the old game's play camera (`src/render/camera/camera.ts`):

| Parameter | Meaning | Old game |
|---|---|---|
| `x`, `z` | focus on the ground, in cells (world units; +x east, +z south) | `camera.lookAt(x, z)` |
| `zoom` | eye distance / 116.591 (zoom 1 shows 128 units across at 16:9) | `gameZoom`, `pose({gameZoom})` |
| `yaw` | degrees, 0 looks north (eye due south of the focus) | `yaw` (play keeps 0) |
| pitch | fixed 56° below the horizon | `GAME_PITCH` |
| field of view | 34.318° vertical at 16:9, widened for narrower windows (the lens, below) | `GAME_FOV` |
| near / far | 1 / 2 · distance + 32 | `applyTo` |

**Lenses** (`camera::Lens`, the one place they are defined): a lens is a vertical field of view at 16:9 and the eye's distance at zoom 1, framed like the game's, so zoom 1 shows the same 128 units across at the focus and a wider lens puts the eye nearer; zoom, its limits and everything counted in zoom keep their meaning. The Settings' Gameplay tab offers **FOV1** (the game's, 34.3° at 116.6 units, the default) and **FOV2 (W3)** (52° at 73.8 units; Warcraft III: Reforged's 1650-unit camera distance, 51.6 units here, is zoom 0.70 through it, where the Reforged captures of the Forsaken mine frame like ours); it applies at once in a match, keeping the zoom. FOV1's 34.318° is itself Warcraft III's projection: its 70° field of view is divided by `hypot(1, aspect)` of its world frame (0.8 × 0.45 of the 4:3 screen, 16:9), reverse-engineered from the 1.26 `game.dll`. Picking, the minimap's view frame, the shadow fit, the light selection and the fog of war all work from the view's matrices, so they follow any lens; through FOV2 the view sees about 15% more ground at zoom 1 (the far edge 65 m past the focus instead of 55 m, 191 m wide instead of 162 m; the near edge 33 m before it instead of 36 m), and the sun's map stretches over it (its texels about 7% larger). `from: eye` distance fog fogs less through a wider lens (the eye is nearer); `from: focus`, the default, fogs alike. The editor's views keep their own lens.

The rig follows the ground at the focus and keeps 4 units above the ground under the eye and 12 above water, and the view's ground footprint is kept inside the map (`[0, size − 1]` on the plane `min(0, water level)`), shrinking the distance when needed — both exactly as the old camera, so the same pose frames the same ground. Players use zoom 0.309–1.25 (0.515 until 2026-11-09, `camera::NEAREST_DISTANCE`); a spectator may go to 6 (the map fit still applies).

### Reproducing a view in the old game

1. In the old repository: `npm run dev` (Vite on `http://127.0.0.1:5173`).
2. Open the reference stage with the same pose and hour, at a 16:9 window (1920×1080 CSS px, any device pixel ratio):

   `http://127.0.0.1:5173/reference-stage.html?map=<id>&x=<x>&z=<z>&zoom=<zoom>&yaw=<yaw>&pitch=56&hour=12`

   Pass `yaw` and `pitch=56` explicitly: the stage defaults to yaw −45°, pitch 45°. It accepts zoom 0.5–2 and then applies the game's 0.515–1.25 clamp. It draws the map's authored entities (units included) with no simulation, fog or UI. Wait for `document.body.dataset.ready === "true"`.
3. Click **Save scene PNG**: it renders 1920×1080 offscreen at animation time 12 s, like `just shot`'s defaults (`--size 1920x1080 --time 12`).

Live match alternative: `http://127.0.0.1:5173/?map=<id>` starts at the first player's start at zoom 1; `utcPerformance.match.lookAt(x, z, distance)` in the console moves the camera (distance = zoom × 116.591), `utcPerformance.match.onReveal(true)` lifts the fog, Ctrl+Shift+H hides the HUD. The match runs its day cycle from 9.5 h, so use the reference stage for lighting comparisons.

### Captures

`target/shots/` holds both shipped maps from three views, with the old game's captures of the same poses in `target/shots/old/` and side by side (old left) in `target/shots/compare/`:

| File | Map | `--camera` |
|---|---|---|
| `echo-isles-a.png` | echo-isles | `117.5,225.5,1` (player 1 start) |
| `echo-isles-b.png` | echo-isles | `320,320,1.25` (centre, farthest player zoom) |
| `echo-isles-c.png` | echo-isles | `501.5,225.5,1,45` (player 2 start, turned 45°) |
| `turtle-rock-a.png` | turtle-rock | `529.5,401.5,1` |
| `turtle-rock-b.png` | turtle-rock | `320,320,1.25` |
| `turtle-rock-c.png` | turtle-rock | `113.5,257.5,1,30` |

Mean colours of matching regions agree within 1–3 of 255 on open ground, forest and dirt (for example 64,131,55 on echo-isles grass in both; whole frames within 4). Visible differences: units (next step), the placeholder water (the old water is lighter and textured), the old contact shadows and softer VSM shadow edges, slightly brighter old deposit crystals.

Live captures (M3.3, D35) are in `target/shots/` (new), `target/shots/old/` and `target/shots/compare/`, and the review set in `docs/captures/m3-live/`:

| File | View |
|---|---|
| `live-echo-p1-t800.png` | echo-isles `--tick 886 --hour 9.5 --camera 117.5,225.5,1` (old tick 887) |
| `live-echo-p2-t2400.png` | echo-isles `--tick 2487 --hour 9.5 --camera 501.5,225.5,1` (old tick 2488) |
| `live-echo-battle-t16000.png` | echo-isles `--tick 16000 --camera battle,0.8` |
| `live-crowd-battle.png`, `compare/battle-lab-vs-crowd.png` | turtle-rock `--crowd 50 --tick 400 --camera 350,343,0.52`; old: combat lab, 24 vs 24 mixed army |
| `live/crowd-400-t120.png` | turtle-rock `--crowd 50 --tick 120 --camera 325.5,331.5,1.6` (the 8 × 50 stress view) |
| `live/crowd-white.png`, `live/crowd-purple.png` | the white and purple players close up |
| `live/fall-5740.png`, `live/tree-*.png` | felled trees (echo-isles, ticks 2400–5900) |

The old live match was captured headless: Chrome with `--remote-debugging-port`, `/?map=<id>`, then `utcPerformance.match.onReveal(true)`, `onSpeed(4)`, Ctrl+Shift+H, polling `utcPerformance.match.snapshot()` (`world.tick`, `world.game.state.entities`) until the tick and `lookAt(x, z, zoom · 116.591)` before `Page.captureScreenshot`. The old game's ticks are ours + 1 (D21).
