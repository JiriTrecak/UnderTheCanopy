//! Ground textures (D172): the map editor's window for judging the biome's ground layers
//! at the scale they are drawn. Each layer's scale, tint and blend settings are ordinary
//! edits of the biome document; the map view draws them at once without making its world
//! again ([`Lab::shot`] → the stage → `TerrainGpu::set_ground`). A layer can take another
//! of the package's ground textures (an edit, saved like any), or an outside texture
//! from disk ([`outside`]), held in memory for this editor session only: never written
//! into the package, cooked or saved unless kept as an asset after its licence warning.

pub mod outside;
pub mod picture;
pub mod polyhaven;
pub mod window;

use canopy_render::terrain::{GroundLayerLook, GroundTiles, TilePair};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, mpsc};

/// Whether `path` (from the package root) is a biome's document.
pub fn is_biome(path: &str) -> bool {
    canopy_content::kinds::of_path(path)
        .is_some_and(|(kind, _)| kind.collection == canopy_content::collections::BIOMES)
}

/// The biome document of biome `id`.
pub fn biome_document(id: &str) -> String {
    format!("{}/{id}.json", canopy_content::collections::BIOMES.dir)
}

/// The six built-in layers: their names and keys under `terrain`.
pub const FIXED: [(&str, &str); 6] = [
    ("Soil", "soil"),
    ("Grass", "grass"),
    ("Dirt", "dirt"),
    ("Waterbed", "waterbed"),
    ("Stones", "stones"),
    ("Rock", "rock"),
];

/// A layer of a biome document's `terrain`: its name, its pointer and its fields.
pub struct Layer<'a> {
    pub name: String,
    pub pointer: String,
    pub value: &'a Value,
}

/// The ground layers of a biome document, in the terrain's order (the six, then the
/// extras).
pub fn layers(document: &Value) -> Vec<Layer<'_>> {
    let terrain = &document["terrain"];
    let mut out: Vec<Layer> = FIXED
        .iter()
        .filter(|(_, key)| terrain[*key].is_object())
        .map(|(name, key)| Layer {
            name: name.to_string(),
            pointer: format!("/terrain/{key}"),
            value: &terrain[*key],
        })
        .collect();
    if out.len() < FIXED.len() {
        // A biome deriving its terrain from another: nothing here to show.
        return Vec::new();
    }
    if let Some(extra) = terrain["extra"].as_array() {
        out.extend(extra.iter().enumerate().map(|(k, value)| Layer {
            name: format!("Extra {}", k + 1),
            pointer: format!("/terrain/extra/{k}"),
            value,
        }));
    }
    out
}

/// What the terrain shader makes of `tiling`: the texture repeats every 1 / (tiling ×
/// 0.08) metres (`terrain.wgsl`: UV = world · tiling · 0.08), so this is the ground one
/// tile covers.
pub fn metres_per_tile(tiling: f64) -> f64 {
    12.5 / tiling.max(1e-6)
}

pub fn tiling_for(metres: f64) -> f64 {
    12.5 / metres.max(1e-6)
}

/// An outside texture shown in a layer's place.
pub struct Preview {
    /// The set's name, and the maps found.
    pub name: String,
    pub summary: String,
    pub source: Vec<PathBuf>,
    pub tiles: Arc<TilePair>,
    /// The top levels as RGBA8 (what Keep writes).
    pub albedo: Arc<Vec<u8>>,
    pub normal: Arc<Vec<u8>>,
    pub size: u32,
    /// Its picture in the window.
    pub thumb: Option<egui::TextureHandle>,
    /// Kept as this asset: shown from memory until the pack holds it.
    pub kept: Option<String>,
}

/// An outside texture being made on another thread.
struct Job {
    biome: String,
    layer: usize,
    source: Vec<PathBuf>,
    done: mpsc::Receiver<Result<outside::Made, String>>,
}

/// Keep's confirmation, while it is open.
#[derive(Debug, Clone, Default)]
pub struct Keep {
    /// The map whose window asked (its `map.json`: the undo step's place).
    pub map: String,
    pub biome: String,
    pub layer: usize,
    /// The asset's folder name under `assets/terrain/`.
    pub name: String,
    pub license: String,
}

/// A confirmed Keep, for the shell to write.
#[derive(Debug, Clone)]
pub struct KeepRequest {
    pub keep: Keep,
    pub title: String,
    pub albedo: Arc<Vec<u8>>,
    pub normal: Arc<Vec<u8>>,
    pub size: u32,
}

/// What the stage gives the terrain: the biome's layers, by version.
#[derive(Debug)]
pub struct Shot {
    pub version: u64,
    pub looks: Vec<GroundLayerLook>,
}

/// The window's state, the outside textures shown and the work under way: one per editor,
/// whatever map shows (every map of a biome shows its outside textures).
#[derive(Default)]
pub struct Lab {
    pub open: bool,
    /// Outside textures by biome document and layer.
    pub previews: BTreeMap<(String, usize), Preview>,
    /// The folder or files typed or picked, the layer they go into, and whether the
    /// normal map's green is turned over (`None`: by its name).
    pub path: String,
    pub target: usize,
    pub flip: Option<bool>,
    pub keep: Option<Keep>,
    pub requests: Vec<KeepRequest>,
    /// The last thing to say: words and whether it is an error.
    pub status: Option<(String, bool)>,
    jobs: Vec<Job>,
    /// Bumped whenever the previews change.
    generation: u64,
    cache: Option<(String, u64, Arc<Shot>)>,
}

impl Lab {
    /// Whether an outside texture is being made.
    pub fn busy(&self) -> bool {
        !self.jobs.is_empty()
    }

    /// Starts making the texture set at `self.path` into `biome`'s `layer`, its tiles of
    /// `target`'s kind.
    pub fn load(&mut self, biome: &str, layer: usize, target: outside::Target) {
        let source: Vec<PathBuf> = self
            .path
            .split('\n')
            .map(str::trim)
            .filter(|p| !p.is_empty())
            .map(|p| PathBuf::from(p.trim_matches(|c| c == '"' || c == '\'')))
            .collect();
        if source.is_empty() {
            self.status = Some(("Pick a folder or files first.".into(), true));
            return;
        }
        let flip = self.flip;
        let (send, done) = mpsc::channel();
        let paths = source.clone();
        let spawned = std::thread::Builder::new()
            .name("editor-ground".into())
            .spawn(move || {
                let made = outside::find(&paths).and_then(|found| {
                    let flip = flip.unwrap_or(found.normal.as_ref().is_some_and(|n| n.1));
                    outside::make(found, target, flip)
                });
                let _ = send.send(made);
            });
        if let Err(error) = spawned {
            self.status = Some((error.to_string(), true));
            return;
        }
        self.status = Some(("Reading the texture…".into(), false));
        self.jobs.push(Job {
            biome: biome.to_string(),
            layer,
            source,
            done,
        });
    }

    /// Takes in textures made since the last frame.
    pub fn poll(&mut self, ctx: &egui::Context) {
        let mut i = 0;
        while i < self.jobs.len() {
            let made = match self.jobs[i].done.try_recv() {
                Err(mpsc::TryRecvError::Empty) => {
                    i += 1;
                    continue;
                }
                Ok(made) => made,
                Err(mpsc::TryRecvError::Disconnected) => Err("the texture's reader stopped".into()),
            };
            let job = self.jobs.remove(i);
            match made {
                Ok(made) => {
                    let thumb = thumbnail(ctx, &made.albedo, made.size);
                    let skipped = if made.found.skipped.is_empty() {
                        String::new()
                    } else {
                        format!(" (passed over {})", made.found.skipped.join(", "))
                    };
                    self.status = Some((
                        format!("{}: {}{skipped}", made.found.name, made.found.summary()),
                        false,
                    ));
                    self.previews.insert(
                        (job.biome, job.layer),
                        Preview {
                            name: made.found.name.clone(),
                            summary: made.found.summary(),
                            source: job.source,
                            tiles: Arc::new(made.tiles),
                            albedo: Arc::new(made.albedo),
                            normal: Arc::new(made.normal),
                            size: made.size,
                            thumb: Some(thumb),
                            kept: None,
                        },
                    );
                    self.generation += 1;
                }
                Err(error) => self.status = Some((error, true)),
            }
        }
        if self.busy() {
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
        }
    }

    /// Takes the outside texture off `biome`'s `layer`: it shows its own again.
    pub fn remove(&mut self, biome: &str, layer: usize) {
        if self.previews.remove(&(biome.to_string(), layer)).is_some() {
            self.generation += 1;
        }
        if self
            .keep
            .as_ref()
            .is_some_and(|k| k.biome == biome && k.layer == layer)
        {
            self.keep = None;
        }
    }

    /// The outside texture on `biome`'s `layer`.
    pub fn preview(&self, biome: &str, layer: usize) -> Option<&Preview> {
        self.previews.get(&(biome.to_string(), layer))
    }

    /// Marks the texture on `biome`'s `layer` kept as asset `id`.
    pub fn kept(&mut self, biome: &str, layer: usize, id: &str) {
        if let Some(p) = self.previews.get_mut(&(biome.to_string(), layer)) {
            p.kept = Some(id.to_string());
        }
    }

    /// The ground `biome`'s document (`document`, at store revision `revision`) asks of
    /// the terrain, with the outside textures in their layers' places: the layers'
    /// numbers as the document holds them now (ahead of the check), and each layer's
    /// tiles where the pack has them. A kept texture shows from memory until the pack
    /// holds it, then from the pack.
    pub fn shot(
        &mut self,
        biome: &str,
        document: Option<&Value>,
        revision: u64,
        pack: &canopy_assets::Pack,
    ) -> Option<Arc<Shot>> {
        let document = document?;
        let in_pack = |asset: &str| pack.entry(&format!("{asset}/data.bin")).is_some();
        let landed: Vec<usize> = self
            .previews
            .iter()
            .filter(|((b, _), p)| b == biome && p.kept.as_deref().is_some_and(in_pack))
            .map(|((_, layer), _)| *layer)
            .collect();
        for layer in landed {
            self.remove(biome, layer);
        }
        let version = revision
            .wrapping_mul(0x9E37_79B9_7F4A_7C15)
            .wrapping_add(self.generation)
            .wrapping_add(pack.id().rotate_left(17));
        if let Some((b, v, shot)) = &self.cache
            && b == biome
            && *v == version
        {
            return Some(shot.clone());
        }
        let terrain: canopy_render::environment::TerrainLayers =
            serde_json::from_value(document.get("terrain")?.clone()).ok()?;
        let looks = terrain
            .ordered()
            .into_iter()
            .enumerate()
            .map(|(i, l)| {
                let tiles = match self.previews.get(&(biome.to_string(), i)) {
                    Some(p) => Some(GroundTiles::Memory(p.tiles.clone())),
                    None => (in_pack(&l.albedo) && in_pack(&l.normal)).then(|| GroundTiles::Pack {
                        albedo: format!("{}/data.bin", l.albedo),
                        normal: format!("{}/data.bin", l.normal),
                    }),
                };
                GroundLayerLook {
                    layer: i,
                    tiling: l.tiling,
                    blend: l.blend,
                    edge: l.edge,
                    breakup: l.breakup,
                    tint: l.tint.linear().to_array(),
                    frame: l.frame(),
                    tiles,
                }
            })
            .collect();
        let shot = Arc::new(Shot { version, looks });
        self.cache = Some((biome.to_string(), version, shot.clone()));
        Some(shot)
    }
}

/// A small picture of an RGBA8 tile `size`² (its colour, opaque).
fn thumbnail(ctx: &egui::Context, rgba: &[u8], size: u32) -> egui::TextureHandle {
    const SIDE: u32 = 96;
    let step = (size / SIDE).max(1);
    let side = (size / step) as usize;
    let mut pixels = Vec::with_capacity(side * side * 4);
    for y in 0..side {
        for x in 0..side {
            let i = ((y * step as usize) * size as usize + x * step as usize) * 4;
            pixels.extend_from_slice(&[rgba[i], rgba[i + 1], rgba[i + 2], 255]);
        }
    }
    ctx.load_texture(
        "ground-outside",
        egui::ColorImage::from_rgba_unmultiplied([side, side], &pixels),
        egui::TextureOptions::LINEAR,
    )
}

/// The formats and size of the terrain's tiles, read from the pack's tiles of `asset`
/// (a ground texture the biome uses); the cooker's defaults when it has none.
pub fn target_of(pack: &canopy_assets::Pack, albedo: &str, normal: &str) -> outside::Target {
    let meta = |asset: &str| {
        pack.texture(&format!("{asset}/data.bin"))
            .ok()
            .map(|t| t.meta.clone())
    };
    match (meta(albedo), meta(normal)) {
        (Some(a), Some(n)) if a.width == a.height && a.mips.len() == n.mips.len() => {
            outside::Target {
                albedo: a.format,
                normal: n.format,
                size: a.width,
                mips: a.mips.len(),
            }
        }
        _ => outside::Target::default(),
    }
}

/// The package's ground textures a layer may take: (albedo asset, normal asset, name),
/// every terrain material with a `-normal` partner.
pub fn library(content: &canopy_content::Content) -> Vec<(String, String, String)> {
    use canopy_content::assets::landscape::AssetKind;
    let ids: std::collections::BTreeSet<&str> = content
        .assets
        .iter()
        .filter(|a| a.kind == AssetKind::TerrainMaterial)
        .map(|a| a.id.as_str())
        .collect();
    let mut out: Vec<(String, String, String)> = content
        .assets
        .iter()
        .filter(|a| a.kind == AssetKind::TerrainMaterial && !a.id.as_str().ends_with("-normal"))
        .filter_map(|a| {
            let normal = format!("{}-normal", a.id.as_str());
            ids.contains(normal.as_str()).then(|| {
                let name = a.name.split(" · ").next().unwrap_or(&a.name).to_string();
                (a.id.to_string(), normal, name)
            })
        })
        .collect();
    out.sort_by(|a, b| a.2.cmp(&b.2));
    out
}
