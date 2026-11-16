//! Diff-based updates (docs/releases.md): the release manifest describes every file of an
//! app bundle and the pieces it is made of; the updater downloads only the pieces the
//! installed copy does not already have and rebuilds the new bundle beside it.
//!
//! A piece is a byte range of a file, named by the SHA-256 of its bytes and served
//! zstd-compressed at `<pieces URL><sha256>`. Small files are one piece. The asset pack
//! is cut along its own structure ([`canopy_assets::pack_layout`]): the header, each blob
//! with its padding, the index. The cook is deterministic, so an unchanged asset is the
//! same piece in the next release wherever its offset moved to. Ranges over
//! [`PIECE_BYTES`] are cut into pieces of that size, so one changed huge texture or a
//! retried download never costs more than that at a time.
//!
//! The release tool scans the staged bundle into a manifest ([`scan`],
//! [`Manifest::from_scan`]); the updater scans the installed bundle the same way
//! ([`Local::index`]), plans what is missing ([`plan`]), rebuilds ([`assemble`]) and checks
//! every file against the manifest ([`verify_tree`]).

use crate::{Version, feed::PLATFORMS};
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt, fs,
    io::{self, Read, Seek, SeekFrom, Write},
    ops::Range,
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicUsize, Ordering},
    },
};

pub const SCHEMA: u32 = 1;
/// The largest piece. Pack blobs are mostly far smaller (models, sounds, most textures);
/// the few larger ones (4K textures, long music) are cut into pieces of this size, so a
/// retry or a changed blob costs at most 16 MiB at a time while the piece count stays low
/// (about 170 pieces for every 2.7 GB of large blobs).
pub const PIECE_BYTES: u64 = 16 * 1024 * 1024;
/// The zstd level pieces are compressed with: compressed once at staging, downloaded by
/// every player; decompression speed hardly depends on it.
pub const ZSTD_LEVEL: i32 = 19;

#[derive(Debug, thiserror::Error)]
pub enum ManifestError {
    #[error("{path}: {source}")]
    Io { path: PathBuf, source: io::Error },
    #[error("{0}")]
    Invalid(String),
}

fn invalid(message: impl Into<String>) -> ManifestError {
    ManifestError::Invalid(message.into())
}

fn io_at(path: &Path) -> impl FnOnce(io::Error) -> ManifestError + '_ {
    move |source| ManifestError::Io {
        path: path.to_owned(),
        source,
    }
}

/// A SHA-256, written as 64 lowercase hex digits.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Digest(pub [u8; 32]);

impl Digest {
    pub fn of(bytes: &[u8]) -> Self {
        Digest(Sha256::digest(bytes).into())
    }

    pub fn hex(&self) -> String {
        self.0.iter().map(|b| format!("{b:02x}")).collect()
    }

    pub fn parse(hex: &str) -> Option<Self> {
        if hex.len() != 64 || !hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
            return None;
        }
        let mut out = [0u8; 32];
        for (i, byte) in out.iter_mut().enumerate() {
            *byte = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).ok()?;
        }
        Some(Digest(out))
    }
}

impl fmt::Display for Digest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.hex())
    }
}

impl fmt::Debug for Digest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Digest({})", self.hex())
    }
}

impl Serialize for Digest {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.hex())
    }
}

impl<'de> Deserialize<'de> for Digest {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let text = String::deserialize(d)?;
        Digest::parse(&text)
            .ok_or_else(|| serde::de::Error::custom("a sha256 is 64 lowercase hex digits"))
    }
}

/// `under-the-canopy-<version>-<platform>.manifest.json`: every file of a release's bundle
/// and the pieces it is made of. Signed like the package (the trusted comment binds the
/// version and this file's name).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Manifest {
    pub schema_version: u32,
    pub version: Version,
    pub platform: String,
    /// The bundle folder's name (`Under the Canopy.app`).
    pub bundle: String,
    /// Where pieces are served: `<pieces><sha256>`, each a zstd frame.
    pub pieces: String,
    /// Every directory, file and symlink under the bundle, sorted by path.
    pub files: Vec<Entry>,
}

/// One path of the bundle, relative to it, `/`-separated.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum Entry {
    Dir {
        path: String,
        /// Permission bits (`0o755`).
        mode: u32,
    },
    File {
        path: String,
        mode: u32,
        bytes: u64,
        sha256: Digest,
        /// In order, covering the file exactly.
        pieces: Vec<Piece>,
    },
    Symlink {
        path: String,
        target: String,
    },
}

impl Entry {
    pub fn path(&self) -> &str {
        match self {
            Entry::Dir { path, .. } | Entry::File { path, .. } | Entry::Symlink { path, .. } => {
                path
            }
        }
    }
}

/// A byte range of a file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Piece {
    pub offset: u64,
    pub bytes: u64,
    pub sha256: Digest,
    /// Its compressed size as served.
    pub packed: u64,
}

impl Manifest {
    /// The manifest of a scanned bundle ([`scan`] with whole-file hashes); `packed` gives
    /// each piece's compressed size.
    pub fn from_scan(
        scanned: &[Scanned],
        version: Version,
        platform: &str,
        bundle: &str,
        pieces: &str,
        packed: impl Fn(&Digest) -> Option<u64>,
    ) -> Result<Self, ManifestError> {
        let mut files = Vec::with_capacity(scanned.len());
        for s in scanned {
            files.push(match &s.kind {
                ScannedKind::Dir { mode } => Entry::Dir {
                    path: s.path.clone(),
                    mode: *mode,
                },
                ScannedKind::Symlink { target } => Entry::Symlink {
                    path: s.path.clone(),
                    target: target.clone(),
                },
                ScannedKind::File {
                    mode,
                    bytes,
                    sha256,
                    pieces,
                } => Entry::File {
                    path: s.path.clone(),
                    mode: *mode,
                    bytes: *bytes,
                    sha256: sha256.ok_or_else(|| {
                        invalid(format!("{} was scanned without its hash", s.path))
                    })?,
                    pieces: pieces
                        .iter()
                        .map(|(range, digest)| {
                            Ok(Piece {
                                offset: range.start,
                                bytes: range.end - range.start,
                                sha256: *digest,
                                packed: packed(digest).ok_or_else(|| {
                                    invalid(format!("piece {digest} has no compressed copy"))
                                })?,
                            })
                        })
                        .collect::<Result<_, ManifestError>>()?,
                },
            });
        }
        let manifest = Manifest {
            schema_version: SCHEMA,
            version,
            platform: platform.to_owned(),
            bundle: bundle.to_owned(),
            pieces: pieces.to_owned(),
            files,
        };
        manifest.validate()?;
        Ok(manifest)
    }

    pub fn validate(&self) -> Result<(), ManifestError> {
        if self.schema_version != SCHEMA {
            return Err(invalid(format!(
                "unknown manifest schema {}",
                self.schema_version
            )));
        }
        if !PLATFORMS.contains(&self.platform.as_str()) {
            return Err(invalid(format!("unknown platform {}", self.platform)));
        }
        if !safe_name(&self.bundle) {
            return Err(invalid(format!("bad bundle name {:?}", self.bundle)));
        }
        if !self.pieces.starts_with("https://") || !self.pieces.ends_with('/') {
            return Err(invalid("the pieces URL must be https and end with /"));
        }
        let mut dirs = BTreeSet::new();
        let mut previous: Option<&str> = None;
        for entry in &self.files {
            let path = entry.path();
            if !path.split('/').all(safe_name) {
                return Err(invalid(format!("unsafe path {path:?}")));
            }
            if previous.is_some_and(|p| p >= path) {
                return Err(invalid(format!("{path} is out of order or repeated")));
            }
            previous = Some(path);
            if let Some((parent, _)) = path.rsplit_once('/')
                && !dirs.contains(parent)
            {
                return Err(invalid(format!("{path} has no parent directory entry")));
            }
            match entry {
                Entry::Dir { mode, .. } => {
                    check_mode(path, *mode)?;
                    dirs.insert(path);
                }
                Entry::Symlink { target, .. } => {
                    if !target_stays_inside(path, target) {
                        return Err(invalid(format!(
                            "{path} links outside the bundle ({target})"
                        )));
                    }
                }
                Entry::File {
                    mode,
                    bytes,
                    pieces,
                    ..
                } => {
                    check_mode(path, *mode)?;
                    let mut offset = 0u64;
                    for piece in pieces {
                        if piece.offset != offset
                            || piece.bytes == 0
                            || piece.bytes > PIECE_BYTES
                            || piece.packed == 0
                            || piece.packed > PIECE_BYTES * 2
                        {
                            return Err(invalid(format!("{path} has a bad piece at {offset}")));
                        }
                        offset += piece.bytes;
                    }
                    if offset != *bytes {
                        return Err(invalid(format!("{path}'s pieces do not cover it")));
                    }
                }
            }
        }
        Ok(())
    }

    /// Every distinct piece, in the order the files need them.
    pub fn unique_pieces(&self) -> Vec<&Piece> {
        let mut seen = BTreeSet::new();
        self.files
            .iter()
            .filter_map(|e| match e {
                Entry::File { pieces, .. } => Some(pieces),
                _ => None,
            })
            .flatten()
            .filter(|p| seen.insert(p.sha256))
            .collect()
    }

    /// The piece's public URL.
    pub fn piece_url(&self, digest: &Digest) -> String {
        format!("{}{digest}", self.pieces)
    }
}

fn check_mode(path: &str, mode: u32) -> Result<(), ManifestError> {
    if mode > 0o777 {
        return Err(invalid(format!("{path} has mode {mode:o}")));
    }
    Ok(())
}

/// A file or folder name: not empty, not `.` or `..`, no separators or control bytes.
fn safe_name(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.bytes().any(|b| b == b'/' || b == b'\\' || b < 0x20)
}

/// A relative link target that resolves inside the bundle.
fn target_stays_inside(path: &str, target: &str) -> bool {
    if target.is_empty() || target.starts_with('/') || target.contains('\\') {
        return false;
    }
    let mut depth = path.matches('/').count() as i64;
    for part in target.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                depth -= 1;
                if depth < 0 {
                    return false;
                }
            }
            _ => depth += 1,
        }
    }
    true
}

/// One path of a scanned bundle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scanned {
    pub path: String,
    pub kind: ScannedKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScannedKind {
    Dir {
        mode: u32,
    },
    File {
        mode: u32,
        bytes: u64,
        /// The whole file's hash, when asked for.
        sha256: Option<Digest>,
        pieces: Vec<(Range<u64>, Digest)>,
    },
    Symlink {
        target: String,
    },
}

/// The ranges a file of `len` bytes is cut into: a pack's own layout, or the whole file,
/// with ranges over [`PIECE_BYTES`] cut into pieces of that size.
pub fn piece_ranges(path: &Path, len: u64) -> Vec<Range<u64>> {
    let mut magic = [0u8; 8];
    let is_pack = fs::File::open(path)
        .and_then(|mut f| f.read_exact(&mut magic))
        .is_ok()
        && magic == canopy_assets::MAGIC;
    let covers = |ranges: &Vec<Range<u64>>| {
        ranges.first().is_some_and(|r| r.start == 0)
            && ranges.windows(2).all(|w| w[0].end == w[1].start)
            && ranges.last().is_some_and(|r| r.end == len)
    };
    let segments = is_pack
        .then(|| canopy_assets::pack_layout(path).ok())
        .flatten()
        .filter(covers)
        .unwrap_or_else(|| {
            if len == 0 {
                Vec::new()
            } else {
                std::iter::once(0..len).collect()
            }
        });
    let mut pieces = Vec::with_capacity(segments.len());
    for segment in segments {
        let mut start = segment.start;
        while start < segment.end {
            let end = segment.end.min(start + PIECE_BYTES);
            pieces.push(start..end);
            start = end;
        }
    }
    pieces
}

/// Every path under `root` (not `root` itself), sorted by path, with its pieces hashed in
/// parallel and, with `whole_files`, each file's own hash.
pub fn scan(root: &Path, whole_files: bool) -> Result<Vec<Scanned>, ManifestError> {
    let mut walked = Vec::new();
    walk(root, root, &mut walked)?;
    walked.sort_by(|a, b| a.0.cmp(&b.0));

    // Hash jobs: (file index, range); a whole-file hash equals a one-piece file's piece.
    let mut jobs: Vec<(usize, Range<u64>)> = Vec::new();
    let mut pieces_of: Vec<Vec<Range<u64>>> = Vec::with_capacity(walked.len());
    for (i, (path, node)) in walked.iter().enumerate() {
        let ranges = match node {
            Walked::File { bytes, .. } => {
                let ranges = piece_ranges(&root.join(path), *bytes);
                let one = ranges.len() == 1;
                if whole_files && !one && *bytes > 0 {
                    jobs.push((i, 0..*bytes));
                }
                jobs.extend(ranges.iter().map(|r| (i, r.clone())));
                ranges
            }
            _ => Vec::new(),
        };
        pieces_of.push(ranges);
    }
    // The largest jobs first, so a long one does not finish last.
    let mut order: Vec<usize> = (0..jobs.len()).collect();
    order.sort_by_key(|&j| std::cmp::Reverse(jobs[j].1.end - jobs[j].1.start));
    let paths: Vec<PathBuf> = walked.iter().map(|(p, _)| root.join(p)).collect();
    let digests = hash_ranges(&paths, &jobs, &order)?;
    let mut found: BTreeMap<(usize, u64, u64), Digest> = BTreeMap::new();
    for ((file, range), digest) in jobs.iter().zip(digests) {
        found.insert((*file, range.start, range.end), digest);
    }

    let mut out = Vec::with_capacity(walked.len());
    for (i, (path, node)) in walked.into_iter().enumerate() {
        let kind = match node {
            Walked::Dir { mode } => ScannedKind::Dir { mode },
            Walked::Symlink { target } => ScannedKind::Symlink { target },
            Walked::File { mode, bytes } => {
                let pieces: Vec<(Range<u64>, Digest)> = pieces_of[i]
                    .iter()
                    .map(|r| (r.clone(), found[&(i, r.start, r.end)]))
                    .collect();
                let sha256 = whole_files.then(|| {
                    if bytes == 0 {
                        Digest::of(&[])
                    } else if pieces.len() == 1 {
                        pieces[0].1
                    } else {
                        found[&(i, 0, bytes)]
                    }
                });
                ScannedKind::File {
                    mode,
                    bytes,
                    sha256,
                    pieces,
                }
            }
        };
        out.push(Scanned { path, kind });
    }
    Ok(out)
}

enum Walked {
    Dir { mode: u32 },
    File { mode: u32, bytes: u64 },
    Symlink { target: String },
}

fn walk(root: &Path, dir: &Path, out: &mut Vec<(String, Walked)>) -> Result<(), ManifestError> {
    for item in fs::read_dir(dir).map_err(io_at(dir))? {
        let item = item.map_err(io_at(dir))?;
        let path = item.path();
        let rel = path
            .strip_prefix(root)
            .ok()
            .and_then(|p| {
                p.components()
                    .map(|c| c.as_os_str().to_str())
                    .collect::<Option<Vec<_>>>()
            })
            .map(|parts| parts.join("/"))
            .ok_or_else(|| invalid(format!("{} is not a plain UTF-8 path", path.display())))?;
        let meta = fs::symlink_metadata(&path).map_err(io_at(&path))?;
        if meta.file_type().is_symlink() {
            let target = fs::read_link(&path).map_err(io_at(&path))?;
            let target = target
                .to_str()
                .ok_or_else(|| invalid(format!("{} links to a non-UTF-8 path", path.display())))?
                .to_owned();
            out.push((rel, Walked::Symlink { target }));
        } else if meta.is_dir() {
            out.push((
                rel,
                Walked::Dir {
                    mode: mode_of(&meta, 0o755),
                },
            ));
            walk(root, &path, out)?;
        } else if meta.is_file() {
            out.push((
                rel,
                Walked::File {
                    mode: mode_of(&meta, 0o644),
                    bytes: meta.len(),
                },
            ));
        } else {
            return Err(invalid(format!(
                "{} is not a file, folder or link",
                path.display()
            )));
        }
    }
    Ok(())
}

#[cfg(unix)]
fn mode_of(meta: &fs::Metadata, _default: u32) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    meta.permissions().mode() & 0o777
}

#[cfg(not(unix))]
fn mode_of(_meta: &fs::Metadata, default: u32) -> u32 {
    default
}

/// SHA-256 of each `(file, range)` job, read and hashed on every core.
fn hash_ranges(
    files: &[PathBuf],
    jobs: &[(usize, Range<u64>)],
    order: &[usize],
) -> Result<Vec<Digest>, ManifestError> {
    let _span = tracing::info_span!("hash_ranges", jobs = jobs.len()).entered();
    let next = AtomicUsize::new(0);
    let results = Mutex::new(vec![Digest([0; 32]); jobs.len()]);
    let failure: Mutex<Option<ManifestError>> = Mutex::new(None);
    let threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4)
        .min(jobs.len().max(1));
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                let mut buffer = vec![0u8; 1 << 20];
                let mut open: Option<(usize, fs::File)> = None;
                loop {
                    let n = next.fetch_add(1, Ordering::Relaxed);
                    if n >= order.len() || failure.lock().unwrap().is_some() {
                        return;
                    }
                    let job = order[n];
                    let (file, range) = &jobs[job];
                    let path = &files[*file];
                    let result = (|| -> io::Result<Digest> {
                        if open.as_ref().is_none_or(|(i, _)| i != file) {
                            open = Some((*file, fs::File::open(path)?));
                        }
                        let handle = &mut open.as_mut().expect("opened").1;
                        handle.seek(SeekFrom::Start(range.start))?;
                        let mut left = range.end - range.start;
                        let mut hash = Sha256::new();
                        while left > 0 {
                            let n = buffer.len().min(left as usize);
                            handle.read_exact(&mut buffer[..n])?;
                            hash.update(&buffer[..n]);
                            left -= n as u64;
                        }
                        Ok(Digest(hash.finalize().into()))
                    })();
                    match result {
                        Ok(digest) => results.lock().unwrap()[job] = digest,
                        Err(source) => {
                            *failure.lock().unwrap() = Some(ManifestError::Io {
                                path: path.clone(),
                                source,
                            });
                            return;
                        }
                    }
                }
            });
        }
    });
    match failure.into_inner().unwrap() {
        Some(error) => Err(error),
        None => Ok(results.into_inner().unwrap()),
    }
}

/// Compresses a piece as it is served.
pub fn compress_piece(bytes: &[u8]) -> io::Result<Vec<u8>> {
    zstd::bulk::compress(bytes, ZSTD_LEVEL)
}

/// Decompresses a served piece and checks it is `piece`.
pub fn decompress_piece(packed: &[u8], piece: &Piece) -> Result<Vec<u8>, ManifestError> {
    let bytes = zstd::bulk::decompress(packed, piece.bytes as usize)
        .map_err(|e| invalid(format!("piece {} does not decompress: {e}", piece.sha256)))?;
    if bytes.len() as u64 != piece.bytes || Digest::of(&bytes) != piece.sha256 {
        return Err(invalid(format!(
            "piece {} is not what the manifest says",
            piece.sha256
        )));
    }
    Ok(bytes)
}

/// A scanned file's pieces: where each is and its hash.
type Pieces = Vec<(Range<u64>, Digest)>;

/// The pieces of an installed bundle, by hash: what an update need not download.
pub struct Local {
    root: PathBuf,
    files: Vec<(String, Pieces)>,
    by_digest: BTreeMap<Digest, (usize, Range<u64>)>,
    /// Files by their pieces (lengths and hashes): an unchanged file is copied whole.
    by_pieces: BTreeMap<Vec<(u64, Digest)>, usize>,
}

impl Local {
    /// Scans the installed bundle at `root` (the pack is read along its own index).
    pub fn index(root: &Path) -> Result<Self, ManifestError> {
        let _span = tracing::info_span!("index_installed_bundle").entered();
        let mut local = Local {
            root: root.to_owned(),
            files: Vec::new(),
            by_digest: BTreeMap::new(),
            by_pieces: BTreeMap::new(),
        };
        for scanned in scan(root, false)? {
            if let ScannedKind::File { pieces, .. } = scanned.kind {
                let i = local.files.len();
                for (range, digest) in &pieces {
                    local.by_digest.entry(*digest).or_insert((i, range.clone()));
                }
                local
                    .by_pieces
                    .entry(pieces.iter().map(|(r, d)| (r.end - r.start, *d)).collect())
                    .or_insert(i);
                local.files.push((scanned.path, pieces));
            }
        }
        Ok(local)
    }

    pub fn has(&self, digest: &Digest) -> bool {
        self.by_digest.contains_key(digest)
    }

    /// An installed file with exactly these pieces, relative to the bundle.
    fn same_file(&self, pieces: &[Piece]) -> Option<&str> {
        let key: Vec<(u64, Digest)> = pieces.iter().map(|p| (p.bytes, p.sha256)).collect();
        self.by_pieces.get(&key).map(|&i| self.files[i].0.as_str())
    }

    /// Reads an installed piece.
    fn read(&self, digest: &Digest) -> Result<Option<Vec<u8>>, ManifestError> {
        let Some((file, range)) = self.by_digest.get(digest) else {
            return Ok(None);
        };
        let path = self.root.join(&self.files[*file].0);
        let mut handle = fs::File::open(&path).map_err(io_at(&path))?;
        handle
            .seek(SeekFrom::Start(range.start))
            .map_err(io_at(&path))?;
        let mut bytes = vec![0u8; (range.end - range.start) as usize];
        handle.read_exact(&mut bytes).map_err(io_at(&path))?;
        Ok(Some(bytes))
    }
}

/// What an update from the installed copy downloads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    /// The distinct pieces the installed copy lacks.
    pub missing: Vec<Piece>,
    /// Their compressed size: the download.
    pub download: u64,
    /// Their uncompressed size.
    pub missing_bytes: u64,
    /// The distinct pieces' size taken from the installed copy.
    pub reused_bytes: u64,
}

pub fn plan(manifest: &Manifest, local: &Local) -> Plan {
    let mut plan = Plan {
        missing: Vec::new(),
        download: 0,
        missing_bytes: 0,
        reused_bytes: 0,
    };
    for piece in manifest.unique_pieces() {
        if local.has(&piece.sha256) {
            plan.reused_bytes += piece.bytes;
        } else {
            plan.download += piece.packed;
            plan.missing_bytes += piece.bytes;
            plan.missing.push(piece.clone());
        }
    }
    plan
}

/// Where a downloaded piece is kept: `<dir>/<sha256>`, uncompressed and verified.
pub fn downloaded_piece(dir: &Path, digest: &Digest) -> PathBuf {
    dir.join(digest.hex())
}

/// Builds the manifest's bundle at `out` (which must not exist) from the installed copy
/// and the downloaded pieces in `downloaded` ([`downloaded_piece`]): unchanged files are
/// copied (cloned on APFS), the others written piece by piece; modes and links as the
/// manifest says. Check the result with [`verify_tree`].
pub fn assemble(
    manifest: &Manifest,
    local: &Local,
    downloaded: &Path,
    out: &Path,
) -> Result<(), ManifestError> {
    let _span = tracing::info_span!("assemble_bundle").entered();
    fs::create_dir(out).map_err(io_at(out))?;
    let mut dirs = Vec::new();
    for entry in &manifest.files {
        let target = out.join(entry.path());
        match entry {
            Entry::Dir { mode, .. } => {
                fs::create_dir(&target).map_err(io_at(&target))?;
                dirs.push((target, *mode));
            }
            Entry::Symlink { target: link, .. } => symlink(link, &target)?,
            Entry::File { mode, pieces, .. } => {
                match local.same_file(pieces) {
                    Some(source) if !pieces.is_empty() => {
                        fs::copy(local.root.join(source), &target).map_err(io_at(&target))?;
                    }
                    _ => write_pieces(local, downloaded, pieces, &target)?,
                }
                set_mode(&target, *mode)?;
            }
        }
    }
    // Folder modes last, deepest first, in case one is not writable.
    for (dir, mode) in dirs.iter().rev() {
        set_mode(dir, *mode)?;
    }
    Ok(())
}

fn write_pieces(
    local: &Local,
    downloaded: &Path,
    pieces: &[Piece],
    target: &Path,
) -> Result<(), ManifestError> {
    let file = fs::File::create(target).map_err(io_at(target))?;
    let mut writer = io::BufWriter::with_capacity(1 << 20, file);
    for piece in pieces {
        let bytes = match local.read(&piece.sha256)? {
            Some(bytes) => bytes,
            None => {
                let path = downloaded_piece(downloaded, &piece.sha256);
                fs::read(&path).map_err(io_at(&path))?
            }
        };
        if bytes.len() as u64 != piece.bytes {
            return Err(invalid(format!(
                "piece {} has the wrong size",
                piece.sha256
            )));
        }
        writer.write_all(&bytes).map_err(io_at(target))?;
    }
    let file = writer.into_inner().map_err(|e| ManifestError::Io {
        path: target.to_owned(),
        source: e.into_error(),
    })?;
    file.sync_all().map_err(io_at(target))
}

#[cfg(unix)]
fn symlink(link: &str, at: &Path) -> Result<(), ManifestError> {
    std::os::unix::fs::symlink(link, at).map_err(io_at(at))
}

#[cfg(not(unix))]
fn symlink(_link: &str, at: &Path) -> Result<(), ManifestError> {
    Err(invalid(format!(
        "{}: links are not rebuilt on this platform",
        at.display()
    )))
}

#[cfg(unix)]
fn set_mode(path: &Path, mode: u32) -> Result<(), ManifestError> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).map_err(io_at(path))
}

#[cfg(not(unix))]
fn set_mode(_path: &Path, _mode: u32) -> Result<(), ManifestError> {
    Ok(())
}

/// Checks that the tree at `root` is exactly the manifest's: the same paths, kinds, modes
/// and links, and every file's size and SHA-256.
pub fn verify_tree(manifest: &Manifest, root: &Path) -> Result<(), ManifestError> {
    let _span = tracing::info_span!("verify_bundle").entered();
    let mut walked = Vec::new();
    walk(root, root, &mut walked)?;
    walked.sort_by(|a, b| a.0.cmp(&b.0));
    if walked.len() != manifest.files.len() {
        return Err(invalid(format!(
            "the bundle has {} paths, the manifest {}",
            walked.len(),
            manifest.files.len()
        )));
    }
    let mut paths = Vec::new();
    let mut jobs = Vec::new();
    let mut expected = Vec::new();
    for ((path, node), entry) in walked.iter().zip(&manifest.files) {
        if path != entry.path() {
            return Err(invalid(format!("{path} is not in the manifest")));
        }
        match (node, entry) {
            (Walked::Dir { mode }, Entry::Dir { mode: want, .. }) if mode == want => {}
            (Walked::Symlink { target }, Entry::Symlink { target: want, .. }) if target == want => {
            }
            (
                Walked::File { mode, bytes },
                Entry::File {
                    mode: want_mode,
                    bytes: want_bytes,
                    sha256,
                    ..
                },
            ) if mode == want_mode && bytes == want_bytes => {
                jobs.push((paths.len(), 0..*bytes));
                paths.push(root.join(path));
                expected.push((path.as_str(), *sha256));
            }
            _ => return Err(invalid(format!("{path} differs from the manifest"))),
        }
    }
    let order: Vec<usize> = {
        let mut order: Vec<usize> = (0..jobs.len()).collect();
        order.sort_by_key(|&j| std::cmp::Reverse(jobs[j].1.end));
        order
    };
    let digests = hash_ranges(&paths, &jobs, &order)?;
    for ((path, want), found) in expected.into_iter().zip(digests) {
        if found != want {
            return Err(invalid(format!("{path} has the wrong contents")));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use canopy_assets::{BlobBuilder, DataMeta, EntryKind, PackWriter};

    pub(crate) fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("canopy-manifest-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A pack of data entries, in this order.
    fn pack(path: &Path, entries: &[(&str, Vec<u8>)]) {
        let mut writer = PackWriter::new(io::Cursor::new(Vec::new())).unwrap();
        for (name, bytes) in entries {
            let mut blob = BlobBuilder::new();
            let span = blob.push_bytes(bytes);
            let location = writer
                .write_blob(&blob.finish(EntryKind::Data, &DataMeta { bytes: span }))
                .unwrap();
            writer.add_entry((*name).to_string(), EntryKind::Data, location);
        }
        fs::write(path, writer.finish([1; 32]).unwrap().into_inner()).unwrap();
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

    #[test]
    fn pack_pieces_follow_blobs_and_survive_moves() {
        let dir = scratch("layout");
        let big = noise(9, PIECE_BYTES as usize + 1000);
        let a = dir.join("a.pack");
        pack(
            &a,
            &[
                ("x", noise(1, 1000)),
                ("y", noise(2, 333)),
                ("z", big.clone()),
            ],
        );
        // Another asset first and `y` changed: `x` and `z` move but keep their pieces.
        let b = dir.join("b.pack");
        pack(
            &b,
            &[
                ("w", noise(4, 50)),
                ("x", noise(1, 1000)),
                ("y", noise(3, 333)),
                ("z", big),
            ],
        );
        let ranges = |p: &Path| piece_ranges(p, fs::metadata(p).unwrap().len());
        let (ra, rb) = (ranges(&a), ranges(&b));
        // Header, x, y, z in two pieces, index.
        assert_eq!(ra.len(), 6);
        assert_eq!(rb.len(), 7);
        assert!(ra.iter().all(|r| r.end - r.start <= PIECE_BYTES));
        let digests = |p: &Path, rs: &[Range<u64>]| -> BTreeSet<Digest> {
            let bytes = fs::read(p).unwrap();
            rs.iter()
                .map(|r| Digest::of(&bytes[r.start as usize..r.end as usize]))
                .collect()
        };
        let (da, db) = (digests(&a, &ra), digests(&b, &rb));
        // x and the two pieces of z are shared; header, y and index differ.
        assert_eq!(da.intersection(&db).count(), 3);
        // Not a pack, or empty: the whole file, cut at the piece size.
        let plain = dir.join("plain");
        fs::write(&plain, noise(5, 100)).unwrap();
        assert_eq!(ranges(&plain), std::iter::once(0..100).collect::<Vec<_>>());
        assert_eq!(piece_ranges(&plain, 0), Vec::<Range<u64>>::new());
        let long = PIECE_BYTES * 2 + 1;
        assert_eq!(
            piece_ranges(&plain, long),
            [
                0..PIECE_BYTES,
                PIECE_BYTES..PIECE_BYTES * 2,
                PIECE_BYTES * 2..long
            ]
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    /// A bundle: a pack, an executable, a plain file, a link and an empty folder.
    fn bundle(at: &Path, assets: &[(&str, Vec<u8>)], binary: &[u8]) {
        fs::create_dir_all(at.join("Contents/MacOS")).unwrap();
        fs::create_dir_all(at.join("Contents/Resources/data/empty")).unwrap();
        fs::write(at.join("Contents/Info.plist"), b"<plist/>").unwrap();
        fs::write(at.join("Contents/MacOS/game"), binary).unwrap();
        pack(&at.join("Contents/Resources/data/canopy.pack"), assets);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(
                at.join("Contents/MacOS/game"),
                fs::Permissions::from_mode(0o755),
            )
            .unwrap();
            std::os::unix::fs::symlink("data/canopy.pack", at.join("Contents/Resources/pack"))
                .unwrap();
        }
    }

    fn manifest_of(root: &Path) -> Manifest {
        let scanned = scan(root, true).unwrap();
        let packed = |d: &Digest| Some(d.0[0] as u64 + 1);
        Manifest::from_scan(
            &scanned,
            "0.6.0".parse().unwrap(),
            "darwin-aarch64",
            "Game.app",
            "https://cdn.test/chunks/",
            packed,
        )
        .unwrap()
    }

    #[test]
    fn an_update_downloads_only_changed_pieces_and_rebuilds_the_bundle_exactly() {
        let dir = scratch("assemble");
        let (a, b) = (dir.join("a/Game.app"), dir.join("b/Game.app"));
        let big = noise(7, PIECE_BYTES as usize * 2 + 5);
        bundle(
            &a,
            &[
                ("m", noise(1, 4000)),
                ("t", big.clone()),
                ("s", noise(2, 900)),
            ],
            b"old binary",
        );
        // B: one asset changed, one added, the rest moved; a new binary.
        bundle(
            &b,
            &[
                ("a", noise(3, 100)),
                ("m", noise(1, 4000)),
                ("s", noise(5, 900)),
                ("t", big),
            ],
            b"new binary",
        );
        let manifest = manifest_of(&b);
        assert!(
            manifest
                .files
                .iter()
                .any(|e| matches!(e, Entry::Symlink { .. }))
        );
        let local = Local::index(&a).unwrap();
        let plan = plan(&manifest, &local);
        // The binary, the pack's header, `a`, `s` and the index are new; `m`, the three
        // pieces of `t`, the plist and the link's target are reused.
        assert_eq!(plan.missing.len(), 5, "{:?}", plan.missing);
        assert!(plan.reused_bytes > PIECE_BYTES * 2);
        assert_eq!(
            plan.download,
            plan.missing.iter().map(|p| p.packed).sum::<u64>()
        );

        // Download: the missing pieces from B's bytes.
        let downloaded = dir.join("pieces");
        fs::create_dir_all(&downloaded).unwrap();
        let all = scan(&b, false).unwrap();
        for piece in &plan.missing {
            let (path, range) = all
                .iter()
                .find_map(|s| match &s.kind {
                    ScannedKind::File { pieces, .. } => pieces
                        .iter()
                        .find(|(_, d)| *d == piece.sha256)
                        .map(|(r, _)| (s.path.clone(), r.clone())),
                    _ => None,
                })
                .unwrap();
            let bytes = fs::read(b.join(path)).unwrap();
            let packed = compress_piece(&bytes[range.start as usize..range.end as usize]).unwrap();
            let unpacked = decompress_piece(&packed, piece).unwrap();
            fs::write(downloaded_piece(&downloaded, &piece.sha256), unpacked).unwrap();
        }
        let out = dir.join("out.app");
        assemble(&manifest, &local, &downloaded, &out).unwrap();
        verify_tree(&manifest, &out).unwrap();
        assert_eq!(scan(&out, true).unwrap(), scan(&b, true).unwrap());

        // A corrupted piece is caught when it is decompressed, and a tampered file by the
        // final check.
        let first = &plan.missing[0];
        assert!(decompress_piece(&compress_piece(b"other").unwrap(), first).is_err());
        fs::write(out.join("Contents/Info.plist"), b"<plist>x</plist>").unwrap();
        assert!(verify_tree(&manifest, &out).is_err());
        fs::write(out.join("Contents/Info.plist"), b"<plist/>").unwrap();
        fs::write(out.join("Contents/extra"), b"").unwrap();
        assert!(verify_tree(&manifest, &out).is_err());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn manifests_refuse_what_could_escape_or_not_cover() {
        let piece = |offset, bytes| Piece {
            offset,
            bytes,
            sha256: Digest([1; 32]),
            packed: 5,
        };
        let manifest = |files: Vec<Entry>| Manifest {
            schema_version: SCHEMA,
            version: "0.6.0".parse().unwrap(),
            platform: "darwin-aarch64".into(),
            bundle: "Game.app".into(),
            pieces: "https://cdn.test/chunks/".into(),
            files,
        };
        let dir = |path: &str| Entry::Dir {
            path: path.into(),
            mode: 0o755,
        };
        let file = |path: &str, pieces: Vec<Piece>| Entry::File {
            path: path.into(),
            mode: 0o644,
            bytes: pieces.iter().map(|p| p.bytes).sum(),
            sha256: Digest([2; 32]),
            pieces,
        };
        let link = |path: &str, target: &str| Entry::Symlink {
            path: path.into(),
            target: target.into(),
        };
        let good = manifest(vec![
            dir("Contents"),
            file("Contents/a", vec![piece(0, 10), piece(10, 5)]),
            link("Contents/b", "a"),
            dir("Contents/c"),
            link("Contents/c/d", "../a"),
            file("Contents/e", vec![]),
        ]);
        good.validate().unwrap();
        let round: Manifest = serde_json::from_str(&serde_json::to_string(&good).unwrap()).unwrap();
        assert_eq!(round, good);
        assert_eq!(good.unique_pieces().len(), 1);

        for bad in [
            vec![file("../a", vec![])],
            vec![file("a/b", vec![])],
            vec![dir("a"), dir("a")],
            vec![file("b", vec![]), file("a", vec![])],
            vec![link("a", "/etc/passwd")],
            vec![link("a", "../outside")],
            vec![file("a", vec![piece(0, 10), piece(11, 5)])],
            vec![file("a", vec![piece(0, PIECE_BYTES + 1)])],
            vec![Entry::File {
                path: "a".into(),
                mode: 0o644,
                bytes: 11,
                sha256: Digest([2; 32]),
                pieces: vec![piece(0, 10)],
            }],
            vec![Entry::Dir {
                path: "a".into(),
                mode: 0o4755,
            }],
        ] {
            assert!(manifest(bad.clone()).validate().is_err(), "{bad:?}");
        }
        let mut http = good.clone();
        http.pieces = "http://cdn.test/chunks/".into();
        assert!(http.validate().is_err());
        assert!(Digest::parse(&"A".repeat(64)).is_none());
        assert_eq!(
            Digest::parse(&Digest([0xab; 32]).hex()),
            Some(Digest([0xab; 32]))
        );
    }
}
