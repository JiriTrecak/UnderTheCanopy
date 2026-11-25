---
name: canopy-codebase
description: Where every system of Under the Canopy's Rust code lives and how to extend it — the crate map and dependency rules; the main flows end to end (a simulation tick, a frame, content loading, cooking, a match online, a map script run, effects and sounds, the editor and its MCP, the headless tools); checklists for adding a command, a stat-modifier key, an ability operation, a script function or event, a document kind, a network message, a render pass or world part, an effect node, a sound category, an editor tool, a headless option, a screen action or a test; the invariants and how to prove a change. Use before changing or adding engine code in any crate, game/ or server/.
---

# The codebase: what is where

A Warcraft III–style RTS in Rust: 14 library crates and the `game/` executable, plus the TypeScript match server in `server/`. Every module opens with a `//!` header saying what it is for; read it before changing the module. The per-module index is [modules.md](modules.md).

Ground rules: `AGENTS.md`. The refactor's shape (D228–D243 in `docs/decisions.md`): no backward compatibility, one implementation per idea, one table instead of parallel lists, exhaustive matches so the compiler names what a new thing still needs.

## 1. The workspace

| Crate | Folder | What it is | Depends on (canopy-) | Start at |
|---|---|---|---|---|
| canopy-colour | `crates/colour` | `#rrggbb` and the sRGB curve, f64 through libm | — | `crates/colour/src/lib.rs` |
| canopy-tls | `crates/tls` | the one rustls setup for every HTTPS and WSS client | — | `crates/tls/src/lib.rs` |
| canopy-fx | `crates/fx` | effect graphs: file form, authoring nodes, check, WGSL compile, CPU-played layers | colour | `crates/fx/src/catalogue.rs`, `crates/fx/src/flow/nodes.rs` |
| canopy-content | `crates/content` | packages, document kinds, loading and layering, validation, schemas, text, maps, looks, sound events | fx, colour | `crates/content/src/kinds.rs`, `crates/content/src/load.rs` (`Content`) |
| canopy-sim | `crates/sim` | the deterministic simulation: world, rules, AI, map scripts | content | `crates/sim/src/world.rs` (`World`), `crates/sim/src/action.rs` |
| canopy-headless | `crates/headless` | the headless tools' run loops (autoplay, watch) | content, sim (`check`) | `crates/headless/src/lib.rs` |
| canopy-assets | `crates/assets` | the runtime pack: format, reader, the only writer | fx | `crates/assets/src/format.rs`, `crates/assets/src/pack.rs` |
| canopy-cook | `crates/cook` | asset folders → the runtime pack (canopy.pack): incremental, parallel, byte-identical | assets, content, colour, fx | `crates/cook/src/lib.rs` (`cook`), `crates/cook/src/plan.rs` |
| canopy-ui | `crates/ui` | HUD and menu toolkit: layout documents, theme, taffy, cosmic-text | — | `crates/ui/src/lib.rs` (`Ui`) |
| canopy-render | `crates/render` | the wgpu renderer over plain data; frame graph | assets, content, ui | `crates/render/src/renderer/mod.rs` (`Renderer`), `crates/render/src/graph.rs` |
| canopy-scene | `crates/scene` | the only bridge sim → render: static scene, live presenter, interpolation, effect director, ragdolls | assets, colour, fx, content, render, sim | `crates/scene/src/lib.rs` (`build`), `crates/scene/src/live/presenter.rs` |
| canopy-audio | `crates/audio` | sound events played: positional sound, voice limiting, buses, music | assets, content (sim in tests only) | `crates/audio/src/audio.rs` (`Audio`) |
| canopy-net | `crates/net` | the match server's client: lobby, rooms, lockstep session, wire format | sim, tls | `crates/net/src/session.rs` (`Session`), `crates/net/src/wire.rs` |
| canopy-editor | `crates/editor` | the editor the game opens as a mode: shell, documents and undo, check, workbenches, MCP, assistant | assets, tls, content, cook, colour, fx, render, scene, sim | `crates/editor/src/lib.rs` (`Editor`), `crates/editor/src/tools.rs` |
| canopy-release | `crates/release` | release log, update feed, package signatures (D43) | assets | `crates/release/src/lib.rs` |
| canopy-release-tool | `crates/release-tool` | `just release-*` | release, tls | `crates/release-tool/src/main.rs` |
| canopy (game) | `game` | the executable: window, screens, the match, sim thread, replays, updater, CLI; developer tools behind feature `dev-tools` | all | `game/src/main.rs`, `game/src/screens/mod.rs`, `game/src/play/mod.rs` |
| match server | `server` | TypeScript on node: lobby, rooms, lockstep relay, ladder, feedback; protocol frozen (D10) | — | `server/src/host.ts`, `server/src/protocol.ts` |

### Dependency rules

```
0  colour   tls   ui
1  fx (colour)
2  content (fx, colour)          assets (fx)
3  sim (content)   cook (assets, content, colour, fx)   render (assets, content, ui)
   audio (assets, content)   release (assets)
4  headless (content, sim)   net (sim, tls)   release-tool (release, tls)
   scene (sim, render, assets, content, fx, colour)
5  editor (scene, sim, render, cook, content, assets, fx, colour, tls)
6  game (everything)
```

| Rule | Held by |
|---|---|
| Crates never depend on `game/` | `game` is the only binary with screens; nothing lists it |
| `canopy-sim` depends only on `canopy-content` (+ libm, mlua, rayon, serde, tracing): no I/O, no clocks, threads only through `crates/sim/src/parallel.rs` | `crates/sim/Cargo.toml`; clippy bans in `crates/sim/clippy.toml` |
| `canopy-render` never sees simulation types; it reads content's looks (data, D240) | `crates/render/Cargo.toml` has no canopy-sim; `canopy-scene` is the bridge |
| `canopy-ui` knows no content | `crates/ui/Cargo.toml` |
| File locations: the game's through `game/src/paths.rs` (`Paths`), tools' through `crates/content/src/sources.rs` (`Sources`) | review |
| `canopy-net` owns the protocol's predicates (`wire::carried`); the game asks its `Sink` | `crates/net/src/wire.rs`, `game/src/play/mod.rs` |

## 2. The flows

### A tick (40 per second, D3)

1. **Input**: `game/src/play/input.rs` → `game/src/play/orders.rs` (clicks into `Action`s) → `Play` sends through its `Sink` (`game/src/play/mod.rs`; online only what `canopy_net::wire::carried` allows) → `canopy_net::Commands::send` (`crates/net/src/session.rs`), stamped (tick, player, seq).
2. **Sim thread**: `game/src/sim/mod.rs` `SimThread` paces `Runner` (`game/src/sim/runner.rs`): `Session::next_turn`/`advance` → `World::enqueue` (refuses duplicates) → `World::step`.
3. **`World::step`** (`crates/sim/src/world.rs`): `advance` runs steps 1–11 as `step_*` methods under `tick: …` spans, then step 12 `think` (AI, `crates/sim/src/ai/mod.rs`). The step list is in `docs/simulation.md` "Tick".
4. **Step 1**: `apply_due` → `World::apply` → `Action::route` (exhaustive): presence and signals in the world, script answers to `World::answer_script`, the rest to `dispatch::apply` (`crates/sim/src/dispatch.rs`, `Origin::Player`) → `crates/sim/src/orders/command.rs` (Unit), `crates/sim/src/abilities/orders.rs` (Ability), `crates/sim/src/items/inventory.rs` (Item), `crates/sim/src/economy/command.rs` or `crates/sim/src/items/shop.rs` (Economy). Errors are message keys.
5. **Step 4** replays queued orders through the same `dispatch::apply` (`Origin::Queue`, `crates/sim/src/orders/plan.rs`, `Order::command`). Step 10 runs the map script (below); its commands also go through `dispatch::apply`.
6. **Output**: `World::view(owner)` (`crates/sim/src/view.rs`) → `game/src/sim/present.rs` → `canopy_scene::live::Presenter::update` (+ `EffectDirector::update`) → `Runner::publish` into the mailbox → render thread (`game/src/live.rs`) interpolates two presentations (`crates/scene/src/interpolate.rs`).
7. **Every 8 ticks** `Session::stepped` sends the fingerprint (`crates/sim/src/fingerprint.rs`, D13); `game/src/replay/record.rs` records every turn.
8. **Saves**: `World::save`, `World::restore`, `World::rewind`; all three derive the rest through `World::resync` (D235).

### A frame

1. `game/src/app.rs` → `Game::update` and `Game::render` (`game/src/screens/mod.rs`); in a match `game/src/play/run.rs` drives the camera, HUD (`game/src/play/hud.rs` into `config/ui/layouts/hud.json`) and sounds.
2. A world is built once: `canopy_scene::build` (`crates/scene/src/lib.rs`: ground through `crates/scene/src/ground.rs` and `crates/scene/src/generate/`, statics through `crates/scene/src/statics.rs`) → `Renderer::uploader` → `install_world`. The look: content's biome under an atmosphere (`crates/content/src/look/`) → `canopy_scene::Look` → `crates/render/src/environment.rs`. Light bake `crates/render/src/bake.rs`, cached by `game/src/light_bake.rs`.
3. `Renderer::render_into` (`crates/render/src/renderer/mod.rs`): prepare (`crates/render/src/renderer/prepare.rs`), then `record_passes` (`crates/render/src/renderer/passes.rs`) in the frame graph's order (`world_frame(FrameFeatures)` in `crates/render/src/graph.rs`): Cull, Skin, Shadow, OcclusionPrepass, Occlusion, Forward, SceneCopy, Water, Simulate, Distortion, Effects, Bloom, Sight, Post, WorldUi, Minimap, Portrait, Ui. Optional passes are graph features rebuilt on world, environment, quality or mode changes.
4. World parts draw per stage from one table (`Stage::parts` in `crates/render/src/renderer/world.rs`). Encoders finish in parallel (`crates/render/src/encode.rs`); GPU time per pass in `crates/render/src/timing.rs`.
5. Shaders: `crates/render/shaders/` (one per pipeline), shared library `crates/render/shaders/lib/`, assembly and generated constants `crates/render/src/shader.rs`.

### Content loading

1. A package is a folder with `package.json`; its collections are the rows of `KINDS` (`crates/content/src/kinds.rs`). Base: `base/`; maps `base/maps/<group>/<id>.utcm`; campaigns `base/campaigns/<id>.utcc` (missions inside).
2. Layer order is one function: `kinds::match_packages(data, map)` (base, the map's campaign found from its path, the map), `kinds::layers`.
3. `Content::load` / `load_packaged` / `layered` / `from_packages` (`crates/content/src/load.rs`) read each collection (`load::elements`), `crates/content/src/registry.rs` resolves behaviour sets and checks every cross-reference, `crates/content/src/reach.rs` limits a match to what it reaches.
4. Text: `crates/content/src/text.rs` (`text/<lang>/*.json` of each package); code says keys: `msg!` in the sim (`crates/sim/src/lib.rs`), `tr!` in the game (`game/src/text.rs`).
5. Who loads: the game at boot (`game/src/data.rs`) and per match (`game/src/world.rs`); the editor's check (`crates/editor/src/checker.rs`); tools and `canopy check` through `canopy_content::sources::Sources`; the cooker through `plan::Inputs::load`.
6. Schemas come from the Rust types (`crates/content/src/schema.rs`): editor forms, MCP's `document_schema`, `docs/content-reference.md`.

### Cooking

`just cook` → `crates/cook/src/main.rs` → `cook()` (`crates/cook/src/lib.rs`): `plan::Inputs::load` + `plan::plan` (jobs: Model, Image, Tile, Data, Sound, Scenery, Effects…; no asset id named in code) → `crates/cook/src/model/`, `crates/cook/src/texture.rs` (BC7, mips in linear light), `crates/cook/src/sound.rs`, `crates/cook/src/ragdoll.rs`, `crates/cook/src/effects.rs` + `crates/cook/src/graphs.rs` → incremental cache (`crates/cook/src/cache.rs`) → `crates/assets/src/write.rs` → target/cooked/canopy.pack; `stage_documents` stages the base package for packaging. Pack types live in `crates/assets/src/format.rs`: change one, bump `FORMAT_VERSION` (no reader for old packs, D228). Inspect: `just cook --inspect <asset id>`, `just cook --stats`.

### A match online

1. Lobby: `game/src/screens/multiplayer.rs` and `game/src/screens/multiplayer/lobby.rs` → `canopy_net::Net` (`crates/net/src/net.rs`: its network thread, the lobby over HTTP) → `Net::enter(joined)` → `Session` over a room socket (`crates/net/src/link.rs`) with the outbox and confirmations (`crates/net/src/lockstep.rs`). Single player: `Session::local` with the server's commit rule in process (`crates/net/src/mailbox.rs`).
2. Wire: `crates/net/src/wire.rs` mirrors `server/src/protocol.ts` field for field (`ClientMsg`, `ServerMsg`, `PROTOCOL`, `carried`). The corpus `crates/net/tests/wire/` is read by `crates/net/tests/wire_fixtures.rs` and `server/test/wire-fixtures.test.ts` (D243).
3. Server: `server/src/host.ts` (rooms, seats, relay), `server/src/room.ts` (commit rule), `server/src/queue.ts`, `server/src/ladder/`. **The protocol is frozen (D10, D204): no message, field, action or limit changes without Jiri's agreement.**

### A map script run

1. Sources: a map package's `mission.lua` and the Lua libraries in its scripts folder (`require`), base libraries too. Compiled once a match (`sandbox::Program` in `crates/sim/src/mission/sandbox.rs`; `crates/sim/src/mission/script.rs`).
2. Every `RUN_EVERY` (4) ticks, at step 10: `mission::Runtime::step` (`crates/sim/src/mission/mod.rs`) → a fresh Lua state → the top level registers `Event.On` handlers → the run's events in order (`crates/sim/src/mission/api/events.rs`) → the scene in play (`crates/sim/src/mission/api/scene.rs`; a wait suspends the run).
3. Every call is checked against its signature in `FUNCTIONS` (`crates/sim/src/mission/spec.rs`, `crates/sim/src/mission/api/args.rs`) before its implementation in `crates/sim/src/mission/api/` runs over a draft. Changes outside the mission state are `MissionEffect`s (`crates/sim/src/mission/effect.rs`), applied only when the run succeeds (`apply`, `settle`); owner commands are `MissionEffect::Command` through `dispatch::apply`.
4. Systems feed events through `mission::record_*` (`record_damage`, `record_death`, …) as `MapEvent`s (`crates/sim/src/mission/state.rs`), only while the script listens.
5. What the player sees: `crates/sim/src/mission/view.rs` → `game/src/play/interface.rs` (the map's layouts), `game/src/play/cues.rs`, `game/src/play/shots.rs`. The maker's log: `crates/sim/src/mission/log.rs` (not saved).
6. Docs: `docs/scripting.md`; generated `docs/scripting-reference.md` and `tools/lua/canopy.lua` (`just script-docs`). Sandbox rules: D231.

### Effects and sounds

1. **Authored**: one file per effect under `base/effects/`, layers that are graphs of authoring nodes (`crates/content/src/effects/mod.rs`, `crates/fx/src/flow/`), bound to ability events by presentations, to fights by `fightEffects` in `base/rules/game.json`, to model states by `presentation.effects`.
2. **Cooked**: `crates/cook/src/graphs.rs` expands, checks (`crates/fx/src/check.rs`) and compiles (`crates/fx/src/compile.rs`) each layer to birth and update kernels, or keeps it as a CPU track (`crates/fx/src/track.rs`: Light, Mesh, Sound) → the `@effects` table (`crates/assets/src/effects.rs`).
3. **Played**: `EffectDirector::update` (`crates/scene/src/effects/mod.rs`) once a tick on the sim thread times every cue (ability events, statuses, deliveries, shells, states, scripts, fight moments) → `EffectSnapshot` in the presentation → render thread `crates/scene/src/effects/frame.rs` + `crates/scene/src/effects/graphs.rs` → `Renderer::set_effects` → Simulate pass (`crates/render/src/graph_fx.rs`) and Effects pass (`crates/render/src/effects.rs`, `crates/render/shaders/graph_parts.wgsl`).
4. **Heard**: Sound nodes name sound events (D97, `crates/content/src/sounds.rs`, category `Effect`) → `EffectDirector::take_sounds` → presentation sounds → `game/src/play/sounds.rs` → `Audio::play_event` (`crates/audio/src/audio.rs`) → `crates/audio/src/limits.rs` (voices, buses) → kira (`crates/audio/src/output.rs`). Units and buildings: `crates/scene/src/sounds.rs`; interface: `game/src/screens/sounds.rs`.
5. Editor: `crates/editor/src/graph_canvas.rs`, `crates/editor/src/node_previews.rs`, `crates/editor/src/effect_preview.rs`, `crates/render/src/graph_thumbs.rs`. Design: skill canopy-effect-design, `docs/effect-graph.md`.

### The editor

1. Opened by `canopy edit` (`just edit`) or the main menu → `Editor` (`crates/editor/src/lib.rs`): the game forwards window events, calls `Editor::run` and `Editor::paint`.
2. `Shell` (`crates/editor/src/shell.rs`): rail and workbenches (`Kind::spec` in `crates/editor/src/library.rs`), tabs (`crates/editor/src/tabs.rs`), forms from schemas (`crates/editor/src/forms.rs`), inspector.
3. Every change is a `Command`; a `Step` is one undo; the `Store` keeps edits until `Store::save` (`crates/editor/src/document.rs`; extra save work in `crates/editor/src/save_rules.rs`). After every step `crates/editor/src/checker.rs` runs the full load on a worker thread; `crates/editor/src/watch.rs` follows files on disk.
4. Agents: `TOOLS` (`crates/editor/src/tools.rs`) is read by the MCP server (`crates/editor/src/mcp.rs`, `canopy mcp`/`just mcp`), the assistant (`crates/editor/src/assistant/`) and the shell's dispatch (`serve_calls` in `crates/editor/src/shell/serve.rs`, which holds `AfterCheck` calls until the check lands). Operations users and agents share are pure step builders (`crates/editor/src/ops.rs`, `crates/editor/src/campaign/ops.rs`).
5. Maps: `Session` (`crates/editor/src/map/mod.rs`) → the block editor `crates/editor/src/world/` (tools in `crates/editor/src/world/tool.rs` `TOOLS`) → the same ground build as the game → viewports on the game renderer (`crates/editor/src/stage.rs`, `crates/editor/src/viewports.rs`).
6. Live stages use the real simulation: ability stage `crates/editor/src/encounter.rs` (`crates/sim/src/encounter.rs`), Combat Lab `crates/editor/src/lab/` (`crates/sim/src/lab.rs`, scenarios in `labs/`). Using it: skill canopy-editor; extending it: `docs/editor.md` "Extending the editor".

### Headless tools and `canopy` commands

| Command | Code | Developer recipe |
|---|---|---|
| `canopy autoplay`, `canopy watch` | `crates/headless/src/autoplay.rs`, `crates/headless/src/watch.rs`, shared `crates/headless/src/support.rs`; listed in `game/src/headless.rs` `TOOLS` | `just autoplay`, `just campaign-test`, `just map-watch` (wrappers `crates/sim/examples/autoplay.rs`, `crates/sim/examples/map_watch.rs`, profile `tools`) |
| `canopy check` | `game/src/check.rs` → `crates/sim/src/package_check.rs`, `crates/sim/src/mission/check.rs` | `just check-package` |
| `canopy replay [--verify]` | `game/src/replay/` (`game/src/replay/verify.rs`) | `just replay` |
| `canopy edit`, `canopy mcp` | `crates/editor/` | `just edit`, `just mcp` |
| `canopy shot`, `previews`, `bench-render`, `capture-screens` (feature `dev-tools`) | `game/src/tools/`, `game/src/screens/capture/` | `just shot`, `just previews`, `just bench-render`, `just capture-screens` |
| sim benches and generators | `crates/sim/examples/` (`match_bench.rs`, `lab.rs`, `script_docs.rs`, …) | `just bench-sim`, `just lab`, `just script-docs` |

Every subcommand and option is in `USAGE` (`game/src/options.rs`).

## 3. How to add…

Each list is the whole change; the compiler (exhaustive matches) and the named tests catch the rest. Commit with `just check` green.

### A player command (`Action`)

A new action is a protocol change: **Jiri's agreement first (D10)**. Recipe in `docs/server.md` "Changing the protocol"; on the Rust side:
1. `crates/sim/src/action.rs`: the variant (its JSON is the server's shape), `route` (exhaustive), `kind`, `append` if it queues, its limits in `problem`.
2. The handler of its route: `crates/sim/src/orders/command.rs`, `crates/sim/src/abilities/orders.rs`, `crates/sim/src/items/inventory.rs` or `crates/sim/src/economy/command.rs`; if units queue it, `Order::command` in `crates/sim/src/orders/mod.rs`.
3. `crates/net/src/wire.rs` `carried`; `server/src/protocol.ts` `actionSchema`; cases at every limit in `crates/net/tests/wire/actions.json`.
4. The game issues it: `game/src/play/orders.rs`; a card command also needs its verb or override (`game/src/play/card.rs`, `base/rules/commands.json`) and a key (`game/src/settings/keys.rs` `KEYS`).
5. Refusals are message keys in `base/text/en/messages.json`.
6. Tests: a scenario in `crates/sim/tests/<area>_*.rs`; `cargo test -p canopy-net`; `npm test` in `server/`.

### A stat-modifier key or a unit stat

Modifier key (statuses, items, research and script bonuses all carry it):
1. One row in `modifier_keys!` (`crates/content/src/items.rs`): `Variant field "jsonName": type`. It generates content's `ItemModifiers`/`ModifierKey` and the sim's `Modifiers`/`Key` (`crates/sim/src/abilities/library.rs`); `stats::each_modifier` folds every source.
2. Read it where it acts: `crates/sim/src/stats.rs` (`Stats::of_profile`, or a function beside `cast_range`) or the system, through `stats::total`.
3. Scripts see it by name (`Item.GetInfo`, `crates/sim/src/mission/api/gear.rs`) with no change; show it in the HUD if players should (`game/src/play/hud.rs`).
4. `just script-docs`; a test of its effect (`crates/sim/tests/items_effects.rs`, `crates/sim/tests/abilities_statuses.rs`); the JSON-name test in `crates/content/src/items.rs` runs over every row.

Definition field (a unit's own number): the field in `crates/content/src/game.rs` (schema follows), its rule in `crates/content/src/registry.rs`, its compiled form in `crates/sim/src/catalog.rs` (simulation units, D4), its use; `just script-docs`; the skill canopy-definitions.

### An ability operation

1. `crates/content/src/abilities/operations.rs`: the `Effect` variant and its settings; its validation in `crates/content/src/abilities/rules.rs`.
2. `crates/sim/src/abilities/program.rs` `traits`: its event and whether zero applied is silent (exhaustive).
3. Its application in `crates/sim/src/abilities/status_ops.rs` (statuses, pools) or `crates/sim/src/abilities/world_ops.rs` (the world).
4. What computer casters value it at: `crates/sim/src/abilities/ai.rs`.
5. Tests: `crates/sim/tests/abilities_operations.rs` with its own fixture (`crates/sim/tests/abilities_fixture/`). Then `just script-docs` and the skill canopy-abilities (its tagged JSON examples are parsed by `crates/content/tests/skills.rs`).

### A script API function or event

Function:
1. A row of `FUNCTIONS` in `crates/sim/src/mission/spec.rs`: `f(name, step, args, returns, doc, implementation)`. The step (`Read`, `Change`, `Show`, `Move`, `Line`, `Wait`) decides its place in scenes; the signature is checked before the call.
2. The implementation `fn(api: &mut Api, a: &Args) -> Reply` in the area's file under `crates/sim/src/mission/api/`. Reads of other systems go through `Systems` (`crates/sim/src/mission/systems.rs`); changes to the world are `MissionEffect`s (`crates/sim/src/mission/effect.rs`, applied in `apply`/`settle`).
3. `just script-docs` (reference and Lua annotations); a test in `crates/sim/tests/script_api.rs` (its `the_generated_reference_is_current` fails until the docs are regenerated).
4. A new concept gets a section in `docs/scripting.md`; skills that script (canopy-scenes, canopy-campaign) if they use it.

Event:
1. `spec::Event`: the variant, `ALL`, `name`, `payload` (`crates/sim/src/mission/spec.rs`).
2. A `MapEvent` and its `MapEvent::kind` arm (`crates/sim/src/mission/state.rs`); its payload in `crates/sim/src/mission/api/events.rs`.
3. A `record_*` function in `crates/sim/src/mission/mod.rs` that returns early unless the script listens, called by the system where it happens.
4. `just script-docs`; a test in `crates/sim/tests/script_api.rs`.

### A document kind (content collection)

1. The `Collection` const in `kinds::collections` and its row in `KINDS` (`crates/content/src/kinds.rs`), with its schema function in `crates/content/src/schema.rs`.
2. Its reader into `Content` (`crates/content/src/load.rs`, `load::elements`) or a module of its own (as `crates/content/src/look/weather.rs`); cross-references in `crates/content/src/registry.rs`; `crates/content/src/reach.rs` if matches load only what they reach.
3. If it has runtime output, its cook job in `crates/cook/src/plan.rs`; if the editor shows it as a workbench, a `Kind` in `crates/editor/src/library.rs`.
4. `just script-docs` (content reference); tests in `crates/content/tests/`; `docs/packages.md` and the skill canopy-packages.

### A network message

**Protocol change: Jiri's agreement first.** `docs/server.md` "Changing the protocol" is the checklist (client message, server message, action, every pass). In short: the variant in `crates/net/src/wire.rs` (field order is the JSON key order) and its `Session` method or `receive` branch; the member in `server/src/protocol.ts` and its branch in `server/src/host.ts`; the exact text in `crates/net/tests/wire/client.jsonl` or `crates/net/tests/wire/server.jsonl`; `PROTOCOL` on both sides. Never change: existing message shapes, key order, limits, `PROTOCOL` without a pass, or the quirks listed in the `crates/net/src/wire.rs` header.

### A render pass or a world part

Pass:
1. `PassId` variant and `name` (`crates/render/src/graph.rs`); its place, encoder and resources in `world_frame` (a `FrameFeatures` flag if optional). `FrameGraph::new` refuses a read nothing wrote.
2. Its recorder: an arm of `record_pass` (`crates/render/src/renderer/passes.rs`); its preparation in `crates/render/src/renderer/prepare.rs`.
3. Its shader in `crates/render/shaders/` (shared code in `crates/render/shaders/lib/`, constants generated by `crates/render/src/shader.rs`). WebGPU limits only (D2, `crates/render/src/device.rs`).
4. Tests: `graph.rs`'s own tests, `crates/render/tests/headless.rs`; timing shows in `just bench-render` and Tracy.

World part (new kind of geometry), per the header of `crates/render/src/renderer/world.rs`: a field of `World` and `WorldGpu`, its build in `WorldUploader::build`, a `Part` variant (and `Part::ALL`, `WorldGpu::part`), its place in `Stage::parts`, an `impl WorldPart` (bytes, draw per stage), its per-frame preparation in `crates/render/src/renderer/prepare.rs`; the scene fills the field (`crates/scene/src/lib.rs`). A visible change is Jiri's call: bring captures.

### An effect graph node

1. An authoring node: a row of `NODES` (`crates/fx/src/flow/nodes.rs`: settings and defaults) and its expansion in the file of its group (`crates/fx/src/flow/spawn.rs`, `motion.rs`, `appearance.rs`, `events.rs`, `draw.rs`) into primitives.
2. A primitive: a row of `crates/fx/src/catalogue.rs` (pins, what it varies with, WGSL template), helpers in `crates/fx/src/wgsl/prelude.wgsl`. A CPU-played sink goes in `crates/fx/src/track.rs`.
3. If the particle record or drawing changes: `crates/render/src/graph_fx.rs`, `crates/render/shaders/graph_parts.wgsl`, `crates/render/shaders/lib/parts.wgsl`.
4. The editor's palette and forms read the tables; nothing to add there. Tests in the fx modules (check, compile); `docs/effect-graph.md`; the skill canopy-effect-design.

### A sound category

1. `SoundCategory` and its distance defaults (`crates/content/src/sounds.rs`).
2. Its `Category`, voice limits and `Bus` (`crates/audio/src/limits.rs`, `crates/audio/src/settings.rs`).
3. Who plays it (scene, `game/src/play/sounds.rs`, `game/src/screens/sounds.rs`).
4. Tests: `crates/audio/tests/sounds.rs`, `crates/audio/tests/headless.rs`; `docs/audio.md`, the skill canopy-sounds.

### An editor tool (MCP and assistant) or operation

1. A row of `TOOLS` (`crates/editor/src/tools.rs`) with `now!` or `later!`: name, group, timing (`Now`, `AfterCheck` when the answer depends on the latest check, `Later` for threads), approval, description, the arguments' `JsonSchema` struct beside the feature, the answer (a `Shell` method). MCP's list, the assistant and `serve_calls` read the row.
2. An operation users also perform from a dialog: a pure step builder in `crates/editor/src/ops.rs` or `crates/editor/src/campaign/ops.rs`, called by both.
3. A map tool: a row of `crates/editor/src/world/tool.rs` `TOOLS`, a `BlockTool` variant, hooks in its own module.
4. Tests: `every_tool_has_its_own_name_and_an_object_schema` (`crates/editor/src/tools.rs`), a headless test beside the answer (`crates/editor/src/shell/serve.rs` has examples), a flow in the editor-ui harness (`game/src/screens/capture/ui/`) for UI. Document it in the skill canopy-editor.

### A headless tool option

1. Its line in the tool's `USAGE` and its arm in the argument loop (`crates/headless/src/autoplay.rs` or `crates/headless/src/watch.rs`); options every tool shares (`--data`, `--package`) live in `crates/headless/src/support.rs`.
2. A new tool: a module in `crates/headless/src/` with `run(args, data, files) -> ExitCode`, a row in `game/src/headless.rs` `TOOLS`, its line in `USAGE` (`game/src/options.rs`), a wrapper in `crates/sim/examples/` and a `justfile` recipe on `--profile tools`.
3. Docs: `docs/campaign.md` ("Autoplay", "Watching one headless").

### A UI screen action

1. The action name `<prefix>.<name>` on a node in the screen's layout (`config/ui/layouts/<screen>.json`); text from `base/text/en/`, snappy (D112).
2. A variant of the screen's `Act` and its `Act::parse` arm (`game/src/screens/<screen>.rs`), handled in that module's `impl Game`. A new prefix or screen: `Named::parse` in `game/src/screens/mod.rs`, the flow in `game/src/screens/flow.rs`.
3. Tests: `every_screen_action_of_the_layouts_has_its_screen` (`game/src/screens/mod.rs`), flow tests in `game/src/screens/flow.rs`; look with `just capture-screens --out <dir> --only <group>`.

In-match HUD buttons are the play module's (`game/src/play/hud.rs`, `game/src/play/card.rs`), not the screens'.

### A test

| Where | How |
|---|---|
| Simulation | a file in `crates/sim/tests/` **and** its `mod` line in `crates/sim/tests/main.rs` (one binary, D241; `every_test_file_is_a_module` fails otherwise). Run: `cargo test -p canopy-sim --test sim <file>::`. Content from an area fixture (`crates/sim/tests/*_fixture/`) or the shipped maps (`crates/sim/tests/shipped/`) |
| Content and other crates | the crate's tests folder, or inline `#[cfg(test)]`; test-owned data through `canopy_content::testing` (`crates/content/src/testing.rs`, feature `testing`) |
| Game | inline; a scripted match with real input in `game/src/play/tests.rs`; replays in `game/src/replay/tests.rs`; screen flow in `game/src/screens/flow.rs` |
| Renderer | `crates/render/tests/headless.rs` (one shared device) |
| Protocol | the corpus `crates/net/tests/wire/` (both sides) |

Test behaviour that matters: broad scenarios, determinism, real algorithms. No shipped content ids in fixtures, no incidental numbers, no duplicates.

## 4. Invariants and where they are held

| Invariant | What it means in code | Enforced by |
|---|---|---|
| Determinism (D4, D231) | integers in state; transcendentals from `crates/sim/src/math.rs` (libm); no `HashMap`/`HashSet`; one seeded generator (`State::random_below`); parallel work merged in order; Lua maths from libm, no `^` | `crates/sim/clippy.toml`; `crates/sim/tests/determinism.rs` and the `*_determinism.rs` tests; the match_bench digests; `canopy replay --verify`; the sandbox's compile check |
| Portability (D1, D6) | nothing macOS-only; every path through `game/src/paths.rs` | review; `just check` builds with and without `dev-tools` |
| WebGPU baseline (D2) | default limits; optional features with a fallback | `crates/render/src/device.rs` |
| Layering | sim pure, render without sim, scene the bridge | the crates' `Cargo.toml` |
| No content ids in code | content is input; tests own their data | review; fixtures in `crates/sim/tests/`, `crates/content/src/testing.rs` |
| Game text (D96, D112) | player text is keys in the text library, short and snappy | `crates/sim/tests/text_keys.rs` (every key the sim names exists); review for tone |
| One implementation per idea (D228–D242) | one table each: `KINDS`, `modifier_keys!`, `traits`, `FUNCTIONS`, editor `TOOLS`, map `TOOLS`, `PassId`/`Stage::parts`, `Action::route`, `KEYS`, `Named` | exhaustive matches; guard tests named above |
| No backward compatibility (D228) | no migrations, no readers of old formats; delete what nothing uses | review |
| Frozen protocol (D10, D243) | the wire matches `server/src/protocol.ts` | `crates/net/tests/wire_fixtures.rs`, `server/test/wire-fixtures.test.ts` |
| Generated docs current | reference, Lua annotations, content reference | `the_generated_reference_is_current` in `crates/sim/tests/script_api.rs` |
| Skills match the formats | a skill's tagged JSON examples parse as their kind | `crates/content/tests/skills.rs` |
| Measure | `tracing` spans on anything that costs time | Tracy (`just profile`) |

## 5. Proving a change

| Check | Command | When |
|---|---|---|
| The gate | `just check` (tidy, fmt, clippy with and without `dev-tools`, server checks, every test) | before every commit |
| One area | `cargo test -p canopy-<crate>`; `cargo test -p canopy-sim --test sim <file>::`; `cargo clippy -p canopy-<crate> --all-targets -- -D warnings` | while working |
| Simulation unchanged | `cargo run -q --release -p canopy-sim --example match_bench -- --data . --no-spans` with `--map test-match --crowd 50 --ticks 1600`, `--map test-match --ai 2 --ticks 6000`, `--map silver-lake --ai 2 --ticks 6000 --races ants,beetles`, `--map defense-of-the-forest --ai 4 --ticks 6000`: the `fingerprints` and `digest` lines must equal the same runs before the change | any sim, content or AI change meant to change nothing; a change meant to change play names the commit that moves a digest and why |
| Pack unchanged | `just cook`, then `shasum -a 256` of the pack in target/cooked | cooker, asset or content changes |
| Campaign wins | `just campaign-test` | sim, script, AI or campaign content changes |
| A map plays | `just map-watch --map <id> --minutes 10`; `just check-package <path>` | map, script or AI changes |
| Replays | `just replay <file.utcr> --verify` | sim or replay changes |
| Screens and editor | `just capture-screens --out <dir>`; `--only editor-ui` (the editor's click-through; `CANOPY_UI_FLOWS=a,b` for some flows) | UI and editor changes |
| Pictures | `just shot --map <id> --camera <x,z,zoom> --out <png>` | anything visible: side-by-side captures for Jiri |
| Cost | `just bench-sim`; `just bench-render --label before`, then after; `just profile` with Tracy | anything on a hot path; the reference machine is a base M1 |

Never run `ai_duels` unless Jiri asks (10+ minutes). Build only in your own worktree's target folder; a new worktree runs `just worktree-prime` first.

## 6. Where the design lives

| Area | Doc | Skill |
|---|---|---|
| Simulation, tick steps, numbers, saves | `docs/simulation.md` | — |
| Renderer, frame graph, captures | `docs/renderer.md` | — |
| UI toolkit and screens | `docs/ui.md`, `docs/play.md` | — |
| Audio and sound events | `docs/audio.md` | canopy-sounds |
| Match server and protocol | `docs/server.md` | — |
| Editor | `docs/editor.md` | canopy-editor |
| Map scripts | `docs/scripting.md`, `docs/scripting-reference.md` | canopy-scenes, canopy-campaign |
| Packages and formats | `docs/packages.md`, `docs/content-reference.md` | canopy-packages, canopy-definitions, canopy-maps, canopy-assets |
| Abilities and effects | `docs/effect-graph.md` | canopy-abilities, canopy-effect-design |
| Campaigns and headless play | `docs/campaign.md` | canopy-campaign |
| Releases | `docs/releases.md` | release-new-version |
| Why anything is as it is | `docs/decisions.md` (grep the D-number) | — |
