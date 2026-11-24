//! The offline cooker: reads the published data folder exactly as it is mirrored (D9) and
//! writes the runtime asset pack (`canopy-assets`) to `<out>/canopy.pack`.
//!
//! Cooking is incremental (only jobs whose inputs changed run), parallel (jobs and BC7
//! strips on every core) and deterministic (the same inputs give a byte-identical pack).

// The prebuilt ISPC kernels lack a macOS platform load command; the linker notes it.
#![cfg_attr(test, allow(linker_messages))]

pub mod anim;
mod cache;
pub mod diag;
pub mod effects;
mod inspect;
mod lod;
pub mod math;
pub mod model;
pub mod plan;
mod ragdoll;
pub mod sound;
pub mod texture;

use anyhow::{Context, Result, bail};
use cache::{COOK_VERSION, Cache, Hash, JobEntry, JobRecord, hex};
use canopy_assets::{BlobBuilder, DataMeta, EntryKind, FORMAT_VERSION, Pack, PackWriter};
use diag::{Diagnostic, Diagnostics, Severity};
use plan::Job;
use rayon::prelude::*;
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fs,
    io::{BufWriter, Read},
    path::{Path, PathBuf},
    time::Instant,
};
use texture::{Image, TextureParams};

pub use inspect::{inspect, stats};

/// File name of the pack inside the output folder.
pub const PACK_FILE: &str = "canopy.pack";
/// File name of the release's pack inside the output folder (`--release`): the pack
/// without the art of what a release leaves out of the campaigns (D110).
pub const RELEASE_PACK_FILE: &str = "release.pack";

#[derive(Debug, Clone)]
pub struct Options {
    /// The data folder (holding `base/`).
    pub data: PathBuf,
    /// Where the pack and the cache go (`target/cooked`).
    pub out: PathBuf,
    /// Ignore the cache and the up-to-date check.
    pub force: bool,
    /// Skip sources that are Git LFS pointers instead of failing (CI packaging).
    pub allow_lfs_pointers: bool,
    /// Also write the release's pack ([`RELEASE_PACK_FILE`]) for packaging.
    pub release: bool,
    /// Resident bytes all effect images may take instead of
    /// [`effects::MAX_RESIDENT_BYTES`] (the effect lab's imported reference effects; never
    /// for the game's own pack).
    pub effect_budget: Option<u64>,
}

#[derive(Debug, Default)]
pub struct Timings {
    pub plan: f64,
    pub hash: f64,
    pub cook: f64,
    pub link: f64,
}

#[derive(Debug, Default)]
pub struct Report {
    pub pack: PathBuf,
    pub jobs: usize,
    /// Jobs that ran (the rest came from the cache).
    pub cooked: usize,
    /// Nothing changed: the pack was left alone.
    pub up_to_date: bool,
    pub entries: usize,
    pub pack_bytes: u64,
    /// Bytes of every source file cooked.
    pub source_bytes: u64,
    /// Outputs deliberately not cooked, with the reason.
    pub skipped: Vec<(String, &'static str)>,
    /// Problems in the inputs, from every job (cached ones included).
    pub diagnostics: Vec<Diagnostic>,
    pub timings: Timings,
}

impl Report {
    pub fn errors(&self) -> usize {
        self.diagnostics
            .iter()
            .filter(|d| d.severity == Severity::Error)
            .count()
    }
}

/// Cooks the data folder into `<out>/canopy.pack`.
pub fn cook(options: &Options) -> Result<Report> {
    let _span = tracing::info_span!("cook").entered();
    let mut report = Report {
        pack: options.out.join(PACK_FILE),
        ..Report::default()
    };
    let start = Instant::now();
    let inputs = plan::Inputs::load(&options.data)
        .map_err(|e| anyhow::anyhow!("the published data does not load:\n{e}"))?;
    let mut plan = plan::plan(&inputs);
    if let Some(budget) = options.effect_budget {
        for job in &mut plan.jobs {
            if let Job::Effects { budget: b, .. } = job {
                *b = budget;
            }
        }
    }
    let locator = &inputs.locator;
    let withheld = stage_documents(
        &options.data.join(canopy_content::BASE_DIR),
        &options.out.join(canopy_content::BASE_DIR),
    )
    .context("staging the base package's documents")?;
    report.skipped = plan.skipped;
    for path in plan.unknown {
        report.diagnostics.push(Diagnostic {
            severity: Severity::Warning,
            source: path,
            message: "output of an unknown type, not cooked".into(),
        });
    }
    report.timings.plan = start.elapsed().as_secs_f64();

    let start = Instant::now();
    fs::create_dir_all(&options.out)
        .with_context(|| format!("cannot create {}", options.out.display()))?;
    let mut cache = Cache::open(&options.out)?;
    let paths: BTreeSet<&str> = plan.jobs.iter().flat_map(Job::sources).collect();
    let sources = cache.hash_sources(locator, &paths)?;
    cache.save_stamps()?;
    report.timings.hash = start.elapsed().as_secs_f64();

    // Jobs whose sources are LFS pointers have no art to cook.
    let mut jobs = Vec::new();
    let mut pointers = Vec::new();
    for job in plan.jobs {
        if job.sources().iter().any(|s| sources[*s].lfs_pointer) {
            pointers.push(job.label().to_owned());
        } else {
            jobs.push(job);
        }
    }
    if !pointers.is_empty() {
        if !options.allow_lfs_pointers {
            bail!(
                "{} sources are Git LFS pointers, not files (first: {}); run `git lfs pull`",
                pointers.len(),
                pointers[0]
            );
        }
        report.diagnostics.push(Diagnostic {
            severity: Severity::Warning,
            source: "assets".into(),
            message: format!(
                "{} sources are Git LFS pointers and were left out of the pack",
                pointers.len()
            ),
        });
    }
    report.jobs = jobs.len();
    report.source_bytes = jobs
        .iter()
        .flat_map(Job::sources)
        .map(|s| sources[s].len)
        .sum();

    let hashes: Vec<Hash> = jobs.iter().map(|job| job_hash(job, &sources)).collect();
    let digest = inputs_digest(&hashes);
    if !options.force && Pack::peek_header(&report.pack).is_some_and(|h| h.inputs_digest == digest)
    {
        report.up_to_date = true;
        for hash in &hashes {
            if let Some(record) = cache.job(hash) {
                report.diagnostics.extend(record.diagnostics);
            }
        }
        let pack = Pack::open(&report.pack)?;
        report.entries = pack.entries().len();
        report.pack_bytes = fs::metadata(&report.pack)?.len();
        if options.release {
            let records: Vec<JobRecord> = hashes
                .iter()
                .map(|h| cache.job(h).unwrap_or_default())
                .collect();
            link_release(&cache, &records, &options.out, digest, &withheld)?;
        }
        return Ok(report);
    }

    let start = Instant::now();
    let cached: Vec<Option<JobRecord>> = hashes
        .iter()
        .map(|h| if options.force { None } else { cache.job(h) })
        .collect();
    let mut todo: Vec<usize> = (0..jobs.len()).filter(|&i| cached[i].is_none()).collect();
    // Biggest first, so one large model does not finish alone at the end.
    todo.sort_by_key(|&i| {
        std::cmp::Reverse(
            jobs[i]
                .sources()
                .iter()
                .map(|s| sources[*s].len)
                .sum::<u64>(),
        )
    });
    report.cooked = todo.len();
    let fresh: Vec<(usize, Result<JobRecord>)> = todo
        .par_iter()
        .map(|&i| {
            let record = run(&jobs[i], locator, &cache, options.force);
            if let Ok(record) = &record {
                cache.store_job(&hashes[i], record)?;
            }
            Ok((i, record))
        })
        .collect::<Result<_>>()?;
    let mut records = cached;
    for (i, record) in fresh {
        records[i] = Some(record.with_context(|| format!("cooking {}", jobs[i].label()))?);
    }
    let records: Vec<JobRecord> = records.into_iter().map(Option::unwrap_or_default).collect();
    report.timings.cook = start.elapsed().as_secs_f64();
    for record in &records {
        report
            .diagnostics
            .extend(record.diagnostics.iter().cloned());
    }
    if report.errors() > 0 {
        return Ok(report);
    }

    let start = Instant::now();
    let entries = link(&cache, &records, &report.pack, digest, |_| true)?;
    report.entries = entries;
    if options.release {
        link_release(&cache, &records, &options.out, digest, &withheld)?;
    }
    report.pack_bytes = fs::metadata(&report.pack)?.len();
    let job_keys: BTreeSet<String> = hashes.iter().map(hex).collect();
    let blob_keys: BTreeSet<String> = records
        .iter()
        .flat_map(|r| &r.entries)
        .map(|e| e.blob.clone())
        .collect();
    cache.collect_garbage(&job_keys, &blob_keys)?;
    report.timings.link = start.elapsed().as_secs_f64();
    Ok(report)
}

fn job_hash(job: &Job, sources: &BTreeMap<String, cache::SourceHash>) -> Hash {
    let mut hasher = blake3::Hasher::new();
    hasher.update(b"canopy-cook job");
    hasher.update(&COOK_VERSION.to_le_bytes());
    hasher.update(&FORMAT_VERSION.to_le_bytes());
    hasher.update(&serde_json::to_vec(job).expect("jobs serialise"));
    for source in job.sources() {
        hasher.update(&sources[source].hash);
    }
    *hasher.finalize().as_bytes()
}

fn inputs_digest(hashes: &[Hash]) -> Hash {
    let mut sorted = hashes.to_vec();
    sorted.sort();
    let mut hasher = blake3::Hasher::new();
    hasher.update(b"canopy-cook pack");
    hasher.update(&COOK_VERSION.to_le_bytes());
    hasher.update(&FORMAT_VERSION.to_le_bytes());
    for hash in &sorted {
        hasher.update(hash);
    }
    *hasher.finalize().as_bytes()
}

/// Writes the pack: the entries `keep` keeps, sorted by name, each distinct blob once.
fn link(
    cache: &Cache,
    records: &[JobRecord],
    pack: &Path,
    digest: Hash,
    keep: impl Fn(&str) -> bool,
) -> Result<usize> {
    let _span = tracing::info_span!("link").entered();
    let mut entries: Vec<&JobEntry> = records
        .iter()
        .flat_map(|r| &r.entries)
        .filter(|e| keep(&e.name))
        .collect();
    entries.sort_by(|a, b| a.name.cmp(&b.name));
    let tmp = pack.with_extension("pack.tmp");
    let file = fs::File::create(&tmp).with_context(|| format!("cannot write {}", tmp.display()))?;
    let mut writer = PackWriter::new(BufWriter::with_capacity(1 << 20, file))?;
    // Each distinct blob once: by cache key, and by content, since one texture cooked
    // under different keys (an image a model binds and the same image on its own, alike
    // once cooked) is still one texture.
    let mut written = HashMap::new();
    let mut by_content = HashMap::new();
    for entry in &entries {
        let location = match written.get(&entry.blob) {
            Some(&location) => location,
            None => {
                let bytes = fs::read(cache.blob_path(&entry.blob))?;
                let content = *blake3::hash(&bytes).as_bytes();
                let location = match by_content.get(&content) {
                    Some(&location) => location,
                    None => {
                        let location = writer.write_blob(&bytes)?;
                        by_content.insert(content, location);
                        location
                    }
                };
                written.insert(entry.blob.clone(), location);
                location
            }
        };
        writer.add_entry(entry.name.clone(), entry.kind, location);
    }
    writer
        .finish(digest)?
        .into_inner()
        .map_err(|e| e.into_error())?
        .sync_all()?;
    fs::rename(&tmp, pack)?;
    Ok(entries.len())
}

/// Writes the release's pack beside the pack: without the entries of `withheld`.
fn link_release(
    cache: &Cache,
    records: &[JobRecord],
    out: &Path,
    digest: Hash,
    withheld: &Withheld,
) -> Result<()> {
    let pack = out.join(RELEASE_PACK_FILE);
    let entries = link(cache, records, &pack, digest, |name| !withheld.holds(name))?;
    tracing::info!(
        entries,
        assets = withheld.assets.len(),
        previews = withheld.previews.len(),
        "release pack written"
    );
    Ok(())
}

/// What a release's pack leaves out: the art only trimmed campaign steps named, and the
/// previews of trimmed mission maps (D110).
#[derive(Debug, Default, PartialEq)]
pub struct Withheld {
    /// Asset ids: their entries are `<id>/<file>`.
    pub assets: BTreeSet<String>,
    /// Map preview entries.
    pub previews: BTreeSet<String>,
}

impl Withheld {
    /// Whether the pack entry `name` is left out.
    pub fn holds(&self, name: &str) -> bool {
        self.previews.contains(name)
            || name
                .split_once('/')
                .is_some_and(|(asset, _)| self.assets.contains(asset))
    }
}

/// Copies the documents of the base package (its identity files: JSON, Lua, map grids)
/// to `out`, replacing what was there: what a packaged game ships beside the pack, without
/// the asset files the pack replaces or the working sources. The campaigns are trimmed to
/// what a release ships; the answer is what the release's pack leaves out with them.
pub fn stage_documents(base: &Path, out: &Path) -> Result<Withheld> {
    fn walk(from: &Path, to: &Path) -> Result<()> {
        for entry in fs::read_dir(from)? {
            let entry = entry?;
            let name = entry.file_name();
            if name.to_string_lossy().starts_with('.') {
                continue;
            }
            let path = entry.path();
            if entry.file_type()?.is_dir() {
                walk(&path, &to.join(&name))?;
            } else if path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| canopy_content::package::IDENTITY_EXTENSIONS.contains(&e))
            {
                fs::create_dir_all(to)?;
                fs::copy(&path, to.join(&name))?;
            }
        }
        Ok(())
    }
    if out.exists() {
        fs::remove_dir_all(out)?;
    }
    walk(base, out)?;
    // A release ships the campaigns up to the early access line, without drafts or
    // outlines (D110).
    let campaigns = out.join("campaigns");
    if !campaigns.is_dir() {
        return Ok(Withheld::default());
    }
    let trimmed = canopy_content::campaign::release(&campaigns)
        .map_err(|e| anyhow::anyhow!("trimming the campaigns:\n{e}"))?;
    // Their art, unless a shipped document still names it; its staged asset files go too.
    let mut named = BTreeSet::new();
    let mut scripts = String::new();
    let mut files = Vec::new();
    staged_names(out, &mut named, &mut scripts, &mut files)?;
    let assets: BTreeSet<String> = trimmed
        .assets
        .into_iter()
        .filter(|id| !named.contains(id) && !scripts.contains(id.as_str()))
        .collect();
    for (id, file) in files {
        if assets.contains(&id) {
            fs::remove_file(&file)?;
        }
    }
    let previews = trimmed
        .maps
        .iter()
        .filter_map(|m| m.split_once('/'))
        .map(|(_, map)| format!("maps/{map}/{}", canopy_content::map::package::PREVIEW_FILE))
        .collect();
    tracing::info!(
        campaigns = ?trimmed.campaigns,
        steps = trimmed.steps.len(),
        maps = ?trimmed.maps,
        assets = ?assets,
        "campaigns trimmed for release"
    );
    Ok(Withheld { assets, previews })
}

/// The asset ids the staged documents below `dir` name (an asset's own `asset.json` aside),
/// the text of its scripts, and each staged `asset.json` with its id.
fn staged_names(
    dir: &Path,
    named: &mut BTreeSet<String>,
    scripts: &mut String,
    assets: &mut Vec<(String, PathBuf)>,
) -> Result<()> {
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if path.is_dir() {
            staged_names(&path, named, scripts, assets)?;
            continue;
        }
        match path.extension().and_then(|e| e.to_str()) {
            Some("json") => {
                let Ok(value) = serde_json::from_slice::<serde_json::Value>(&fs::read(&path)?)
                else {
                    continue;
                };
                if path.file_name().is_some_and(|n| n == "asset.json") {
                    if let Some(id) = value.get("id").and_then(serde_json::Value::as_str) {
                        assets.push((id.to_owned(), path));
                    }
                } else {
                    canopy_content::campaign::named_assets(&value, named);
                }
            }
            Some("lua") => scripts.push_str(&fs::read_to_string(&path)?),
            _ => {}
        }
    }
    Ok(())
}

fn read_source(data: &plan::Locator, path: &str) -> Result<Vec<u8>> {
    fs::read(data.path(path)).with_context(|| format!("cannot read {path}"))
}

/// Stores a job's blobs in the cache under their content hash.
struct Store<'a>(&'a Cache);

impl Store<'_> {
    fn entry(&self, name: String, kind: EntryKind, blob: Vec<u8>) -> Result<JobEntry> {
        let key = hex(blake3::hash(&blob).as_bytes());
        if !self.0.has_blob(&key) {
            self.0.store_blob(&key, &blob)?;
        }
        Ok(JobEntry {
            name,
            kind,
            blob: key,
        })
    }
}

/// Runs one job, storing its blobs in the cache.
fn run(job: &Job, data: &plan::Locator, cache: &Cache, force: bool) -> Result<JobRecord> {
    let _span = tracing::debug_span!("job", source = job.label()).entered();
    let mut diags = Diagnostics::new(job.label());
    let store = Store(cache);
    let entries = match job {
        Job::Model {
            path,
            asset,
            profile,
            faction,
            published,
        } => {
            let source = ModelJob {
                path,
                asset,
                profile,
                faction: *faction,
                published: published.as_deref(),
            };
            cook_model(&source, data, cache, force, &mut diags)?
        }
        Job::Image { path, params } => cook_image(path, *params, data, cache, force, &mut diags)?,
        Job::Tile { path, params } => cook_tile(path, *params, data, &store, &mut diags)?,
        Job::Data { path } => vec![cook_data(path, data, &store)?],
        Job::Sound { path } => match sound::cook(&read_source(data, path)?) {
            Ok(blob) => vec![store.entry(path.clone(), EntryKind::Sound, blob)?],
            Err(e) => {
                diags.error(format!("unreadable WAV: {e}"));
                Vec::new()
            }
        },
        Job::Grades { path } => cook_grades(path, data, &store, &mut diags)?,
        Job::Scenery { table } => {
            let blob = BlobBuilder::new().finish(EntryKind::Scenery, table);
            vec![store.entry(
                canopy_assets::SCENERY_ENTRY.to_owned(),
                EntryKind::Scenery,
                blob,
            )?]
        }
        Job::Effects {
            table,
            images,
            warnings,
            budget,
        } => {
            for warning in warnings {
                diags.warn(warning.clone());
            }
            for problem in effects::check_images(images, *budget, |path| read_source(data, path))? {
                diags.error(problem);
            }
            let blob = BlobBuilder::new().finish(EntryKind::Effects, table);
            vec![store.entry(
                canopy_assets::EFFECTS_ENTRY.to_owned(),
                EntryKind::Effects,
                blob,
            )?]
        }
    };
    Ok(JobRecord {
        entries,
        diagnostics: diags.list,
    })
}

/// A model job's declaration.
struct ModelJob<'a> {
    path: &'a str,
    asset: &'a str,
    profile: &'a str,
    faction: bool,
    published: Option<&'a canopy_content::assets::models::PublishedModel>,
}

/// A model and the images its materials sample, each texture through the texture cache.
fn cook_model(
    job: &ModelJob,
    data: &plan::Locator,
    cache: &Cache,
    force: bool,
    diags: &mut Diagnostics,
) -> Result<Vec<JobEntry>> {
    let bytes = read_source(data, job.path)?;
    let mut lods = Vec::new();
    let mut images = BTreeMap::new();
    if let Some(model) = job.published {
        for lod in &model.lods {
            lods.push(model::LodSource {
                name: lod.geometry.clone(),
                glb: read_source(data, &lod.geometry)?,
                screen_size: lod.screen_size.map(|s| s as f32),
            });
        }
        for (_, image) in model.textures.iter().flat_map(|t| t.slots.iter()) {
            if !images.contains_key(image) {
                images.insert(image.clone(), read_source(data, image)?);
            }
        }
    }
    let source = model::ModelSource {
        name: job.path,
        asset: job.asset,
        profile: job.profile,
        faction: job.faction,
        published: job.published,
        lods: &lods,
        images: &images,
    };
    let Some(cooked) = model::cook(&source, &bytes, diags) else {
        return Ok(Vec::new());
    };
    let mut entries =
        vec![Store(cache).entry(job.path.to_owned(), EntryKind::Model, cooked.blob)?];
    // A model's textures cook in parallel; their order stays the request order.
    let textures: Vec<std::io::Result<Result<JobEntry, String>>> = cooked
        .textures
        .into_par_iter()
        .map(|request| {
            let cooked =
                texture::cook_cached(cache, &request.bytes, request.select, request.params, force)?;
            Ok(cooked
                .map(|blob| JobEntry {
                    name: request.name.clone(),
                    kind: EntryKind::Texture,
                    blob,
                })
                .map_err(|e| format!("{}: undecodable image: {e}", request.name)))
        })
        .collect();
    for texture in textures {
        match texture? {
            Ok(entry) => entries.push(entry),
            Err(message) => diags.error(message),
        }
    }
    Ok(entries)
}

/// An image cooked on its own, through the texture cache as a model's images: one image
/// cooked alike for a model and on its own is encoded once and stored once.
fn cook_image(
    path: &str,
    params: TextureParams,
    data: &plan::Locator,
    cache: &Cache,
    force: bool,
    diags: &mut Diagnostics,
) -> Result<Vec<JobEntry>> {
    let bytes = read_source(data, path)?;
    Ok(
        match texture::cook_cached(cache, &bytes, texture::Select::Image, params, force)? {
            Ok(blob) => vec![JobEntry {
                name: path.to_owned(),
                kind: EntryKind::Texture,
                blob,
            }],
            Err(e) => {
                diags.error(format!("undecodable image: {e}"));
                Vec::new()
            }
        },
    )
}

/// A terrain tile: a gzipped square RGBA8 image.
fn cook_tile(
    path: &str,
    params: TextureParams,
    data: &plan::Locator,
    store: &Store,
    diags: &mut Diagnostics,
) -> Result<Vec<JobEntry>> {
    let bytes = gunzip(&read_source(data, path)?)?;
    let side = (bytes.len() / 4).isqrt();
    if side * side * 4 != bytes.len() || side == 0 {
        diags.error(format!(
            "terrain tile of {} bytes is not a square RGBA8 image",
            bytes.len()
        ));
        return Ok(Vec::new());
    }
    let image = Image {
        width: side as u32,
        height: side as u32,
        pixels: bytes,
    };
    Ok(vec![store.entry(
        path.to_owned(),
        EntryKind::Texture,
        texture::cook(&image, params),
    )?])
}

/// Data the game reads as it is (gunzipped when gzipped).
fn cook_data(path: &str, data: &plan::Locator, store: &Store) -> Result<JobEntry> {
    let raw = read_source(data, path)?;
    let bytes = if raw.starts_with(&[0x1f, 0x8b]) {
        gunzip(&raw)?
    } else {
        raw
    };
    let mut builder = BlobBuilder::new();
    let meta = DataMeta {
        bytes: builder.push_bytes(&bytes),
    };
    store.entry(
        path.to_owned(),
        EntryKind::Data,
        builder.finish(EntryKind::Data, &meta),
    )
}

fn cook_grades(
    path: &str,
    data: &plan::Locator,
    store: &Store,
    diags: &mut Diagnostics,
) -> Result<Vec<JobEntry>> {
    let mut entries = Vec::new();
    let mut errors = Vec::new();
    let grades = canopy_content::assets::textures::load_daytime_grades(
        Path::new("/"),
        &data.path(path).to_string_lossy(),
        &mut errors,
    )
    .context("colour grades no longer load")?;
    for (phase, volume) in [
        ("day", &grades.day),
        ("day_to_night", &grades.day_to_night),
        ("night", &grades.night),
        ("night_to_day", &grades.night_to_day),
        ("winter_day", &grades.winter_day),
    ] {
        match base64(&volume.rgba) {
            Some(rgba) if rgba.len() == (volume.size as usize).pow(3) * 4 => {
                entries.push(store.entry(
                    format!("{path}#{phase}"),
                    EntryKind::Texture,
                    texture::cook_volume(volume.size, &rgba),
                )?)
            }
            _ => diags.error(format!("grade {phase} is not {}³ RGBA texels", volume.size)),
        }
    }
    Ok(entries)
}

fn gunzip(bytes: &[u8]) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    flate2::read::GzDecoder::new(bytes)
        .read_to_end(&mut out)
        .context("not gzip data")?;
    Ok(out)
}

/// Standard padded base64.
fn base64(text: &str) -> Option<Vec<u8>> {
    fn value(c: u8) -> Option<u32> {
        Some(match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        } as u32)
    }
    let bytes = text.as_bytes();
    if !bytes.len().is_multiple_of(4) {
        return None;
    }
    let mut out = Vec::with_capacity(bytes.len() / 4 * 3);
    for chunk in bytes.chunks_exact(4) {
        let padding = chunk.iter().rev().take_while(|&&c| c == b'=').count();
        let mut n = 0u32;
        for &c in &chunk[..4 - padding] {
            n = (n << 6) | value(c)?;
        }
        n <<= 6 * padding as u32;
        let decoded = [(n >> 16) as u8, (n >> 8) as u8, n as u8];
        out.extend_from_slice(&decoded[..3 - padding]);
    }
    Some(out)
}

/// The data folder: `start` or the nearest ancestor holding the base package.
pub fn find_data(start: &Path) -> Option<PathBuf> {
    start
        .ancestors()
        .find(|dir| {
            dir.join(canopy_content::BASE_DIR)
                .join(canopy_content::package::MANIFEST)
                .is_file()
        })
        .map(Path::to_path_buf)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_decodes_padding() {
        assert_eq!(base64("aGVsbG8=").as_deref(), Some(&b"hello"[..]));
        assert_eq!(base64("aGk=").as_deref(), Some(&b"hi"[..]));
        assert_eq!(base64("aGV5").as_deref(), Some(&b"hey"[..]));
        assert_eq!(base64("a*=="), None);
    }
}
