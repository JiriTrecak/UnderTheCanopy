//! Diff-based updates (docs/releases.md): when a release has a manifest, only the pieces
//! the installed copy lacks are downloaded, and the new bundle is rebuilt beside the
//! installed one and checked file by file against the signed manifest. Anything that goes
//! wrong falls back to the full package ([`download_update`]).
//!
//! The rebuilt bundle is byte for byte the one the release signed, so its code signature
//! holds; installing it is the same swap as installing an unpacked package
//! ([`super::install::install_bundle`]).

use super::http::Progress;
use canopy_release::{
    Manifest, ReleaseLinks, Version,
    manifest::{self, Local, Piece},
};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicUsize, Ordering},
    },
};

/// Pieces downloaded at once.
const WORKERS: usize = 6;
/// Tries per piece.
const ATTEMPTS: usize = 3;

/// Blocking GETs (the updater's network thread, or files in tests).
pub trait Fetch: Sync {
    fn get(&self, url: &str) -> Result<Vec<u8>, String>;
}

/// What to update and from where.
pub struct Request<'a> {
    /// The release host (`https://…`, no trailing slash).
    pub base_url: &'a str,
    /// The updater's public key.
    pub public_key: &'a str,
    pub version: Version,
    pub platform: &'a str,
    /// The installed bundle.
    pub bundle: &'a Path,
    /// The user's download folder (pieces are kept there until the bundle is rebuilt).
    pub cache: &'a Path,
}

impl Request<'_> {
    /// Where pieces of this release are kept while downloading.
    fn pieces_dir(&self) -> PathBuf {
        self.cache
            .join(format!("canopy-{}-{}.pieces", self.version, self.platform))
    }
}

/// The hidden folder beside the installed bundle that the new bundle is rebuilt in.
pub fn staging_dir(bundle: &Path, version: Version) -> Option<PathBuf> {
    let name = bundle.file_name()?.to_string_lossy();
    Some(bundle.parent()?.join(format!(".{name}.delta-{version}")))
}

/// Removes rebuilt bundles an earlier session left beside `bundle` (downloaded, never
/// installed).
pub fn remove_stale(bundle: &Path) {
    let (Some(parent), Some(name)) = (bundle.parent(), bundle.file_name()) else {
        return;
    };
    let prefix = format!(".{}.delta-", name.to_string_lossy());
    for item in fs::read_dir(parent).into_iter().flatten().flatten() {
        if item.file_name().to_string_lossy().starts_with(&prefix)
            && let Err(error) = fs::remove_dir_all(item.path())
        {
            tracing::warn!(%error, path = %item.path().display(), "cannot remove an old update folder");
        }
    }
}

/// Downloads the update as pieces when the release has a manifest, or else (and after any
/// failure) as the full package with `full`. Returns what to install: a rebuilt bundle or
/// the package.
pub fn download_update(
    fetch: &dyn Fetch,
    request: &Request,
    progress: &(dyn Fn(Progress) + Sync),
    full: impl FnOnce() -> Result<PathBuf, String>,
) -> Result<PathBuf, String> {
    match prepare(fetch, request, progress) {
        Ok(bundle) => Ok(bundle),
        Err(error) => {
            tracing::warn!(%error, "no diff update; downloading the full package");
            full()
        }
    }
}

/// Fetches and verifies the release manifest, downloads the missing pieces and rebuilds
/// the new bundle beside the installed one. Returns the rebuilt bundle, checked file by
/// file; on failure nothing is left beside the installed bundle.
pub fn prepare(
    fetch: &dyn Fetch,
    request: &Request,
    progress: &(dyn Fn(Progress) + Sync),
) -> Result<PathBuf, String> {
    let _span = tracing::info_span!("diff_update", version = %request.version).entered();
    let manifest = fetch_manifest(fetch, request)?;
    let staging = staging_dir(request.bundle, request.version)
        .ok_or_else(|| format!("{} is not an app bundle", request.bundle.display()))?;
    remove_stale(request.bundle);
    remove_other_pieces(request);

    let local = Local::index(request.bundle).map_err(|e| e.to_string())?;
    let plan = manifest::plan(&manifest, &local);
    tracing::info!(
        pieces = plan.missing.len(),
        download = plan.download,
        reused = plan.reused_bytes,
        "diff update planned"
    );
    progress(Progress::Started(Some(plan.download)));
    let pieces = request.pieces_dir();
    fs::create_dir_all(&pieces).map_err(|e| format!("{}: {e}", pieces.display()))?;
    download_pieces(fetch, &manifest, &plan.missing, &pieces, progress)?;

    let rebuilt = staging.join(&manifest.bundle);
    let result = fs::create_dir_all(&staging)
        .map_err(|e| format!("{}: {e}", staging.display()))
        .and_then(|()| {
            manifest::assemble(&manifest, &local, &pieces, &rebuilt).map_err(|e| e.to_string())
        })
        .and_then(|()| manifest::verify_tree(&manifest, &rebuilt).map_err(|e| e.to_string()));
    if let Err(error) = result {
        let _ = fs::remove_dir_all(&staging);
        return Err(format!("rebuilding the update: {error}"));
    }
    let _ = fs::remove_dir_all(&pieces);
    Ok(rebuilt)
}

/// The release's manifest: linked from its `<platform>.json`, its hash and signature
/// (this version, its own file name) checked, and for this release.
fn fetch_manifest(fetch: &dyn Fetch, request: &Request) -> Result<Manifest, String> {
    let links_url = format!(
        "{}/releases/{}/{}.json",
        request.base_url, request.version, request.platform
    );
    let links: ReleaseLinks =
        serde_json::from_slice(&fetch.get(&links_url)?).map_err(|e| format!("{links_url}: {e}"))?;
    let link = links
        .manifest
        .ok_or_else(|| format!("{} has no manifest", request.version))?;
    if !link.url.starts_with("https://") {
        return Err(format!(
            "refusing a manifest not served over HTTPS: {}",
            link.url
        ));
    }
    let bytes = fetch.get(&link.url)?;
    if manifest::Digest::of(&bytes).hex() != link.sha256 {
        return Err("the manifest differs from the one the release names".into());
    }
    canopy_release::verify_file(
        request.public_key,
        &link.signature,
        &request.version.to_string(),
        link.filename(),
        &bytes[..],
    )
    .map_err(|e| format!("the manifest's signature: {e}"))?;
    let manifest: Manifest =
        serde_json::from_slice(&bytes).map_err(|e| format!("the manifest: {e}"))?;
    manifest.validate().map_err(|e| e.to_string())?;
    if manifest.version != request.version || manifest.platform != request.platform {
        return Err("the manifest is for another release".into());
    }
    Ok(manifest)
}

/// Removes pieces kept for other releases.
fn remove_other_pieces(request: &Request) {
    let keep = request.pieces_dir();
    let suffix = format!("-{}.pieces", request.platform);
    for item in fs::read_dir(request.cache).into_iter().flatten().flatten() {
        let name = item.file_name().to_string_lossy().into_owned();
        if name.starts_with("canopy-") && name.ends_with(&suffix) && item.path() != keep {
            let _ = fs::remove_dir_all(item.path());
        }
    }
}

/// Downloads `missing` into `dir`, a few at a time, each decompressed and checked before
/// it is kept. Pieces already there from an interrupted download are kept if they check.
fn download_pieces(
    fetch: &dyn Fetch,
    manifest: &Manifest,
    missing: &[Piece],
    dir: &Path,
    progress: &(dyn Fn(Progress) + Sync),
) -> Result<(), String> {
    let next = AtomicUsize::new(0);
    let failure: Mutex<Option<String>> = Mutex::new(None);
    std::thread::scope(|scope| {
        for _ in 0..WORKERS.min(missing.len()) {
            scope.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    if i >= missing.len() || failure.lock().unwrap().is_some() {
                        return;
                    }
                    if let Err(error) = download_piece(fetch, manifest, &missing[i], dir, progress)
                    {
                        failure.lock().unwrap().get_or_insert(error);
                        return;
                    }
                }
            });
        }
    });
    match failure.into_inner().unwrap() {
        Some(error) => Err(error),
        None => Ok(()),
    }
}

fn download_piece(
    fetch: &dyn Fetch,
    manifest: &Manifest,
    piece: &Piece,
    dir: &Path,
    progress: &(dyn Fn(Progress) + Sync),
) -> Result<(), String> {
    let target = manifest::downloaded_piece(dir, &piece.sha256);
    if fs::read(&target)
        .is_ok_and(|b| b.len() as u64 == piece.bytes && manifest::Digest::of(&b) == piece.sha256)
    {
        progress(Progress::Received(piece.packed));
        return Ok(());
    }
    let url = manifest.piece_url(&piece.sha256);
    let mut last = String::new();
    for _ in 0..ATTEMPTS {
        let bytes = fetch.get(&url).and_then(|packed| {
            let bytes = manifest::decompress_piece(&packed, piece).map_err(|e| e.to_string())?;
            progress(Progress::Received(packed.len() as u64));
            Ok(bytes)
        });
        match bytes {
            Ok(bytes) => {
                let temp = target.with_extension("part");
                return fs::write(&temp, &bytes)
                    .and_then(|()| fs::rename(&temp, &target))
                    .map_err(|e| format!("{}: {e}", target.display()));
            }
            Err(error) => last = error,
        }
    }
    Err(last)
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::Engine;
    use canopy_assets::{BlobBuilder, DataMeta, EntryKind, PackWriter};
    use canopy_release::manifest::{Digest, ScannedKind, compress_piece, scan};
    use std::sync::atomic::AtomicU64;

    const BASE: &str = "https://cdn.test";
    const PLATFORM: &str = "darwin-aarch64";

    /// The release host as files: `https://cdn.test/<path>` is `<root>/<path>`.
    struct Files(PathBuf);

    impl Fetch for Files {
        fn get(&self, url: &str) -> Result<Vec<u8>, String> {
            let path = url
                .strip_prefix("https://cdn.test/")
                .ok_or_else(|| format!("unexpected host {url}"))?;
            fs::read(self.0.join(path)).map_err(|e| format!("{url}: {e}"))
        }
    }

    fn noise(seed: u32, len: usize) -> Vec<u8> {
        let mut x = seed.wrapping_mul(2_654_435_761).max(1);
        (0..len)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 17;
                x ^= x << 5;
                x as u8
            })
            .collect()
    }

    fn write_pack(path: &Path, entries: &[(&str, Vec<u8>)]) {
        let mut writer = PackWriter::new(std::io::Cursor::new(Vec::new())).unwrap();
        for (name, bytes) in entries {
            let mut blob = BlobBuilder::new();
            let span = blob.push_bytes(bytes);
            let location = writer
                .write_blob(&blob.finish(EntryKind::Data, &DataMeta { bytes: span }))
                .unwrap();
            writer.add_entry((*name).to_string(), EntryKind::Data, location);
        }
        fs::write(path, writer.finish([2; 32]).unwrap().into_inner()).unwrap();
    }

    /// A bundle with a real pack, documents, a link and an executable; on macOS a real
    /// Mach-O, sealed ad hoc as releases are.
    fn bundle(at: &Path, assets: &[(&str, Vec<u8>)], document: &str) {
        let contents = at.join("Contents");
        fs::create_dir_all(contents.join("MacOS")).unwrap();
        fs::create_dir_all(contents.join("Resources/data/base")).unwrap();
        fs::write(
            contents.join("Info.plist"),
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleExecutable</key><string>canopy</string>
<key>CFBundleIdentifier</key><string>test.canopy.delta</string>
<key>CFBundlePackageType</key><string>APPL</string>
</dict></plist>
"#,
        )
        .unwrap();
        write_pack(&contents.join("Resources/data/canopy.pack"), assets);
        fs::write(contents.join("Resources/data/base/rules.json"), document).unwrap();
        let exe = contents.join("MacOS/canopy");
        if cfg!(target_os = "macos") {
            fs::copy("/usr/bin/true", &exe).unwrap();
        } else {
            fs::write(&exe, b"binary").unwrap();
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&exe, fs::Permissions::from_mode(0o755)).unwrap();
            std::os::unix::fs::symlink("data/base", contents.join("Resources/base")).unwrap();
        }
        #[cfg(target_os = "macos")]
        {
            let signed = std::process::Command::new("codesign")
                .args(["--force", "--sign", "-"])
                .arg(at)
                .output()
                .unwrap();
            assert!(signed.status.success(), "{signed:?}");
        }
    }

    struct Release {
        keys: minisign::KeyPair,
        public: String,
    }

    fn b64(s: String) -> String {
        base64::engine::general_purpose::STANDARD.encode(s)
    }

    impl Release {
        fn new() -> Self {
            let keys = minisign::KeyPair::generate_unencrypted_keypair().unwrap();
            let public = b64(keys.pk.to_box().unwrap().to_string());
            Release { keys, public }
        }

        fn sign(&self, bytes: &[u8], file: &str, version: &str) -> String {
            let comment = format!("timestamp:1\tfile:{file}\tversion:{version}");
            let sig = minisign::sign(
                Some(&self.keys.pk),
                &self.keys.sk,
                bytes,
                Some(&comment),
                Some("signature from tauri secret key"),
            )
            .unwrap();
            b64(sig.to_string())
        }

        /// Publishes `app` as `version` into the host folder, as the release tool does:
        /// compressed pieces, the signed manifest, and `<platform>.json` linking it.
        fn publish(&self, host: &Path, app: &Path, version: &str) -> Manifest {
            let scanned = scan(app, true).unwrap();
            let chunks = host.join("chunks");
            fs::create_dir_all(&chunks).unwrap();
            for s in &scanned {
                if let ScannedKind::File { pieces, .. } = &s.kind {
                    let bytes = fs::read(app.join(&s.path)).unwrap();
                    for (range, digest) in pieces {
                        let packed =
                            compress_piece(&bytes[range.start as usize..range.end as usize])
                                .unwrap();
                        fs::write(chunks.join(digest.hex()), packed).unwrap();
                    }
                }
            }
            let manifest = Manifest::from_scan(
                &scanned,
                version.parse().unwrap(),
                PLATFORM,
                "Under the Canopy.app",
                &format!("{BASE}/chunks/"),
                |d: &Digest| fs::metadata(chunks.join(d.hex())).ok().map(|m| m.len()),
            )
            .unwrap();
            let name = format!("under-the-canopy-{version}-{PLATFORM}.manifest.json");
            let folder = host.join("releases").join(version);
            fs::create_dir_all(&folder).unwrap();
            let bytes = serde_json::to_vec(&manifest).unwrap();
            fs::write(folder.join(&name), &bytes).unwrap();
            let links = serde_json::json!({
                "schemaVersion": 1,
                "filename": "package.app.tar.gz",
                "manifest": {
                    "url": format!("{BASE}/releases/{version}/{name}"),
                    "sha256": Digest::of(&bytes).hex(),
                    "signature": self.sign(&bytes, &name, version),
                }
            });
            fs::write(
                folder.join(format!("{PLATFORM}.json")),
                serde_json::to_vec(&links).unwrap(),
            )
            .unwrap();
            manifest
        }
    }

    fn same_tree(a: &Path, b: &Path) {
        let (sa, sb) = (scan(a, true).unwrap(), scan(b, true).unwrap());
        assert_eq!(sa, sb);
        for s in &sa {
            if matches!(s.kind, ScannedKind::File { .. }) {
                assert_eq!(
                    fs::read(a.join(&s.path)).unwrap(),
                    fs::read(b.join(&s.path)).unwrap()
                );
            }
        }
    }

    fn leftovers(dir: &Path) -> Vec<String> {
        let mut names: Vec<_> = fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn updates_download_only_changed_pieces_and_fall_back_to_the_package() {
        let root = std::env::temp_dir().join(format!("canopy-delta-update-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let apps = root.join("Applications");
        let installed = apps.join("Under the Canopy.app");
        let texture = noise(11, 300_000);
        let old_assets = [
            ("model", noise(1, 20_000)),
            ("sound", noise(2, 50_000)),
            ("texture", texture.clone()),
        ];
        bundle(&installed, &old_assets, r#"{"rules": 1}"#);
        // The new release: a changed sound, a new effect, new rules; the rest moved.
        let next = root.join("build/Under the Canopy.app");
        bundle(
            &next,
            &[
                ("effect", noise(3, 4_000)),
                ("model", noise(1, 20_000)),
                ("sound", noise(4, 50_000)),
                ("texture", texture),
            ],
            r#"{"rules": 2}"#,
        );
        let host = root.join("host");
        let release = Release::new();
        let manifest = release.publish(&host, &next, "0.6.0");
        let cache = root.join("cache");
        fs::create_dir_all(&cache).unwrap();
        let request = Request {
            base_url: BASE,
            public_key: &release.public,
            version: "0.6.0".parse().unwrap(),
            platform: PLATFORM,
            bundle: &installed,
            cache: &cache,
        };
        let fetch = Files(host.clone());

        let total = AtomicU64::new(u64::MAX);
        let received = AtomicU64::new(0);
        let progress = |p: Progress| match p {
            Progress::Started(t) => total.store(t.unwrap(), Ordering::Relaxed),
            Progress::Received(n) => {
                received.fetch_add(n, Ordering::Relaxed);
            }
        };
        let rebuilt = download_update(&fetch, &request, &progress, || {
            panic!("the diff update works")
        })
        .unwrap();
        // Only the changed pieces came down: far less than the bundle.
        let plan = manifest::plan(&manifest, &Local::index(&installed).unwrap());
        assert_eq!(total.load(Ordering::Relaxed), plan.download);
        assert_eq!(received.load(Ordering::Relaxed), plan.download);
        assert!(plan.reused_bytes > 300_000);
        // The rebuilt bundle is the release's, byte for byte, beside the installed one.
        same_tree(&rebuilt, &next);
        assert_eq!(
            rebuilt.parent(),
            staging_dir(&installed, request.version).as_deref()
        );
        #[cfg(target_os = "macos")]
        {
            let verified = std::process::Command::new("codesign")
                .args(["--verify", "--strict"])
                .arg(&rebuilt)
                .output()
                .unwrap();
            assert!(verified.status.success(), "{verified:?}");
        }
        // The pieces are gone; installing swaps the bundle in and leaves nothing behind.
        assert_eq!(leftovers(&cache), Vec::<String>::new());
        super::super::install::install_bundle(&rebuilt, &installed).unwrap();
        same_tree(&installed, &next);
        assert_eq!(leftovers(&apps), ["Under the Canopy.app"]);

        // From here the installed copy is old again, and each broken release falls back.
        fs::remove_dir_all(&installed).unwrap();
        bundle(&installed, &old_assets, r#"{"rules": 1}"#);
        let fallback = |fetch: &Files, request: &Request| {
            let fell_back = std::cell::Cell::new(false);
            let result = download_update(fetch, request, &|_| {}, || {
                fell_back.set(true);
                Ok(PathBuf::from("package.app.tar.gz"))
            });
            assert_eq!(result.unwrap(), PathBuf::from("package.app.tar.gz"));
            assert!(fell_back.get());
            assert_eq!(leftovers(&apps), ["Under the Canopy.app"]);
        };
        // A corrupted piece on the host.
        let missing = &plan.missing[0];
        let chunk = host.join("chunks").join(missing.sha256.hex());
        let good = fs::read(&chunk).unwrap();
        fs::write(&chunk, compress_piece(b"something else").unwrap()).unwrap();
        fallback(&fetch, &request);
        fs::write(&chunk, &good).unwrap();
        // A manifest signed by another key, or for another version.
        fallback(
            &fetch,
            &Request {
                public_key: &Release::new().public,
                ..request
            },
        );
        let other = Release::new();
        other.publish(&host, &next, "0.6.1");
        fallback(
            &fetch,
            &Request {
                version: "0.6.1".parse().unwrap(),
                ..request
            },
        );
        // A manifest changed after signing.
        let name = format!("under-the-canopy-0.6.0-{PLATFORM}.manifest.json");
        let path = host.join("releases/0.6.0").join(&name);
        let signed = fs::read(&path).unwrap();
        let mut tampered: Manifest = serde_json::from_slice(&signed).unwrap();
        tampered.pieces = "https://elsewhere.test/".into();
        fs::write(&path, serde_json::to_vec(&tampered).unwrap()).unwrap();
        fallback(&fetch, &request);
        // A release without a manifest.
        fs::write(
            host.join("releases/0.6.0").join(format!("{PLATFORM}.json")),
            b"{}",
        )
        .unwrap();
        fallback(&fetch, &request);
        let _ = fs::remove_dir_all(&root);
    }
}
