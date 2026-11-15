# Releases

How a change reaches players ([D43](decisions.md)). Releases use the old desktop app's
release log, update feed, signing key and package format, so installed copies of the old
app update to this game and this game updates the same way.

Everything goes through the release tool (`crates/release-tool`, binary `canopy-release`),
run from the repository root through `just`. The formats it shares with the game's updater
live in `canopy-release` (`crates/release`).

## Release notes

`releases/log.json` is the only changelog. Its `unreleased` section collects every
completed player-visible change; frozen releases feed the game's What's new, the feed's
notes and the published changelogs. Never keep a second changelog.

```sh
just release-note --kind fixed --text "Describe the player-visible fix."
just release-check
```

Kinds: `added`, `improved`, `fixed`, `knownIssues`. The command takes the log's lock
(`releases/log.json.lock`, created exclusively), keeps other agents' notes, ignores exact
duplicates and writes atomically. If it reports the lock, retry; remove a stale lock only
after checking its owner has stopped. Internal refactors need no note.

`release-check` validates the log and every gallery image: the file name is the SHA-256 of
its bytes, it is a still WebP of the declared size (at most 1600 px a side) and at most
768 KiB. Gallery images are Git LFS files: without `git lfs pull` the check stops at the
pointer and says so. CI has no LFS and runs `check --allow-lfs-pointers`, which reports
pointers and checks everything else.

On Windows `just` cannot pass quoted arguments through; run
`cargo run -q -p canopy-release-tool -- note --kind fixed --text "…"` (and likewise
`check`, `prepare`, `build`, `publish`, `installer`).

### Gallery images

Releases may show up to eight screenshots (`images` in a change set, in display order). The
old `release:image` command, which made the optimised WebP, is not ported: Rust has no
ready lossy WebP encoder. Until it is, add an image by hand: encode a WebP of at most
1600 px a side and 768 KiB (for example `cwebp -q 82 -resize …`), name it
`<sha256 of the file>.webp` in `releases/media/`, add
`{"file", "alt", "caption"?, "width", "height"}` to Unreleased's `images`, and run
`just release-check`. Never change a published gallery.

### How notes read

Jiri's format (2026-10-23): keep notes short and spoiler-free. Say what players can now
play in a line or two (for example "the first three missions of the ant campaign, as a
gameplay and technology demo"; the races and heroes in skirmish), then list the technical
improvements and capabilities, one line each, and the fixes in brief. No mission plots,
character names, twists or secrets, in the notes or in gallery captions; the details live
in docs/story.md. `unreleased` collects detailed notes as work lands; condense them into
this form when completing the notes for a release.

## Version policy

- Routine work (features, polish, fixes) ships as **patch** releases: 0.3.1, 0.3.2, …
- **Minor** releases (`0.X.0`) are milestones for agreed major upgrades, such as a new
  playable race. 0.3.0 is the native rebuild. **0.7.0** is the planned public early access
  and **1.0.0** the full release. Do not move towards a milestone because notes piled up.
- `release-prepare` accepts the next patch; the next minor or major needs `--milestone`;
  skipped versions are refused. The flag records an intent someone agreed to. It does not
  let an agent choose a milestone.

The app version is the workspace version in the root `Cargo.toml`
(`[workspace.package] version`); preparing sets it. The bump is checked against the newer
of the app version and the newest released version.

**Never prepare or publish a release without the user's intent to release.** Bug-fix work
only maintains Unreleased.

## Releasing

From the repository root, with the intended changes merged and `just check` passing:

```sh
git lfs pull
just release-prepare 0.3.1 --title "Short release title"     # --milestone for 0.X.0
just server-deploy                                              # every release: the server's version follows the game
just release-build
just release-publish --artifact build/releases/0.3.1/darwin-aarch64/artifact.json
just release-publish --artifact build/releases/0.3.1/darwin-aarch64/artifact.json --apply
```

1. **Prepare** moves Unreleased into the version (published at now, UTC), clears
   Unreleased, and sets the app version in `Cargo.toml` and `Cargo.lock`, the base package's `package.json` and the match server's `server/package.json` (the server's health check reports it, so a deployed server shows which game it belongs to). It refuses an
   empty Unreleased. Commit the result. Frozen notes never change; corrections go into a
   newer release. (One exception, on Jiri's call: 0.4.2's notes and gallery captions were
   rewritten after publishing, on 2026-10-23, to the shorter, spoiler-free form described
   in "How notes read"; its package, signature and images were untouched.)
   Then deploy the match server (`just server-deploy`, docs/server.md) on **every** release,
   before publishing: prepare set its version, and its health check
   (`https://18.134.138.1/api/health`) must report the released game's version even when no
   server code changed.
   The campaigns ship up to the early access line (D110, docs/campaign.md): the staged
   base documents leave out drafts, outlines and every step after the line, and the pack
   packaging ships (`target/cooked/release.pack`, cooked with `--release`) leaves out the
   art and map previews only those steps had, so nothing past it is in the files.
2. **Build** requires the log to have a release for the app version. It verifies the
   galleries, loads the signing key (before the long build), runs the same packaging as
   `just package` (`cargo packager`), and checks the bundle's `Info.plist`: the version must
   be the release's and the identifier the old app's `com.jiritrecak.settlers`. It seals
   the bundle with an ad-hoc code signature, as the old Tauri packages were (unless the
   packager signed it with an identity), then archives the bundle as `Under the Canopy.app.tar.gz` (top-level entry
   `Under the Canopy.app/`, modes and symlinks kept, as the Tauri updater unpacks it) and
   signs it as the Tauri CLI did: minisign prehashed Ed25519 with the trusted comment
   `timestamp:<unix seconds>\tfile:Under the Canopy.app.tar.gz\tversion:<version>`. The
   signature must verify against the game's public key and bind the version. The result is
   staged under `build/releases/<version>/<platform>/`: the package
   `under-the-canopy-<version>-<platform>.app.tar.gz`, its `.sig`, the first-install disk
   image (macOS, below), the update manifest and its `pieces/` (macOS, "Diff-based
   updates" below), `artifact.json`, `changelog.json` and the gallery in `media/`.
   `build/` is ignored by Git.
3. **Publish without `--apply`** verifies the staged package's hash, size and signature
   (bound to the version), the disk image's hash and size, the update manifest (hash,
   signature, every piece, and that it describes the package exactly), that the notes
   still equal the log's, the gallery, and that the AWS identity is the release account.
   Nothing is uploaded.
4. **Publish with `--apply`** takes the publisher lock (`publishing.lock`, written only if
   absent), refuses to downgrade the feed or to strand other platforms, uploads every
   versioned file immutably, the disk image included (an existing key must hold the same
   bytes; files over 64 MiB go up in 32 MiB parts and complete only if the key is still absent; failed multipart
   uploads are aborted), verifies the stored objects and the public CDN downloads of the
   package and the disk image byte for byte with ranged reads, uploads the update pieces
   the host lacks and then the manifest (both verified from the CDN), writes the version's
   `changelog.json` and `<platform>.json` (which links the manifest), updates the
   changelog index, and writes `stable.json` **last**. The lock is removed in every case.

After publishing, the release commit gets an annotated tag `v<version>` and `main` holds
everything released; the work branch is fast-forwarded to it. Every release from 0.3.0
on is tagged.

A failed publish leaves the feed as it was. Retry with the **same** staged artifact. A
rebuilt package has another signature: once a package is published, use a new version.
Never overwrite release files or remove release folders to retry. If a publish crashed and
left `publishing.lock`, inspect it (version, start time), make sure that publish has
stopped, then delete only the lock.

Use `--profile canopy` when the release account is a named AWS profile. The tool refuses any
account but `533797168831`; other local accounts belong to unrelated projects. AWS
credentials stay in the AWS CLI, never in the game or the repository.

Releases are macOS Apple Silicon (`darwin-aarch64`) for now. The tool also builds the
Windows NSIS installer as the Windows package, untested. Before the feed serves more than
one platform, publishing must stage and promote all platforms together; the
single-platform publisher refuses a new version that would drop a platform from the feed.

### The first-install disk image

Friends install the game the first time from a DMG; the `.app.tar.gz` stays the update
package, which the in-game updater (Tauri's format) installs, and the feed never names the
DMG. On macOS, `release-build` makes `under-the-canopy-<version>-<platform>.dmg` from the
staged package itself: it unpacks the archive (modes, times and symlinks kept), checks the
`Info.plist` and the bundle's code signature (so the image holds exactly the app updaters
get), adds an `Applications` symlink, and runs `hdiutil create` (volume "Under the
Canopy", HFS+, LZFSE-compressed `ULFO`: for 0.4.2 4% smaller than zlib `UDZO` and twice as
fast to make). The image is signed ad hoc, as the app is (no Developer ID yet), then
attached read-only and hidden from Finder to check the volume shows the app and the link,
the executable and the app's signature, and detached. There is no custom window layout:
that needs a Finder session or a hand-written `.DS_Store`, and the default window shows the
two icons to drag.

`artifact.json`, published as the version's `<platform>.json`, records it as `installer`:
`{filename, url, sha256, bytes}`, the URL beside the package. Artifacts without it (every
release before the DMG, and Windows, whose package is its installer) still read.
`stable.json` keeps its shape exactly: old updaters parse it.

**Backfill** for a release published without a DMG (0.4.2):

```sh
just release-installer --version 0.4.2           # makes and checks the DMG; no AWS
just release-installer --version 0.4.2 --apply   # uploads it and adds `installer`
```

It needs the staged release in `build/releases/<version>/<platform>/`. It verifies the
staged package's hash and signature as publishing does, makes and mount-checks the DMG from
that package, and adds `installer` to the staged `artifact.json` (a later run reuses the
staged DMG after checking its hash). With `--apply` it takes the publisher lock, reads the
published `<platform>.json` and refuses unless it equals the staged artifact in everything
but `installer`, uploads only the DMG (immutably, verified stored and from the CDN), then
rewrites that `<platform>.json` with the staged artifact and reads it back. **This rewrite
is the one exception to immutability**, and only to add `installer`: the package, its
signature, the changelogs and the feed never change, and a retry finds the installer there
and rewrites nothing. If CloudFront had cached the old `<platform>.json`, the tool
invalidates that one path (`DistributionId` in `releases/deployment.json`) or prints the
command when it may not.

### Diff-based updates

The game downloads only what changed between releases ([D181](decisions.md)). 97% of the
bundle is `canopy.pack`, and the cook is deterministic, so an unchanged asset is the same
bytes in the next release wherever its offset moved to.

**The manifest** (`canopy_release::manifest`, shared by the tool and the game) is
`under-the-canopy-<version>-<platform>.manifest.json`, compact JSON: the version, the
platform, the bundle's folder name, the pieces URL (`<base>/chunks/`) and every path of
the bundle, sorted: folders and files with their permission bits, links with their
targets, files with their size, SHA-256 and pieces. A piece is a byte range of a file
(offset, size, SHA-256, compressed size), and a file's pieces cover it exactly:

- the asset pack is cut along its own structure (`canopy_assets::pack_layout`): the
  64-byte header, each distinct blob with the padding after it, any gap, the index;
- every other file is one piece;
- a range over 16 MiB is cut into 16 MiB pieces. Nearly every blob is under 8 MiB (in
  0.5.2, 796 pieces of 1–8 MiB held 2.5 GB, and only the 58 MB binary needed cutting),
  so the size bounds memory, retries and the cost of a change without adding pieces.

It is signed exactly as the package is: the same key, minisign prehashed, the trusted
comment `timestamp:…\tfile:<manifest file name>\tversion:<version>`; the game checks the
version and the file name. `artifact.json`, published as the version's `<platform>.json`,
links it as `manifest: {url, sha256, signature}`; artifacts without it still read, and
the game reads only that field from `<platform>.json`. `stable.json` does not change.

**Pieces** are stored at `updates/chunks/<sha256>` (the SHA-256 of the uncompressed
bytes), each one zstd frame at level 19 (`application/zstd`), immutable and cached for a
year. On the 0.5.2 pack per-piece zstd 19 gives 1.29 GB for 2.75 GB, 12% under the
package's gzip. A piece is shared by every release that has it.

**Staging.** `release-build` scans the sealed bundle, writes the manifest and the pieces
into the staged folder's `pieces/` (pieces staged for an earlier version are copied, which
clones them on APFS; only new ones are compressed, about 35 s on all cores for a whole
pack), signs the manifest and checks it against the package it just archived.

**Publishing** lists `updates/chunks/` once, uploads only the pieces missing there
(`aws s3 cp --recursive` of a folder of links to them), checks they are listed and that
the CDN serves each byte for byte, then uploads the manifest, then `<platform>.json`, and
`stable.json` last, so a failed publish still leaves the feed as it was. A stored piece is
never uploaded again; one stored with other compressed bytes must still decompress to it,
or the publish stops.

**Updating** (`game/src/update/delta.rs`): when the release's `<platform>.json` links a
manifest, the game fetches it, checks its hash and signature with the embedded key, and
that it is this version's and platform's. It hashes the installed bundle the same way
(the installed pack is cut along its own index), downloads the missing pieces (six at a
time, three tries each, each decompressed and checked before it is kept in the cache
folder), and shows their compressed size as the download. It rebuilds the bundle in
`.<app name>.delta-<version>/` beside the installed one: unchanged files are copied
(`std::fs::copy` clones on APFS: `fclonefileat`), the others written from installed and
downloaded pieces, with the manifest's modes and links; then it checks **every** path,
mode, link and file hash against the manifest. Installing is the package's swap with its
rollback. The rebuilt bundle is the signed one byte for byte, so its code signature holds
(a test checks `codesign --verify --strict`). Any failure (no manifest, a bad signature
or hash, a download error, a mismatch) removes the rebuilt folder and downloads the full
package as before. A rebuilt bundle never installed is removed at the next start.

**Measuring:** `just release-delta --from OLD.app.tar.gz --to NEW.app` (either side a
package or a bundle; `--rebuild` also rebuilds and checks NEW from OLD as the updater
does) reports the download, the uploads and the pieces. Nothing is signed or uploaded.

The full `.app.tar.gz` and the DMG are still published: old copies update from the
package, first installs use the DMG, and every diff update can fall back to the package.
Pieces of old releases stay on the host; nothing removes them yet.

### Before publishing

Test a real older-to-newer update in a disposable copy of the app: the old version finds
the release, shows its notes, downloads, verifies, installs, restarts into the new version
(check its `Info.plist`), and then reports itself up to date. Test every platform you
advertise; report only what you actually built and tested. A release with a manifest is
tested from a copy that has the diff updater (the first is the release after D181 lands):
check the download shows the diff's size, and that the restarted copy's `codesign --verify
--strict` passes; then once more with the manifest unreachable, to see the package fallback.

## Signing key

The updater's secret key is `~/.config/under-the-canopy/updater.key` (mode 0600; base64 of a
minisign secret key, as Tauri stores it). CI or another machine can instead set
`TAURI_SIGNING_PRIVATE_KEY` (the key or a path to it) and
`TAURI_SIGNING_PRIVATE_KEY_PASSWORD` (empty when unset). The current key has an empty
password, which the old Tauri CLI's minisign still ran through scrypt; the tool opens such
keys as well as unencrypted and password-protected ones. Its public half is
`canopy_release::PUBLIC_KEY`, which every installed copy trusts.

**Never display, log, commit or upload the secret key, and never regenerate it**: installed
copies only accept packages it signed, so losing it ends updates for everyone. Back it up
securely.

Updater signing is not Apple code signing. macOS builds are ad-hoc signed and not
notarized; Developer ID signing and notarization are still needed for smooth public
distribution.

## Hosting

AWS account `533797168831`, region `eu-west-2`, CloudFormation stack
`under-canopy-releases`; identifiers in `releases/deployment.json`. The stack itself is
provisioned from the old repository (`infrastructure/releases`); this repository only
publishes to it.

- Base URL: https://d3dte7yaa1v3g8.cloudfront.net
- Update feed: https://d3dte7yaa1v3g8.cloudfront.net/stable.json
- Changelog index: https://d3dte7yaa1v3g8.cloudfront.net/changelog.json
- Download page: https://d3dte7yaa1v3g8.cloudfront.net/download, the one link to share. It
  reads `stable.json` when opened and the release's `releases/<version>/darwin-aarch64.json`,
  and offers its disk image (`installer`, "Download for Mac" with its size in GB and the
  DMG's install steps), falling back to the `.app.tar.gz` and its steps when the release
  has none; with the title and gallery, so it never needs updating for a release. Its source is
  `releases/site/download.html`; `just release-site` uploads it (refusing any account but
  the release one).

S3 blocks public access; CloudFront serves only the `updates/` prefix:

```text
updates/stable.json                         → /stable.json
updates/changelog.json                      → /changelog.json
updates/download                            → /download (the download page, text/html)
updates/releases/<version>/changelog.json   → /releases/<version>/changelog.json
updates/releases/<version>/<platform>.json
updates/releases/<version>/<package>
updates/releases/<version>/<package>.sig
updates/releases/<version>/<installer>      (the first-install .dmg)
updates/releases/<version>/<manifest>       (under-the-canopy-<version>-<platform>.manifest.json)
updates/releases/<version>/media/<sha256>.webp
updates/chunks/<sha256>                     → /chunks/<sha256> (diff-update pieces, zstd)
publishing.lock                             (private; never served)
```

Versioned files are cached for a year as immutable; the feed and the index for 60 seconds,
so a release can take a minute to appear. No CDN invalidation is needed (except possibly
for a backfilled `<platform>.json`, above). Never put sources,
keys, logs or credentials under `updates/`.
