# Module index

Every crate's modules with what each is for, from their `//!` headers. Read a module's header before changing it; this index only says where to look. Paths are from the repository root.

## canopy-sim (`crates/sim/src/`)

| Module | For |
|---|---|
| `crates/sim/src/world.rs` | `World`: state, content, map, command queue; `new`, `enqueue`, `step` (steps 1–12), `view`, `save`/`restore`/`rewind`, `resync` |
| `crates/sim/src/action.rs` | `Action` (the protocol's commands), `Route`, `route`, `kind`, `append`, `problem` |
| `crates/sim/src/dispatch.rs` | `dispatch::apply` with `Origin` (Player, Queue): the one router of commands |
| `crates/sim/src/state.rs` | the saved state (`State`, `random_below`) |
| `crates/sim/src/entity.rs` | entities in one table by id |
| `crates/sim/src/catalog.rs` | definitions compiled once into simulation form |
| `crates/sim/src/stats.rs` | resolved unit stats; `each_modifier`, the one fold over modifier sources |
| `crates/sim/src/math.rs` | deterministic maths (libm), `round_half_up`, `round_ratio`, `sq` |
| `crates/sim/src/parallel.rs` | order-merged parallel work |
| `crates/sim/src/teams.rs` | the one `Teams` (who is an ally) |
| `crates/sim/src/view.rs` | `View`: what one player may know, the renderer's and HUD's only input |
| `crates/sim/src/fingerprint.rs` | desync fingerprint every 8 ticks |
| `crates/sim/src/setup.rs` | `MatchSetup`, `Slot`: the frozen start |
| `crates/sim/src/spawn.rs` | map → initial placements → entities |
| `crates/sim/src/mapcheck.rs` | the map editor's terrain checks |
| `crates/sim/src/package_check.rs` | `canopy check`'s map check (feature `check`) |
| `crates/sim/src/pools.rs` | regeneration, the one heal, pools following maxima |
| `crates/sim/src/heroes.rs`, `crates/sim/src/loot.rs`, `crates/sim/src/camps.rs`, `crates/sim/src/neutrals.rs`, `crates/sim/src/garrisons.rs`, `crates/sim/src/tunnels.rs` | experience and heroes, loot, neutral camps, destructibles/fountains/shops, garrisons, tunnels |
| `crates/sim/src/victory.rs` | defeat and victory, the one "won" rule |
| `crates/sim/src/campaign.rs`, `crates/sim/src/campaign/progress.rs` | a mission in a campaign: tech, carried heroes, level cap, variables; carry-over rules |
| `crates/sim/src/encounter.rs`, `crates/sim/src/lab.rs`, `crates/sim/src/crowd.rs` | the editor's ability stage, the Combat Lab, the measured crowd battle |
| `crates/sim/src/abilities/` | the ability runtime: `cast.rs`, `orders.rs` (ability commands), `program.rs` (operation interpreter, `traits`), `status_ops.rs` and `world_ops.rs` (operations), `statuses.rs`, `reactions.rs` (triggers), `deliveries.rs`, `persistent.rs`, `summons.rs`, `forms.rs`, `library.rs` (compiled library, `Modifiers`), `decide.rs` (the one caster decision), `ai.rs` (autocast, ambient casters), `events.rs` (presentation events), `step.rs` (the tick's passes), `view.rs` |
| `crates/sim/src/items/` | inventory (`inventory.rs`, item commands), `shop.rs`, `stash.rs`, `courier.rs`, `effects.rs` |
| `crates/sim/src/economy/` | settlement economy: `command.rs` (economy commands), jobs, harvest, construction, production, research, upgrades, revival, supply, income, indexes |
| `crates/sim/src/combat/` | targets, approach, charge, damage, projectiles, resolve, deaths, `senses.rs` (`Senses`) |
| `crates/sim/src/orders/` | `command.rs` (unit commands), `plan.rs` (orders into routes, queued orders replayed), `Order::command` in `crates/sim/src/orders/mod.rs` |
| `crates/sim/src/movement/` | steering, push, separation, traffic, formation, idle, `tuning.rs` |
| `crates/sim/src/navigation/`, `crates/sim/src/spatial/` | path finding (grid, sectors, surfaces); occupancy, bodies, routing |
| `crates/sim/src/terrain/` | the match terrain compiled once from the map |
| `crates/sim/src/vision/` | fog, knowledge, `sight.rs` (questions other systems ask), `rules.rs` |
| `crates/sim/src/ai/` | skirmish AI players (step 12): frame, geography, economy planner, operations, tactics, `powers.rs`; `crates/sim/src/ai/campaign/` the mission's computer players (posts, waves) |
| `crates/sim/src/autoplay/` | a mission's autoplay plan (`autoplay.lua`) steering player 1 |
| `crates/sim/src/mission/` | map scripts (see below) |

### `crates/sim/src/mission/`

| Module | For |
|---|---|
| `crates/sim/src/mission/mod.rs` | `Runtime` (`tick`, `step`), `RUN_EVERY`, the `record_*`/event entry points systems call |
| `crates/sim/src/mission/spec.rs` | the API's one table: `FUNCTIONS`, `Step`, `Type`, `Event` (`ALL`, `name`, `payload`), enums, named tables; `reference()`, `annotations()` |
| `crates/sim/src/mission/api/` | implementations by area: `units.rs`, `gear.rs`, `players.rs`, `places.rs`, `present.rs`, `story.rs`, `scene.rs`, `memory.rs`, `game.rs`, `ai.rs`, `campaign.rs`, `casts.rs`, `commands.rs`, `debug.rs`, `events.rs` (payloads); `args.rs` (checked arguments) |
| `crates/sim/src/mission/sandbox.rs` | Lua 5.4 sandbox: fresh state a run, libm maths, no `^`, instruction and memory limits |
| `crates/sim/src/mission/script.rs` | the compiled script and what it names |
| `crates/sim/src/mission/effect.rs` | `MissionEffect`: queued in a run, applied only when it succeeds (`apply`, `settle`) |
| `crates/sim/src/mission/state.rs` | saved mission state, `MapEvent` |
| `crates/sim/src/mission/systems.rs` | what the API reads of other systems (`Systems`) |
| `crates/sim/src/mission/audience.rs`, `crates/sim/src/mission/cinema.rs`, `crates/sim/src/mission/ui.rs`, `crates/sim/src/mission/unit.rs`, `crates/sim/src/mission/view.rs` | audiences, cinematics, the map's interface, per-unit bonuses and stats, the mission part of a view |
| `crates/sim/src/mission/log.rs`, `crates/sim/src/mission/names.rs` | the maker's log (not saved), names the match lacks |
| `crates/sim/src/mission/check.rs` | the mission check (feature `check`) |

## canopy-content (`crates/content/src/`)

| Module | For |
|---|---|
| `crates/content/src/kinds.rs` | `KINDS` (every collection with its schema), `collections`, `match_packages`, `layers` |
| `crates/content/src/load.rs` | `Content` and its loaders: `load`, `load_packaged`, `layered`, `from_packages`; `load::elements` |
| `crates/content/src/registry.rs` | behaviour sets resolved into definitions; cross-reference rules |
| `crates/content/src/package/` | packages, manifests, layering of files |
| `crates/content/src/game.rs` | definitions, behaviour sets, command metadata, rules (`fightEffects`, …) |
| `crates/content/src/items.rs` | `modifier_keys!` (the one stat-modifier table), item effects |
| `crates/content/src/abilities/` | abilities: `operations.rs` (`Effect`, the operations), `rules.rs` (validation), definitions, references |
| `crates/content/src/effects/` | effects (graph layers) and their bindings |
| `crates/content/src/sounds.rs` | sound events, `SoundCategory` |
| `crates/content/src/text.rs` | the text library (D96), `Message` |
| `crates/content/src/map/` | map packages (`UtcMap`), grids (`GRID_FILES` in `crates/content/src/map/package.rs`), missions, checks, library |
| `crates/content/src/campaign.rs`, `crates/content/src/outline.rs` | campaign packages, step outlines |
| `crates/content/src/look/`, `crates/content/src/biome.rs`, `crates/content/src/atmosphere.rs` | a map's look: biome under atmosphere, weather |
| `crates/content/src/assets/` | asset folders and scenery (the truth) and indexes for cook and render |
| `crates/content/src/scatter.rs`, `crates/content/src/patch.rs` | the editor's scatter sets and patch recipes |
| `crates/content/src/reach.rs` | what a match can reach (it loads only those effects) |
| `crates/content/src/schema.rs` | JSON Schemas of documents (`of_document`), the content field reference |
| `crates/content/src/sources.rs` | where tools and `canopy check` find data, maps, campaigns, packages |
| `crates/content/src/testing.rs` | test-owned data folders (feature `testing`) |
| `crates/content/src/lab.rs` | Combat Lab scenario format |

## canopy-scene (`crates/scene/src/`)

| Module | For |
|---|---|
| `crates/scene/src/lib.rs` | `build` (a map's static scene, `MapScene`), `Look` |
| `crates/scene/src/live/` | `Presenter::update` (`crates/scene/src/live/presenter.rs`): a tick's view into posed models; units, buildings, items, corpses, trees, flights, hits, overhead, moments |
| `crates/scene/src/effects/` | `EffectDirector` (one director of every cue), `frame.rs` and `graphs.rs` on the render thread |
| `crates/scene/src/interpolate.rs` | two-snapshot interpolation |
| `crates/scene/src/ground.rs`, `crates/scene/src/generate/` | the ground assembled one way for game and editor; the world made from blocks (walls, tops, water, rock kits) |
| `crates/scene/src/statics.rs`, `crates/scene/src/terrain.rs`, `crates/scene/src/details.rs`, `crates/scene/src/surface.rs` | static models, render terrain, ground details, the ground as seen |
| `crates/scene/src/animation.rs`, `crates/scene/src/models.rs`, `crates/scene/src/ragdoll.rs` | animation states and clocks, model metadata, ragdolls (presentation only) |
| `crates/scene/src/world_ui.rs`, `crates/scene/src/fog.rs` | bars, circles, labels, badges; fog on the render thread |
| `crates/scene/src/sounds.rs`, `crates/scene/src/state_effects.rs`, `crates/scene/src/damage.rs` | what models sound like, state effects, burning buildings |

## canopy-render (`crates/render/src/`, shaders in `crates/render/shaders/`)

| Module | For |
|---|---|
| `crates/render/src/renderer/mod.rs` | `Renderer`: `render_into`, `install_world`, `set_effects`, `set_fog`, quality, environment |
| `crates/render/src/renderer/passes.rs` | `record_pass`: one recorder a `PassId` |
| `crates/render/src/renderer/prepare.rs` | per-frame preparation |
| `crates/render/src/renderer/world.rs` | `World` (plain description), `WorldGpu`, `WorldUploader`, `Part`, `Stage::parts`, `WorldPart` |
| `crates/render/src/graph.rs` | the frame graph: `PassId`, `Resource`, `FrameFeatures`, `world_frame` |
| `crates/render/src/shader.rs` | WGSL library, assembly, generated shared constants |
| `crates/render/src/device.rs` | the device inside the WebGPU baseline |
| `crates/render/src/statics.rs`, `crates/render/src/actors.rs`, `crates/render/src/terrain/`, `crates/render/src/water/`, `crates/render/src/dressing.rs`, `crates/render/src/details.rs`, `crates/render/src/motes.rs`, `crates/render/src/blockout.rs` | the world's parts |
| `crates/render/src/graph_fx.rs`, `crates/render/src/effects.rs`, `crates/render/src/graph_thumbs.rs` | effect graph particles, the effects pass, the editor's node previews |
| `crates/render/src/environment.rs`, `crates/render/src/world_fog.rs`, `crates/render/src/shadow.rs`, `crates/render/src/occlusion.rs`, `crates/render/src/bake.rs`, `crates/render/src/post.rs` | lighting inputs, fog, shadows, ambient occlusion, light bake, bloom and final pass |
| `crates/render/src/fog.rs`, `crates/render/src/world_ui.rs`, `crates/render/src/minimap.rs`, `crates/render/src/portrait.rs`, `crates/render/src/ui.rs` | fog of war, world UI, render-to-texture outputs, the game UI pass |
| `crates/render/src/camera.rs` | the RTS camera controller |
| `crates/render/src/timing.rs`, `crates/render/src/bench.rs`, `crates/render/src/capture.rs`, `crates/render/src/audit.rs` | pass timing, `bench-render`, offscreen captures, terms switched off |

## canopy-editor (`crates/editor/src/`)

| Module | For |
|---|---|
| `crates/editor/src/lib.rs` | `Editor`: run, paint |
| `crates/editor/src/shell.rs`, `crates/editor/src/shell/` | the frame: rail, header, library, tabs, inspector, assistant; `crates/editor/src/shell/serve.rs` answers tool calls (`serve_calls`) |
| `crates/editor/src/document.rs` | `Command`, `Step`, `Store` (undo, save) |
| `crates/editor/src/checker.rs` | the loader's check after every step, on a worker thread |
| `crates/editor/src/tools.rs` | `TOOLS`: every MCP and assistant tool, one row each |
| `crates/editor/src/mcp.rs` | the MCP server (rmcp on loopback, token) |
| `crates/editor/src/assistant/` | the Claude sidebar |
| `crates/editor/src/ops.rs`, `crates/editor/src/campaign/ops.rs` | operations users and agents share, as pure step builders |
| `crates/editor/src/library.rs` | `Kind` and `Kind::spec` (workbenches), `DocKind::of` |
| `crates/editor/src/forms.rs`, `crates/editor/src/tabs.rs`, `crates/editor/src/inspector.rs`, `crates/editor/src/overview.rs` | schema forms, document tabs, inspector, overviews |
| `crates/editor/src/save_rules.rs`, `crates/editor/src/watch.rs`, `crates/editor/src/references.rs`, `crates/editor/src/settings.rs` | what saving does beyond documents, files followed on disk, renames, the editor's settings |
| `crates/editor/src/map/` | an open map: `Session`, conversion, previews |
| `crates/editor/src/world/` | the block editor; `crates/editor/src/world/tool.rs` `TOOLS` (map tools) |
| `crates/editor/src/stage.rs`, `crates/editor/src/viewports.rs`, `crates/editor/src/sandbox.rs` | viewports on the game renderer |
| `crates/editor/src/encounter.rs`, `crates/editor/src/lab/`, `crates/editor/src/atmosphere/`, `crates/editor/src/campaign/`, `crates/editor/src/ground/` | ability stage, Combat Lab, atmospheres, campaigns, ground textures |
| `crates/editor/src/graph_canvas.rs`, `crates/editor/src/node_previews.rs`, `crates/editor/src/effect_preview.rs` | the effects workbench |
| `crates/editor/src/assets.rs`, `crates/editor/src/sound.rs`, `crates/editor/src/images.rs`, `crates/editor/src/starcraft/` | importing art, sound takes, concept images, StarCraft II maps |

## game (`game/src/`)

| Module | For |
|---|---|
| `game/src/main.rs`, `game/src/options.rs` | the executable and its command line (`USAGE`) |
| `game/src/app.rs`, `game/src/gpu.rs` | window, event loop, surface |
| `game/src/screens/` | `Game`, the flow (`game/src/screens/flow.rs`), one module a screen with its `Act`; `game/src/screens/in_match.rs` the match; `game/src/screens/capture/` the capture harness (dev-tools) |
| `game/src/play/` | a running match: `game/src/play/mod.rs` (`Play`, `Sink`), `input.rs`, `orders.rs`, `selection.rs`, `card.rs` (`CommandId`), `hud.rs`, `interface.rs`, `cues.rs`, `sounds.rs`, `run.rs`, `tests.rs` (scripted input harness) |
| `game/src/sim/` | the simulation thread: `runner.rs` (`Runner`, `Feed`), `present.rs`, `stats.rs` |
| `game/src/live.rs` | the render thread's side of the live scene |
| `game/src/world.rs`, `game/src/data.rs` | loading a match; what boot loads once |
| `game/src/replay/` | record, format, library, playback, verify |
| `game/src/settings/` | settings; `game/src/settings/keys.rs` `KEYS` |
| `game/src/paths.rs` | every file location |
| `game/src/text.rs` | the text library, `tr!` |
| `game/src/headless.rs`, `game/src/check.rs` | `canopy autoplay`/`watch`, `canopy check` |
| `game/src/saves.rs`, `game/src/persistent.rs`, `game/src/campaign.rs` | saves, persistent stores, campaign progress |
| `game/src/update/`, `game/src/feedback/`, `game/src/telemetry.rs` | updater, feedback, logging and profiling |
| `game/src/tools/` | developer tools (feature `dev-tools`): shot, previews, bench, rig, scene preview |

## The smaller crates

| Module | For |
|---|---|
| `crates/fx/src/catalogue.rs` | every primitive node, pins, WGSL template |
| `crates/fx/src/flow/` | authoring nodes: `crates/fx/src/flow/nodes.rs` `NODES`, expansions in spawn, motion, appearance, events, draw |
| `crates/fx/src/check.rs`, `crates/fx/src/compile.rs`, `crates/fx/src/track.rs`, `crates/fx/src/graph.rs` | checking, compiling to WGSL, CPU-played layers (Light, Mesh, Sound), the file form |
| `crates/assets/src/format.rs`, `crates/assets/src/pack.rs`, `crates/assets/src/write.rs`, `crates/assets/src/effects.rs` | pack types (`FORMAT_VERSION`), reading, writing, `@effects` |
| `crates/cook/src/lib.rs`, `crates/cook/src/plan.rs`, `crates/cook/src/cache.rs` | `cook`, jobs, the incremental cache |
| `crates/cook/src/model/`, `crates/cook/src/texture.rs`, `crates/cook/src/sound.rs`, `crates/cook/src/ragdoll.rs`, `crates/cook/src/graphs.rs`, `crates/cook/src/effects.rs` | the job kinds |
| `crates/audio/src/audio.rs`, `crates/audio/src/events.rs`, `crates/audio/src/limits.rs`, `crates/audio/src/output.rs`, `crates/audio/src/music.rs` | `Audio`, events ready to play, voice limiting and buses, kira, music |
| `crates/ui/src/lib.rs`, `crates/ui/src/node.rs`, `crates/ui/src/style.rs`, `crates/ui/src/input.rs`, `crates/ui/src/paint.rs` | `Ui`, nodes and setters, styles, input, painting |
| `crates/net/src/net.rs`, `crates/net/src/session.rs`, `crates/net/src/link.rs`, `crates/net/src/lockstep.rs`, `crates/net/src/mailbox.rs`, `crates/net/src/wire.rs` | lobby, seat in a match, socket, outbox, local commit rule, wire format |
| `crates/headless/src/autoplay.rs`, `crates/headless/src/watch.rs`, `crates/headless/src/support.rs` | the headless tools and what they share |
| `crates/release/src/`, `crates/release-tool/src/` | release log, feed, signatures; `just release-*` |
| `server/src/protocol.ts`, `server/src/host.ts`, `server/src/room.ts` | the match server's schema, rooms and relay, commit rule |
