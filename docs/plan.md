# Plan

Agreed with Jiri, 2026-10-14.

## Phase 1: the game, rebuilt in Rust

Rebuild the existing game natively. **Gameplay behaves the same** (rules, numbers, AI, controls, the multiplayer protocol); **nothing is translated 1:1**. Every system is redesigned for the best performance we can reach, rendering above all. The old TypeScript game is the behaviour specification and the visual reference, not a source of code.

Phase 1 runs on Apple Silicon Macs with `just play` and `just package`. The code stays portable, but nothing builds or tests Windows for now (no CI, D50).

### Targets

- Reliable 60 FPS. Worst case: 8 players with about 50 units each (~400 units). Fights are realistically smaller; an all-in brawl of every army is best effort.
- Reference machine: base M1 (7-core GPU). No Intel Macs.
- Build the fastest thing we can, then set budgets from measurements.

### Milestones

Status: all done (M0–M2 2026-10-14, M3–M5 2026-10-15; [status](status.md)). The parity checklist has no missing rows; the few partial ones are under [What remains](#what-remains).

**M0. Repository.** Cargo workspace, `just`, CI on macOS and Windows (format, lint, test, package), a window on Metal and DX12, the platform layer (data and user folders, DPI, present modes), Tracy profiling. Data mirrored from the old repository; docs, plan and decision log.

**M1. Content.** `canopy-content` reads and validates all of today's data in its current formats (`content/game.json`, ability and effect folders, `assets/` publication registry and manifest, `.utcmap`). Produces a parity report: every definition kind, ability operation and effect primitive the data uses.

**M2. Simulation, headless.** `canopy-sim`: movement and pathing, combat, abilities and effects, items, heroes and experience, settlement and economy, construction, neutral camps, vision and fog, AI, victory, save state, and Lua scenario scripting. Deterministic from day one. Scenario tests from the old game's behaviour checklist with test-owned fixtures; replay-hash tests; a full AI-versus-AI match headless.

**M3. Watching a match.** `canopy-cook`, `canopy-assets`, `canopy-render`, `canopy-scene`: terrain, water (ripples carried over), animated units, buildings, scenery, effects, fog of war, selection and health visuals, following [the renderer design](renderer.md). Spectate an AI match. The renderer's open questions are decided with Jiri at the start of M3.

**M4. Playable game.** Camera, input, selection, orders, order queue, control groups, command feedback; HUD (command card, hero bar, tooltips, minimap); audio; main menu, skirmish setup, race and hero select, map picker, campaign screen and mission HUD, loading screen, game menu, match result; save and load; settings (graphics, audio, HUD, key bindings); egui debug overlay.

**M5. Multiplayer.** `canopy-net`: a client for the existing match server and its frozen protocol (lobby, rooms, chat, lockstep, latency, disconnects, observers), tested against recorded sessions.

Phase 1 is done when the parity checklist against the old game is complete.

### Working together

- Jiri decides everything that is seen or felt: lighting, water, fog, grading, camera and input feel, and every performance-versus-quality trade-off. Visual choices come with side-by-side captures and a recommendation.
- Technical decisions that change neither look nor behaviour are made by the implementer and recorded in [decisions](decisions.md).
- Each milestone starts with its open questions.

## Data

All content is in packages ([packages](packages.md), D53), the base game in `base/`. The old TypeScript editors no longer read it. It is edited in the native editor (`just edit`; agents through its MCP server, `just mcp`) or as files, by hand or by agents with the `canopy-*` skills.

## The old repository

`settlers-web` (`../Settlers 3 Web`) stays runnable and is the reference for behaviour and looks. It no longer holds data, its editors no longer read this repository's content (D53), and the match server moved to `server/` (D48). Nothing is copied from its code; read or run it to answer "what does the game do here".

## Phase 2: one editor, and players' content

Agreed with Jiri, 2026-10-16. One native Rust editor shipped inside the game, used by us to author the game itself (directly and by agents through MCP) and given to players for their own maps and mods. The base game becomes the bottom layer of the same package format players use (as in StarCraft II and Factorio).

**Working rule: every milestone starts with a deep design discussion with Jiri, and no code is written for it until that discussion is settled.** The milestones below are candidates, not commitments; their scope changes as each is discussed. Old editors are not ported: each editor is designed again from the ground up. The spell editor is the exception, and its design carries over largely as it is.

| Candidate | Scope to discuss |
|---|---|
| **M0. Data layer** (done, D53) | Packages and layering (base, campaign, map; mods later), one file per definition, overrides and inheritance, schemas from the Rust types, the asset registry, the map format, user folders, content identity, migration of today's data. |
| **M1. Editor shell** (done, docs/editor.md) | One editor inside the game for the repository's base package: the rail, tabs, forms from schemas, one undo history, the loader's check, files followed on disk, MCP (and `canopy mcp`), the viewport on the game renderer, Test in game. |
| **M2. Data editors** (done, docs/editor.md) | Overviews for units and heroes, buildings, items, abilities and effects, races; links between them with Back and Forward; abilities cast on test targets on the Stage (the encounter) or tried in a test match. |
| **M3. Map editor** (done, docs/editor.md) | Warcraft III-style brushes (raise, lower, flatten, smooth, cliff, ramp, paint, water, trees, props), amber sites, camps and starts by click, new maps, the check of playability and army reachability, Test in game with unsaved edits, MCP map tools; Amberleaf Crossing authored with them. Landform objects, symmetry tools and new ground cover wait (decided 2026-10-16). |
| **M4. Asset editor** (done, review; docs/editor.md) | An asset's overview (files, animations played in the preview, users), import of models and images (MCP too), cooking from the editor, unused assets and deleting an asset with its folder. |
| M5. Players' content (deferred) | Custom maps in the game, packaged maps, map transfer in multiplayer, the Lua sandbox audit. Waits until the game is well established (Jiri, 2026-10-17); so do user scripts. |
| M6. Retire the old repository | |
| M7. Atmosphere workbench (built 2026-11-08, D124, review) | An editor section for atmospheres (D118): New, Clone and Derive (differences only, like a biome's `base`); a stage of any map or bench with units; authored by moods (Night, Dawn, Day, Dusk, or one Static mood for caves with a frozen clock) whose values interpolate over draggable transitions with optional extra keys, as Warcraft III's day/night rigs do (about 8 linear keys a day); smart tools: match a reference screenshot (fit sun, ambient, fog and black level), eyedropper, scopes (black level, light-pool peaks, saturation), links (fog follows ambient, unit light follows sun), a four-hour preview, A/B and before/after; a light layer in the map editor in the same milestone (every placed light with its reach, edit one or many, the sun alike, a budget overlay); MCP tools for agents. Weather and water tint per atmosphere wait for the proper water shader. Built 2026-11-08 at Jiri's word (D124) with Warcraft III's 43 lighting environments as starting atmospheres. |
| M8. Smooth ground height (direction agreed 2026-11-07, design to settle) | Jiri: "the smooth ground height is the correct call". Warcraft III's split: blocks keep every rule (levels, vision, high ground, ramps, the building grid); a walkable ground height within a level shapes hills, slopes and hollows for the surface and the look, as Warcraft's raise/lower/smooth brushes do, so the Reforged mine's slopes import as slopes instead of stairs of cliffs. Painted ground layers (a few curated per biome, over the generated ground) come after, once heights are in. |

AI stays code, not data: it should read the game data and react to what the opponent does rather than follow fixed unit lists, and custom races later bring their own AI as an included Lua script. Built beyond the candidates: the Warcraft III map importer (2026-10-17, docs/editor.md) with twelve imported maps, and playable areas with a border (D56). Deferred: the match server in Rust (it works as TypeScript in `server/`, D48), Steam integration.

## What remains

Updated 2026-10-17. Players' content and user scripts are left out until the game is well established.

**Editor**

- **The ability encounter in the editor** (done 2026-10-17, review; docs/editor.md): an ability's Stage view casts it on test targets in the editor's own viewport with the real simulation, as the old spell studio's stage did, with its timeline, events and seeking by replay; MCP `encounter` runs the same take headless. Try it (a full test match) stays.
- **The assistant**: the sidebar that calls the Claude API over every editor (M1 left room for it).
- **Map editor, waiting by decision (2026-10-16)**: landform objects, symmetry tools, new ground cover (moving grass, decals, foliage).
- **Asset editor, left to the art pipeline**: retargeting animations, editing materials and team colour masks, generating art.
- **Campaigns** (designed, D85, [campaign](campaign.md)): linear campaigns of steps, carried heroes, tech per mission with its graph, the campaign and loading screens, and a campaign AI.

**Game**

- **Replays (0.3.7): built** (D60, [ui §Replays](ui.md#replays)). Every match recorded, Save replay on the result, Last match kept, the Replays screen from Skirmish, the viewer with timeline, speeds, vision and statistics, out of sync notices, feedback attaching the replay and a save, `canopy replay --verify`. Waiting for Jiri's look (review: visible) and for a mission map to play a mission's replay back.
- **Submit feedback (0.3.7): built, waiting for the host's setup** (D59, [ui §Submit feedback](ui.md#submit-feedback), [server §Feedback](server.md#feedback)). The game and the server are done. Reports wait (in the players' games until the server is deployed, then in its spool) until Jiri creates the token, writes `/etc/canopy-matchhost/feedback.env` and runs `just server-deploy` ([setup](server.md#setting-up-feedback-on-the-host)). Then: a multi-line description field in `canopy-ui`, and perhaps letting players leave the screenshot out.
- **Reviews**: decisions marked "review" in [decisions](decisions.md) wait for Jiri, those he will see or feel first: D51 movement steering, D57 wedged bodies stepping free, D44–D46 foundations, tree picking and damage effects, D56's framing of a map's border, the editor's M2 and M4 calls, and D60's replays (the viewer's look, Last match, the keyframes' memory budget).
- **Partial parity rows** ([parity](parity.md)): menu background shafts and smoke, debug navigation overlays, Uproot's models looking lighter than in the old game.
- **Art issues** the cooker reports ([art issues](art-issues.md)): foliage without wind nodes, trees without declared animation states, the team colour mask convention.
- **Maps**: more authored maps; maps reach 2048 cells per side (D117).
- **Load time**: each computer player builds its own navigation meshes when a match loads (about 0.25 s each; 2 s for eight on Twilight Ruins). Players with the same knowledge could share them.

**Later**

- Players' content and the Lua sandbox audit (phase 2 M5), Steam, Windows (D8, D50), the match server in Rust (D48), retiring the old repository (phase 2 M6).
