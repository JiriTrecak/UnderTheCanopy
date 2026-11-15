//! Diff-based updates on the release side (docs/releases.md): `release-build` stages the
//! release manifest and its compressed pieces beside the package; publishing uploads only
//! the pieces the host lacks; `canopy-release delta` measures what an update would cost.

use crate::package::{digest_file, sign_package};
use anyhow::{Context, Result, anyhow, bail};
use canopy_release::{
    Manifest, ManifestLink, Version,
    manifest::{self, Digest, Entry, Local, Scanned, ScannedKind, compress_piece},
    verify_file,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{Read, Seek, SeekFrom},
    ops::Range,
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicUsize, Ordering},
    },
};

/// The staged folder of compressed pieces, beside the package.
pub const PIECES_DIR: &str = "pieces";

/// `under-the-canopy-<version>-<platform>.manifest.json`.
pub fn manifest_filename(version: Version, platform: &str) -> String {
    format!("under-the-canopy-{version}-{platform}.manifest.json")
}

/// Where pieces are served: `<base>/chunks/`.
pub fn pieces_url(base_url: &str) -> String {
    format!("{base_url}/chunks/")
}

/// A piece of a scanned bundle: the file it is in and where.
struct Source {
    path: PathBuf,
    range: Range<u64>,
}

/// Every distinct piece of a scanned bundle and where its bytes are.
fn sources(root: &Path, scanned: &[Scanned]) -> BTreeMap<Digest, Source> {
    let mut out = BTreeMap::new();
    for s in scanned {
        if let ScannedKind::File { pieces, .. } = &s.kind {
            for (range, digest) in pieces {
                out.entry(*digest).or_insert_with(|| Source {
                    path: root.join(&s.path),
                    range: range.clone(),
                });
            }
        }
    }
    out
}

fn read_range(source: &Source) -> Result<Vec<u8>> {
    let mut file = fs::File::open(&source.path)
        .with_context(|| format!("opening {}", source.path.display()))?;
    file.seek(SeekFrom::Start(source.range.start))?;
    let mut bytes = vec![0u8; (source.range.end - source.range.start) as usize];
    file.read_exact(&mut bytes)?;
    Ok(bytes)
}

/// Runs `work` on every item on every core; the first error stops the rest.
fn parallel<T: Sync, R: Send>(
    items: &[T],
    work: impl Fn(&T) -> Result<R> + Sync,
) -> Result<Vec<R>> {
    let next = AtomicUsize::new(0);
    let results: Mutex<Vec<Option<R>>> = Mutex::new((0..items.len()).map(|_| None).collect());
    let failure: Mutex<Option<anyhow::Error>> = Mutex::new(None);
    let threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4)
        .min(items.len().max(1));
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    if i >= items.len() || failure.lock().unwrap().is_some() {
                        return;
                    }
                    match work(&items[i]) {
                        Ok(r) => results.lock().unwrap()[i] = Some(r),
                        Err(e) => {
                            failure.lock().unwrap().get_or_insert(e);
                            return;
                        }
                    }
                }
            });
        }
    });
    if let Some(e) = failure.into_inner().unwrap() {
        return Err(e);
    }
    Ok(results
        .into_inner()
        .unwrap()
        .into_iter()
        .map(|r| r.expect("every item ran"))
        .collect())
}

/// Stages the manifest of `app` and its pieces in `out` (the staged release folder):
/// pieces already staged for another version of `platform` under `releases` are copied
/// (cloned on APFS), the others compressed. The manifest is signed as the package is.
pub fn stage(
    app: &Path,
    out: &Path,
    releases: &Path,
    version: Version,
    platform: &str,
    base_url: &str,
    key: &minisign::SecretKey,
) -> Result<ManifestLink> {
    let bundle = app
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| anyhow!("{} has no name", app.display()))?
        .to_owned();
    println!("Scanning {} for the update manifest…", app.display());
    let scanned = manifest::scan(app, true)?;
    let sources = sources(app, &scanned);
    let pieces = out.join(PIECES_DIR);
    fs::create_dir_all(&pieces)?;
    // Pieces staged for other versions of this platform.
    let mut earlier: Vec<PathBuf> = Vec::new();
    for version_dir in fs::read_dir(releases).into_iter().flatten().flatten() {
        let dir = version_dir.path().join(platform).join(PIECES_DIR);
        if dir.is_dir() && dir != pieces {
            earlier.push(dir);
        }
    }
    let wanted: Vec<(&Digest, &Source)> = sources.iter().collect();
    let made = parallel(&wanted, |(digest, source)| {
        let target = pieces.join(digest.hex());
        if let Some(existing) = earlier
            .iter()
            .map(|d| d.join(digest.hex()))
            .find(|p| p.is_file())
        {
            fs::copy(&existing, &target)?;
            return Ok(false);
        }
        let packed = compress_piece(&read_range(source)?)?;
        let temp = target.with_extension("part");
        fs::write(&temp, packed)?;
        fs::rename(&temp, &target)?;
        Ok(true)
    })?;
    let compressed = made.iter().filter(|m| **m).count();
    println!(
        "{} pieces: {compressed} compressed, {} from earlier releases.",
        made.len(),
        made.len() - compressed
    );
    let manifest = Manifest::from_scan(
        &scanned,
        version,
        platform,
        &bundle,
        &pieces_url(base_url),
        |d| fs::metadata(pieces.join(d.hex())).ok().map(|m| m.len()),
    )?;
    let name = manifest_filename(version, platform);
    let path = out.join(&name);
    fs::write(&path, manifest_json(&manifest))?;
    let signature = sign_package(
        key,
        &path,
        &name,
        &version.to_string(),
        crate::repo::unix_now(),
    )?;
    let (sha256, _) = digest_file(&path)?;
    Ok(ManifestLink {
        url: format!("{base_url}/releases/{version}/{name}"),
        sha256,
        signature,
    })
}

/// The manifest as written: compact JSON (it lists thousands of pieces) and a newline.
pub fn manifest_json(manifest: &Manifest) -> Vec<u8> {
    let mut bytes = serde_json::to_vec(manifest).expect("serialises");
    bytes.push(b'\n');
    bytes
}

/// A staged manifest that verified, with its pieces.
pub struct StagedManifest {
    pub manifest: Manifest,
    pub path: PathBuf,
    pub pieces: PathBuf,
}

impl StagedManifest {
    pub fn piece(&self, digest: &Digest) -> PathBuf {
        self.pieces.join(digest.hex())
    }
}

/// Verifies a staged manifest: its hash and signature (the version and its file name),
/// that it is this release's, that every piece is staged and decompresses to what it says,
/// and that it describes the package exactly.
pub fn verify_staged(
    dir: &Path,
    link: &ManifestLink,
    version: Version,
    platform: &str,
    package: &Path,
    public_key: &str,
) -> Result<StagedManifest> {
    let path = dir.join(link.filename());
    let bytes = fs::read(&path).with_context(|| format!("reading {}", path.display()))?;
    if canopy_release::manifest::Digest::of(&bytes).hex() != link.sha256 {
        bail!("the manifest differs from the signed build");
    }
    verify_file(
        public_key,
        &link.signature,
        &version.to_string(),
        link.filename(),
        &bytes[..],
    )
    .context("the manifest signature")?;
    let manifest: Manifest = serde_json::from_slice(&bytes).context("the manifest")?;
    manifest.validate()?;
    if manifest.version != version || manifest.platform != platform {
        bail!("the manifest is for another release");
    }
    let staged = StagedManifest {
        manifest,
        path,
        pieces: dir.join(PIECES_DIR),
    };
    let pieces = staged.manifest.unique_pieces();
    parallel(&pieces, |piece| {
        let file = staged.piece(&piece.sha256);
        let packed = fs::read(&file).with_context(|| format!("piece {}", piece.sha256))?;
        if packed.len() as u64 != piece.packed {
            bail!("piece {} differs from the manifest", piece.sha256);
        }
        manifest::decompress_piece(&packed, piece)?;
        Ok(())
    })?;
    check_package(&staged.manifest, package)?;
    Ok(staged)
}

/// Checks that the manifest describes the update package's bundle exactly: every path,
/// kind, mode, link and file hash, as the updater unpacks it.
pub fn check_package(manifest: &Manifest, package: &Path) -> Result<()> {
    use sha2::{Digest as _, Sha256};
    let file = fs::File::open(package).with_context(|| format!("opening {}", package.display()))?;
    let mut archive =
        tar::Archive::new(flate2::read::GzDecoder::new(std::io::BufReader::new(file)));
    let mut found: BTreeMap<String, Entry> = BTreeMap::new();
    let mut buffer = vec![0u8; 1 << 20];
    for entry in archive.entries()? {
        let mut entry = entry?;
        let path = entry.path()?.to_string_lossy().into_owned();
        let path = path.trim_end_matches('/');
        let Some(rest) = path.strip_prefix(manifest.bundle.as_str()) else {
            bail!("package entry {path} is outside {}", manifest.bundle);
        };
        if rest.is_empty() {
            continue; // the bundle folder itself
        }
        let Some(rel) = rest.strip_prefix('/') else {
            bail!("package entry {path} is outside {}", manifest.bundle);
        };
        let mode = entry.header().mode()? & 0o777;
        let kind = entry.header().entry_type();
        let item = if kind.is_dir() {
            Entry::Dir {
                path: rel.to_owned(),
                mode,
            }
        } else if kind.is_symlink() {
            Entry::Symlink {
                path: rel.to_owned(),
                target: entry
                    .link_name()?
                    .ok_or_else(|| anyhow!("{rel} links nowhere"))?
                    .to_string_lossy()
                    .into_owned(),
            }
        } else if kind.is_file() {
            let mut hash = Sha256::new();
            let mut bytes = 0u64;
            loop {
                let n = entry.read(&mut buffer)?;
                if n == 0 {
                    break;
                }
                hash.update(&buffer[..n]);
                bytes += n as u64;
            }
            Entry::File {
                path: rel.to_owned(),
                mode,
                bytes,
                sha256: Digest(hash.finalize().into()),
                pieces: Vec::new(),
            }
        } else {
            bail!("package entry {rel} is not a file, folder or link");
        };
        found.insert(rel.to_owned(), item);
    }
    if found.len() != manifest.files.len() {
        bail!(
            "the package has {} paths, the manifest {}",
            found.len(),
            manifest.files.len()
        );
    }
    for entry in &manifest.files {
        let same = match (entry, found.get(entry.path())) {
            (
                Entry::File {
                    mode,
                    bytes,
                    sha256,
                    ..
                },
                Some(Entry::File {
                    mode: m,
                    bytes: b,
                    sha256: s,
                    ..
                }),
            ) => mode == m && bytes == b && sha256 == s,
            (a, Some(b)) => a == b,
            (_, None) => false,
        };
        if !same {
            bail!("the manifest's {} differs from the package's", entry.path());
        }
    }
    Ok(())
}

/// A bundle to measure: a folder, or an `.app.tar.gz` unpacked into a temporary folder
/// that is removed again.
struct Bundle {
    app: PathBuf,
    temp: Option<PathBuf>,
    package_bytes: Option<u64>,
}

impl Bundle {
    fn open(path: &Path, temp: &Path) -> Result<Self> {
        if path.is_dir() {
            return Ok(Bundle {
                app: path.to_owned(),
                temp: None,
                package_bytes: None,
            });
        }
        let _ = fs::remove_dir_all(temp);
        fs::create_dir_all(temp)?;
        let mut bundle = Bundle {
            app: PathBuf::new(),
            temp: Some(temp.to_owned()),
            package_bytes: Some(fs::metadata(path)?.len()),
        };
        println!("Unpacking {}…", path.display());
        let file = fs::File::open(path).with_context(|| format!("opening {}", path.display()))?;
        let mut archive = tar::Archive::new(flate2::read::GzDecoder::new(file));
        archive.set_preserve_permissions(true);
        archive.unpack(temp)?;
        let apps: Vec<PathBuf> = fs::read_dir(temp)?
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .collect();
        let [app] = apps.as_slice() else {
            bail!("{} must hold one app bundle", path.display());
        };
        bundle.app = app.clone();
        Ok(bundle)
    }
}

impl Drop for Bundle {
    fn drop(&mut self) {
        if let Some(temp) = &self.temp {
            let _ = fs::remove_dir_all(temp);
        }
    }
}

fn mb(bytes: u64) -> String {
    format!("{:.1} MB", bytes as f64 / 1e6)
}

/// `canopy-release delta --from A --to B`: what updating an installed A to B would
/// download, and what publishing B after A would upload. Nothing is signed or uploaded.
/// With `rebuild`, it also rebuilds B from A and the pieces as the updater does and checks
/// the result.
pub fn cmd_delta(from: &Path, to: &Path, rebuild: bool) -> Result<()> {
    let temp = std::env::temp_dir().join(format!("canopy-delta-{}", std::process::id()));
    let result = (|| -> Result<()> {
        let from = Bundle::open(from, &temp.join("from"))?;
        let to = Bundle::open(to, &temp.join("to"))?;
        let started = std::time::Instant::now();
        let scanned = manifest::scan(&to.app, true)?;
        let sources = sources(&to.app, &scanned);
        println!(
            "Scanned the new bundle in {:.1} s.",
            started.elapsed().as_secs_f64()
        );
        let started = std::time::Instant::now();
        let wanted: Vec<(&Digest, &Source)> = sources.iter().collect();
        let sizes = parallel(&wanted, |(_, source)| {
            Ok(compress_piece(&read_range(source)?)?.len() as u64)
        })?;
        let packed: BTreeMap<Digest, u64> = wanted
            .iter()
            .zip(&sizes)
            .map(|((d, _), s)| (**d, *s))
            .collect();
        println!(
            "Compressed {} pieces (zstd {}) in {:.1} s.",
            packed.len(),
            manifest::ZSTD_LEVEL,
            started.elapsed().as_secs_f64()
        );
        let version: Version = "0.0.0".parse().expect("a version");
        let manifest = Manifest::from_scan(
            &scanned,
            version,
            &canopy_release::host_platform(),
            to.app
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("App.app"),
            &pieces_url(canopy_release::BASE_URL),
            |d| packed.get(d).copied(),
        )?;
        let started = std::time::Instant::now();
        let local = Local::index(&from.app)?;
        println!(
            "Indexed the installed bundle in {:.1} s.",
            started.elapsed().as_secs_f64()
        );
        let plan = manifest::plan(&manifest, &local);

        let pieces = manifest.unique_pieces();
        let total_bytes: u64 = pieces.iter().map(|p| p.bytes).sum();
        let total_packed: u64 = pieces.iter().map(|p| p.packed).sum();
        let files = manifest
            .files
            .iter()
            .filter(|e| matches!(e, Entry::File { .. }))
            .count();
        let full = match to.package_bytes {
            Some(bytes) => bytes,
            None => {
                let package = temp.join("to.app.tar.gz");
                println!("Packaging the new bundle to compare…");
                crate::package::create_tar_gz(&to.app, &package)?;
                fs::metadata(&package)?.len()
            }
        };
        let mut sizes: BTreeMap<&str, (usize, u64)> = BTreeMap::new();
        for p in &pieces {
            let class = match p.bytes {
                0..=65_536 => "a ≤ 64 KiB",
                65_537..=1_048_576 => "b ≤ 1 MiB",
                1_048_577..=8_388_608 => "c ≤ 8 MiB",
                _ => "d ≤ 16 MiB",
            };
            let e = sizes.entry(class).or_default();
            e.0 += 1;
            e.1 += p.bytes;
        }
        let changed: BTreeSet<&str> = plan
            .missing
            .iter()
            .flat_map(|missing| {
                manifest.files.iter().filter_map(move |e| match e {
                    Entry::File { path, pieces, .. }
                        if pieces.iter().any(|p| p.sha256 == missing.sha256) =>
                    {
                        Some(path.as_str())
                    }
                    _ => None,
                })
            })
            .collect();
        println!();
        println!(
            "New bundle: {files} files, {} pieces, {} ({} compressed).",
            pieces.len(),
            mb(total_bytes),
            mb(total_packed)
        );
        for (class, (count, bytes)) in &sizes {
            println!("  pieces {}: {count} ({})", &class[2..], mb(*bytes));
        }
        println!("Manifest: {}.", mb(manifest_json(&manifest).len() as u64));
        println!("Full package (.app.tar.gz): {}.", mb(full));
        println!(
            "Update download: {} in {} pieces ({} uncompressed), {:.1}% of the full package; {} reused from the installed copy.",
            mb(plan.download),
            plan.missing.len(),
            mb(plan.missing_bytes),
            plan.download as f64 * 100.0 / full as f64,
            mb(plan.reused_bytes)
        );
        println!(
            "Changed files: {} ({})",
            changed.len(),
            changed.iter().copied().collect::<Vec<_>>().join(", ")
        );
        println!(
            "Publishing after the old release (its pieces on the host): upload {} in {} pieces.",
            mb(plan.download),
            plan.missing.len()
        );
        println!(
            "Publishing the first release with pieces: upload {} in {} pieces.",
            mb(total_packed),
            pieces.len()
        );
        if rebuild {
            // As the updater does: the missing pieces "downloaded", the bundle rebuilt
            // beside the installed one and checked file by file.
            let started = std::time::Instant::now();
            let downloaded = temp.join("downloaded");
            fs::create_dir_all(&downloaded)?;
            parallel(&plan.missing, |piece| {
                let source = &sources[&piece.sha256];
                let packed = compress_piece(&read_range(source)?)?;
                let bytes = manifest::decompress_piece(&packed, piece)?;
                fs::write(
                    manifest::downloaded_piece(&downloaded, &piece.sha256),
                    bytes,
                )?;
                Ok(())
            })?;
            let rebuilt = temp.join("rebuilt").join(&manifest.bundle);
            fs::create_dir_all(rebuilt.parent().expect("a parent"))?;
            let assembling = std::time::Instant::now();
            manifest::assemble(&manifest, &local, &downloaded, &rebuilt)?;
            let assembled = assembling.elapsed();
            let verifying = std::time::Instant::now();
            manifest::verify_tree(&manifest, &rebuilt)?;
            println!(
                "Rebuilt the new bundle from the installed one and the pieces: assembled in {:.1} s, every file verified in {:.1} s ({:.1} s with the pieces).",
                assembled.as_secs_f64(),
                verifying.elapsed().as_secs_f64(),
                started.elapsed().as_secs_f64()
            );
            #[cfg(target_os = "macos")]
            {
                crate::stage::codesign_verify(&rebuilt)?;
                println!("The rebuilt bundle's code signature verifies.");
            }
        }
        Ok(())
    })();
    let _ = fs::remove_dir_all(&temp);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn staged_manifests_verify_against_their_package_and_pieces() {
        use base64::Engine;
        let dir = std::env::temp_dir().join(format!("canopy-delta-stage-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let app = dir.join("build/Game.app");
        fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
        fs::write(app.join("Contents/Info.plist"), b"<plist/>").unwrap();
        fs::write(app.join("Contents/MacOS/game"), vec![3u8; 70_000]).unwrap();
        std::os::unix::fs::symlink("MacOS/game", app.join("Contents/link")).unwrap();
        let package = dir.join("Game.app.tar.gz");
        crate::package::create_tar_gz(&app, &package).unwrap();

        let keys = minisign::KeyPair::generate_encrypted_keypair(Some(String::new())).unwrap();
        let b64 = |s: String| base64::engine::general_purpose::STANDARD.encode(s);
        let public = b64(keys.pk.to_box().unwrap().to_string());
        let key = crate::package::secret_key_from_tauri(
            &b64(keys.sk.to_box(None).unwrap().to_string()),
            String::new(),
        )
        .unwrap();
        let version: Version = "0.6.0".parse().unwrap();
        let releases = dir.join("releases");
        let out = releases.join("0.6.0/darwin-aarch64");
        fs::create_dir_all(&out).unwrap();
        let link = stage(
            &app,
            &out,
            &releases,
            version,
            "darwin-aarch64",
            "https://cdn.test",
            &key,
        )
        .unwrap();
        assert_eq!(
            link.url,
            "https://cdn.test/releases/0.6.0/under-the-canopy-0.6.0-darwin-aarch64.manifest.json"
        );
        let staged =
            verify_staged(&out, &link, version, "darwin-aarch64", &package, &public).unwrap();
        assert_eq!(staged.manifest.files.len(), 5);
        assert_eq!(staged.manifest.pieces, "https://cdn.test/chunks/");

        // The next version reuses the staged pieces instead of compressing them again.
        let next = releases.join("0.6.1/darwin-aarch64");
        fs::create_dir_all(&next).unwrap();
        stage(
            &app,
            &next,
            &releases,
            "0.6.1".parse().unwrap(),
            "darwin-aarch64",
            "https://cdn.test",
            &key,
        )
        .unwrap();

        // Another version, another package, a broken piece: refused.
        assert!(
            verify_staged(
                &out,
                &link,
                "0.6.1".parse().unwrap(),
                "darwin-aarch64",
                &package,
                &public
            )
            .is_err()
        );
        fs::write(app.join("Contents/Info.plist"), b"<plist>changed</plist>").unwrap();
        let other = dir.join("Other.app.tar.gz");
        crate::package::create_tar_gz(&app, &other).unwrap();
        assert!(verify_staged(&out, &link, version, "darwin-aarch64", &other, &public).is_err());
        let piece = &staged.manifest.unique_pieces()[0].sha256;
        fs::write(staged.piece(piece), b"junk").unwrap();
        assert!(verify_staged(&out, &link, version, "darwin-aarch64", &package, &public).is_err());
        fs::remove_dir_all(&dir).unwrap();
    }
}
