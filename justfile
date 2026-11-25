# Under the Canopy. Run `just` to list recipes.

set windows-shell := ["pwsh", "-NoLogo", "-Command"]

package_format := if os() == "macos" { "app" } else { "nsis" }

default:
    @just --list

# Run the game against the repository's data (cooks first; a no-op when up to date)
play *args: cook
    cargo run -p canopy -- --data "{{justfile_directory()}}" {{args}}

# Open the editor (docs/editor.md)
edit *args: cook
    cargo run -p canopy -- edit --data "{{justfile_directory()}}" {{args}}

# The editor's MCP server without a window, for agents (docs/editor.md)
mcp *args:
    cargo run -p canopy -- mcp --data "{{justfile_directory()}}" {{args}}

# Watch a replay (`just replay <file.utcr>`), or check one headless with `--verify`: plays it to the end, checks its fingerprints and outcome, times seeks (docs/ui.md, Replays)
replay *args: cook
    cargo run -q --release -p canopy -- replay --data "{{justfile_directory()}}" {{args}}

# The map panel's pictures (D176): everything it places or paints rendered on a zinc stage into base/previews; `just previews patch scatter` for some kinds, `--missing` for only what has none
previews *args: cook
    cargo run -q --release -p canopy --features dev-tools -- previews --data "{{justfile_directory()}}" {{args}}

# Render one view offscreen to a PNG: `just shot --map <id> --camera <x,z,zoom[,yaw]> --out <png>` (see docs/renderer.md, "Reference captures")
shot *args: cook
    cargo run -q --release -p canopy --features dev-tools -- shot --data "{{justfile_directory()}}" {{args}}

# GPU benchmark over fixed scenes at 1080p and 2560×1600 (per-pass submit-to-idle, draws, triangles, CPU): `just bench-render [--label before] [--scenes crowd] [--preset medium]` (docs/renderer.md §9)
bench-render *args: cook
    cargo run -q --release -p canopy --features dev-tools -- bench-render --data "{{justfile_directory()}}" {{args}}

# Capture the game's screens offscreen into a folder, or run one group: the editor's end-to-end harness (`--only editor-ui`), a benchmark (`--only editor-bench`), … (docs/ui.md, Captures)
capture-screens *args: cook
    cargo run -q --release -p canopy --features dev-tools -- capture-screens --data "{{justfile_directory()}}" {{args}}

# Run an optimised build with Tracy profiling (connect the Tracy app)
profile *args: cook
    cargo run -p canopy --profile profiling --features profile -- --data "{{justfile_directory()}}" --no-vsync {{args}}

# Run combat lab scenarios headless and print what they measured: `just lab` (all of labs/), `just lab choke-100 crossing`, `--json` (docs/editor.md, The Combat Lab)
lab *args:
    cargo run -q --profile tools -p canopy-sim --example lab -- --data "{{justfile_directory()}}" {{args}}

# Simulation cost of a real match per tick and per step: `just bench-sim` (a crowd battle of 50 a player on test-match), or e.g. `just bench-sim --map test-match --ai 2 --ticks 4000`
bench-sim *args="--map test-match --crowd 50 --ticks 1600":
    cargo run -q --release -p canopy-sim --example match_bench -- --data "{{justfile_directory()}}" {{args}}

# Play a mission headless with its autoplay plan (docs/campaign.md, Autoplay; the shipped game's `canopy autoplay`): `just autoplay <mission id or .utcm path> [--seed n] [--talk] [--verify] [--json]`, a whole campaign with `--campaign <id or .utcc>`, packages outside base/ with `--package <path>`; `--help`
autoplay *args:
    cargo run -q --profile tools -p canopy-sim --example autoplay -- --data "{{justfile_directory()}}" {{args}}

# Every shipped mission's autoplay plan must win, the missions side by side (under a minute; not part of `just check`)
campaign-test *args:
    cargo run -q --profile tools -p canopy-sim --example autoplay -- --data "{{justfile_directory()}}" --all --verify {{args}}

# Watch a map play itself headless, a computer in every seat (the shipped game's `canopy watch`): `just map-watch --map <id or .utcm path> [--minutes 20] [--seats 8] [--seed 2] [--json]` (docs/campaign.md, Watching one headless); `--help`
map-watch *args:
    cargo run -q --profile tools -p canopy-sim --example map_watch -- --data "{{justfile_directory()}}" {{args}}

# Check a map or campaign package as the game loads it, without playing (`canopy check`, docs/scripting.md, Checking): `just check-package <.utcm or .utcc path, or id> [--routes]`
check-package *args:
    cargo run -q -p canopy -- check --data "{{justfile_directory()}}" {{args}}

# The map script reference (docs/scripting-reference.md) and the editor's Lua annotations (tools/lua/canopy.lua), from the API's spec; the content field reference (docs/content-reference.md), from the content schemas
script-docs:
    cd "{{justfile_directory()}}" && cargo run -q -p canopy-sim --example script_docs

# Cook published assets into target/cooked/canopy.pack; `just cook --inspect <asset id>` shows one, `--stats` the whole pack
cook *args:
    cargo run -q -p canopy-cook -- --data "{{justfile_directory()}}" --out "{{justfile_directory()}}/target/cooked" {{args}}

# The gate before every commit (no CI, D50): formatting, lints, tests, the match server
check: tidy
    cargo fmt --all --check
    cargo clippy --workspace --all-targets --features canopy/dev-tools -- -D warnings
    cargo clippy -p canopy --all-targets -- -D warnings
    if [ -d server/node_modules ]; then cd server && npm run -s check && npm test --silent; fi
    "{{just_executable()}}" test

# Every test: cargo-nextest runs all binaries' tests in one pool (.config/nextest.toml), then cargo the doctests. With arguments, nextest alone with them: `just test determinism::`, `just test -E 'package(canopy-sim)'`
[unix]
[positional-arguments]
test *args: nextest
    #!/bin/sh
    cd "{{justfile_directory()}}"
    cargo nextest run --workspace --features canopy/dev-tools "$@" || exit 1
    [ $# -eq 0 ] || exit 0
    # Nextest runs no doctests, and `cargo test --doc` takes 15-50 s to run rustdoc over every
    # library, ignoring `doctest = false`. Plain `cargo test` honours the flag; the filter keeps
    # only doctests, whose names hold " - " (no test function's name can).
    docs=$(mktemp)
    cargo test --workspace --features canopy/dev-tools -- ' - ' > "$docs" 2>&1; status=$?
    if [ $status -ne 0 ]; then cat "$docs"; else grep -h '^test result' "$docs" | awk '{p += $4; i += $8} END {print "Doctests: " p " passed, " i " ignored"}'; fi
    rm -f "$docs"
    exit $status

[windows]
test *args: nextest
    cargo nextest run --workspace --features canopy/dev-tools {{args}}; if ($LASTEXITCODE) { exit 1 }; if (-not "{{args}}") { cargo test --workspace --features canopy/dev-tools -- ' - ' }

# The test runner `just test` and `just check` use
[private]
[unix]
nextest:
    @cargo nextest --version > /dev/null 2>&1 || { echo "cargo-nextest is missing; install it with: cargo install cargo-nextest --locked"; exit 1; }

[private]
[windows]
nextest:
    @cargo nextest --version *> $null; if ($LASTEXITCODE) { "cargo-nextest is missing; install it with: cargo install cargo-nextest --locked"; exit 1 }

# Per-agent cook folders, scratch targets and the compiler's incremental caches always go;
# a whole profile once it passes 40 GB of stale builds. Everything regenerates on the next
# build.
# Purge old builds (AGENTS.md, Disk); `just check` runs it first
[unix]
tidy:
    #!/bin/sh
    cd "{{justfile_directory()}}/target" 2>/dev/null || exit 0
    rm -rf cooked-* cooked/release.pack ci tmp debug/incremental release/incremental
    for profile in debug release tools; do
        if [ -d "$profile" ] && [ "$(du -sk "$profile" | cut -f1)" -gt 41943040 ]; then
            echo "tidy: $profile is over 40 GB of builds; cleaning it"
            rm -rf "$profile/deps" "$profile/build" "$profile/.fingerprint" "$profile/examples"
        fi
    done

[windows]
tidy:
    $t = Join-Path "{{justfile_directory()}}" "target"; if (Test-Path $t) { Get-ChildItem $t -Directory | Where-Object { $_.Name -like "cooked-*" -or $_.Name -in @("ci", "tmp") } | Remove-Item -Recurse -Force; Remove-Item (Join-Path $t "cooked/release.pack") -Force -ErrorAction SilentlyContinue; foreach ($p in "debug", "release", "tools") { $d = Join-Path $t $p; Remove-Item (Join-Path $d "incremental") -Recurse -Force -ErrorAction SilentlyContinue; if ((Test-Path $d) -and ((Get-ChildItem $d -Recurse -File | Measure-Object Length -Sum).Sum -gt 40GB)) { "tidy: $p is over 40 GB of builds; cleaning it"; foreach ($s in "deps", "build", ".fingerprint", "examples") { Remove-Item (Join-Path $d $s) -Recurse -Force -ErrorAction SilentlyContinue } } } }

# Prime a new git worktree: Git LFS files from the local cache, the main checkout's release build and cooked pack cloned copy-on-write (first build recompiles only the workspace)
[unix]
worktree-prime:
    #!/bin/sh
    set -e
    here="{{justfile_directory()}}"
    main=$(cd "$(git -C "$here" rev-parse --path-format=absolute --git-common-dir)/.." && pwd)
    if [ "$main" = "$here" ]; then echo "worktree-prime: run it in a worktree, not in the main checkout"; exit 1; fi
    git -C "$here" lfs checkout
    mkdir -p "$here/target"
    for dir in release cooked; do
        [ -d "$main/target/$dir" ] || continue
        if [ -e "$here/target/$dir" ]; then echo "worktree-prime: target/$dir exists, left as it is"; continue; fi
        cp -cR "$main/target/$dir" "$here/target/$dir" 2>/dev/null \
            || cp --reflink=auto -R "$main/target/$dir" "$here/target/$dir"
        echo "worktree-prime: target/$dir cloned from the main checkout"
    done

[windows]
worktree-prime:
    $here = "{{justfile_directory()}}"; $main = Split-Path (git -C $here rev-parse --path-format=absolute --git-common-dir); git -C $here lfs checkout; foreach ($d in "release", "cooked") { $src = Join-Path $main "target/$d"; $dst = Join-Path $here "target/$d"; if ((Test-Path $src) -and -not (Test-Path $dst)) { Copy-Item $src $dst -Recurse } }

# Build the platform package (.app on macOS, NSIS installer on Windows)
package:
    cargo packager -p canopy --release --formats {{package_format}}

# Run the match server locally on 127.0.0.1:8787 (docs/server.md)
server:
    cd server && npm ci --prefer-offline --no-audit --no-fund && npm start

# Deploy server/ to the match host; `just server-deploy rollback` returns to the old server
server-deploy *args:
    server/deploy/deploy.sh {{args}}

# Which engine features the shipped data uses
content-report:
    cargo run -q -p canopy-content --example report -- "{{justfile_directory()}}"

# Releases (D43, docs/releases.md). Arguments pass through unchanged, so quoted notes and
# titles stay whole; on Windows run `cargo run -q -p canopy-release-tool -- <command> …`.

# Note a player-visible change: `just release-note --kind added|improved|fixed|knownIssues --text "…"`
[positional-arguments]
[unix]
release-note *args:
    cargo run -q -p canopy-release-tool -- note "$@"

# Validate the release log and its gallery images (`--allow-lfs-pointers` where LFS is not checked out)
[positional-arguments]
[unix]
release-check *args:
    cargo run -q -p canopy-release-tool -- check "$@"

# Freeze Unreleased into a version and set the app version: `just release-prepare 0.3.1 --title "…" [--milestone]`
[positional-arguments]
[unix]
release-prepare *args:
    cargo run -q -p canopy-release-tool -- prepare "$@"

# Package, sign, verify and stage the prepared version for this platform under build/releases/
[positional-arguments]
[unix]
release-build *args:
    cargo run -q -p canopy-release-tool -- build "$@"

# Verify a staged release and the AWS account; `--apply` uploads it and advances the feed
[positional-arguments]
[unix]
release-publish *args:
    cargo run -q -p canopy-release-tool -- publish "$@"

# Backfill a published release's disk image: `just release-installer --version 0.4.2 [--apply]` makes it from the staged package; `--apply` uploads it and adds `installer` to its <platform>.json
[positional-arguments]
[unix]
release-installer *args:
    cargo run -q -p canopy-release-tool -- installer "$@"

# Measure a diff update: `just release-delta --from OLD.app.tar.gz --to NEW.app [--rebuild]` reports what updating would download and publishing upload (nothing is signed or uploaded)
[positional-arguments]
[unix]
release-delta *args:
    cargo run -q --release -p canopy-release-tool -- delta "$@"

# Upload the download page (releases/site/download.html) to <BaseUrl>/download: it reads the feed, so one link always offers the newest release
[unix]
release-site *args:
    #!/bin/sh
    set -e
    account=$(aws sts get-caller-identity --query Account --output text {{args}})
    if [ "$account" != "533797168831" ]; then echo "release-site: AWS account $account is not the release account 533797168831"; exit 1; fi
    aws s3 cp "{{justfile_directory()}}/releases/site/download.html" "s3://under-canopy-releases-533797168831-eu-west-2/updates/download" \
        --content-type "text/html; charset=utf-8" --cache-control "max-age=60" {{args}}
    echo "release-site: https://d3dte7yaa1v3g8.cloudfront.net/download"
