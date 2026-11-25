# Repository structure

The overview. Where each system lives in detail, the flows end to end and how to add each kind of thing: the skill [canopy-codebase](../.claude/skills/canopy-codebase/SKILL.md) and its [module index](../.claude/skills/canopy-codebase/modules.md).

```
UnderTheCanopy/
├─ Cargo.toml          Rust workspace (crates/*, game)
├─ justfile            every command: just play | edit | cook | check | autoplay | bench-sim | shot | …
├─ AGENTS.md           rules for anyone changing this repository
├─ crates/             the libraries, named canopy-*
├─ game/               the executable `canopy`: window, screens, the match, its simulation thread,
│                      replays, updater, the command line; developer tools behind feature `dev-tools`
├─ server/             the match server, TypeScript on node: lobby, rooms, lockstep relay (docs/server.md)
├─ base/               the base package: all game content, its art and its maps
├─ config/             engine settings owned here: player colours, the UI's theme, layouts and fonts
├─ labs/               the Combat Lab's scenarios: development files, never shipped
├─ art/                inputs of the image-generation tooling (styles)
├─ releases/           the release log, gallery media and the release host's identifiers (D43)
├─ tools/              authoring scripts (Python, shell); tools/lua holds the generated Lua annotations
├─ docs/               plan, decisions, design per area; reference/ describes the old game
└─ .claude/skills/     agent skills: content formats (canopy-*), the codebase, releases
```

## Crates

| Crate | What |
|---|---|
| `crates/colour` | `#rrggbb` and the sRGB curve, the same bits on every platform |
| `crates/tls` | the one TLS setup for every HTTPS and WSS client |
| `crates/fx` | effect graphs: nodes, checking, compiling to GPU kernels (D113) |
| `crates/content` | packages, document kinds, loading and layering, validation, schemas, text (D53) |
| `crates/sim` | the deterministic simulation: rules, AI, map scripts (docs/simulation.md) |
| `crates/headless` | the headless tools: `canopy autoplay`, `canopy watch` |
| `crates/assets` | the runtime pack's format, reader and writer |
| `crates/cook` | asset folders → the runtime pack (`just cook`) |
| `crates/ui` | the HUD and menu toolkit (docs/ui.md) |
| `crates/render` | the wgpu renderer over plain data (docs/renderer.md) |
| `crates/scene` | the only bridge from the simulation and maps to the renderer |
| `crates/audio` | sound events played: positional sound, voices, music (docs/audio.md) |
| `crates/net` | the match server's client and its frozen protocol (docs/server.md) |
| `crates/editor` | the editor the game opens as a mode, with its MCP server (docs/editor.md) |
| `crates/release`, `crates/release-tool` | release log, update feed, signatures; `just release-*` (docs/releases.md) |

## Dependency rules

- Crates never depend on `game/`.
- `canopy-sim` depends only on `canopy-content`: no I/O, no clocks, threads only for independent work merged in a fixed order (D4, D116). `crates/sim/clippy.toml` bans unordered containers and the platform's transcendental functions.
- `canopy-render` never sees simulation types; `canopy-scene` is the only bridge. The renderer reads content's looks, which are data (D240).
- Content is always passed in. No code names a shipped content id; tests own their data.
- The game finds every file through `game/src/paths.rs`; tools through `crates/content/src/sources.rs`.

## Data

All content is in packages (docs/packages.md, D53): the base game in `base/`, maps as `base/maps/<group>/<id>.utcm`, campaigns as `base/campaigns/<id>.utcc`. The skills canopy-packages, canopy-definitions, canopy-abilities, canopy-assets and canopy-maps describe the formats; `docs/content-reference.md` lists every field (generated, `just script-docs`).

Art files (glb, images, `.blend` sources) are in Git LFS; documents and map grids stay in plain git. `just cook` turns the asset folders and map previews into the runtime pack (target/cooked/canopy.pack, D26) and stages the base package's documents beside it for packaging; cooked output is never committed. Players' maps live in the user folder; replays in `Under the Canopy/Replays` in their documents (D60).

## Tests

Unit tests inline; integration tests in each crate's tests folder. The simulation's are one test binary: every file in `crates/sim/tests/` is a module declared in `crates/sim/tests/main.rs` (D241); run one with `cargo test -p canopy-sim --test sim <file>::`. Fixtures are test-owned, never shipped content. `just check` (format, clippy with warnings denied, the server's checks, every test) passes before every commit; there is no CI (D50). Its tests run through `just test`: cargo-nextest (`cargo install cargo-nextest --locked`) runs every test in its own process, the tests of all binaries in one pool, the longest first (`.config/nextest.toml`), then plain `cargo test` filtered to the doctests (`cargo test --doc` would run rustdoc over every library, ignoring `doctest = false`); `just test <filter>` or `just test -E '<filterset>'` runs some. A fixture held in a `static` is loaded once per process: once a binary under `cargo test`, once a test under nextest.
