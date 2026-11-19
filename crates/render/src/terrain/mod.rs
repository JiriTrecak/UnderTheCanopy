//! Terrain: what the caller describes, and the pure parts of drawing it.
//!
//! - **Geometry**: one vertex per world unit over the map and its halo, drawn as
//!   [`CHUNK`]-cell chunks with geometric mip-maps ([`LODS`] levels, steps 1–8). A chunk's
//!   level is the coarsest whose largest height error stays under a pixel budget on
//!   screen. Edges next to a coarser neighbour follow the neighbour's edge (vertex
//!   shader), so there are no cracks. Heights are pulled from a texture.
//! - **Layers** (old `authoredTerrain`): the base layer, the biome's tiled layers, atlas
//!   layers (corner tiles per texture cell) and cliffs, composited in order. Each one-unit
//!   cell lists the at most [`MAX_CELL_LAYERS`] layers that reach it, starting from the
//!   lowest one that covers it completely, so a pixel blends at most four (D24, Q7).

pub mod foundations;
pub mod gpu;
pub mod grass;
pub mod rocks;

use crate::camera::CameraView;
use glam::{Vec3, Vec4};

/// Cells per chunk side.
pub const CHUNK: u32 = 32;
/// Levels of detail: vertex steps 1, 2, 4, 8.
pub const LODS: usize = 4;
/// Layers blended per cell.
pub const MAX_CELL_LAYERS: usize = 4;
/// Marks an empty slot in a cell's layer list.
pub const NO_LAYER: u8 = 255;
/// Most layers a terrain may have.
pub const MAX_LAYERS: usize = 64;
/// Paint samples per cell along each side (`canopy_content::map::paint`, D188).
pub const PAINT_PER_CELL: u32 = 2;
/// A ground texture laid as it is: not turned, not moved.
pub const IDENTITY_FRAME: [f32; 4] = [1.0, 0.0, 0.0, 0.0];

/// How a layer covers the ground.
#[derive(Debug, Clone, PartialEq)]
pub enum LayerKind {
    /// The base: everywhere, under everything.
    Base { tiling: f32 },
    /// A tiled texture by its painted weight, raised by its height (`blend`, Unreal's
    /// height blend; 0 or less: by weight alone).
    Tiled {
        tiling: f32,
        blend: f32,
        edge: f32,
        breakup: f32,
    },
}

/// One ground material.
#[derive(Debug, Clone, PartialEq)]
pub struct TerrainLayer {
    pub kind: LayerKind,
    /// Pack entries: albedo + roughness, normal + height.
    pub albedo: String,
    pub normal: String,
    /// Linear tint.
    pub tint: [f32; 3],
    /// The texture's frame on the ground: cosine and sine of its turn, its offset in
    /// repeats (`GroundLayer::frame`; [`IDENTITY_FRAME`] lays it as it is).
    pub frame: [f32; 4],
    /// Painted weights, 0–255, [`TerrainDesc::paint_side`]² (the base's are not read: it
    /// takes what the others leave).
    pub mask: Vec<u8>,
}

/// A biome ground layer drawn otherwise than its terrain was made with, without making
/// the terrain again (the editor's ground textures, D171): its numbers as the biome
/// gives them, and other tiles. Only the base and tiled layers take one.
#[derive(Debug, Clone, PartialEq)]
pub struct GroundLayerLook {
    /// Index into [`TerrainDesc::layers`] (the biome's layers in order come first).
    pub layer: usize,
    pub tiling: f32,
    pub blend: f32,
    pub edge: f32,
    pub breakup: f32,
    /// Linear.
    pub tint: [f32; 3],
    /// [`TerrainLayer::frame`].
    pub frame: [f32; 4],
    /// Tiles in place of the layer's own; none keeps them.
    pub tiles: Option<GroundTiles>,
}

/// A ground layer's tiles: albedo + roughness and normal + height.
#[derive(Debug, Clone, PartialEq)]
pub enum GroundTiles {
    /// Pack entries.
    Pack { albedo: String, normal: String },
    /// Tiles held in memory only (an outside texture tried in the editor).
    Memory(std::sync::Arc<TilePair>),
}

/// Two tiles made in memory, each of the size, mip count and stored format of the
/// terrain's tiles.
#[derive(Debug, PartialEq)]
pub struct TilePair {
    pub albedo: TileImage,
    pub normal: TileImage,
}

/// A tile's levels, finest first, laid out as `format`'s rows.
#[derive(Debug, PartialEq)]
pub struct TileImage {
    pub format: canopy_assets::TextureFormat,
    pub width: u32,
    pub height: u32,
    pub levels: Vec<Vec<u8>>,
}

/// A terrain to draw.
#[derive(Debug, Clone, PartialEq)]
pub struct TerrainDesc {
    /// Cells per side including the halo; a multiple of [`CHUNK`].
    pub span: u32,
    /// World x and z of vertex 0.
    pub origin: f32,
    /// Ground height per vertex, `(span + 1)²`, row index z.
    pub heights: Vec<f32>,
    /// Water surface per vertex; below the ground where dry.
    pub water: Vec<f32>,
    /// The biome's ground layers in order; the first is the base.
    pub layers: Vec<TerrainLayer>,
    /// The map's frame shade per vertex, `(span + 1)²`, 0 to 1 ([`crate::shade`]).
    pub shade: Option<Vec<f32>>,
    /// The map's painted ground: a pack image over a world rectangle.
    pub overlay: Option<TerrainOverlay>,
    /// The map's voids, when it has any.
    pub abyss: Option<TerrainAbyss>,
    /// The flat tops of the map's walls, drawn as the ground.
    pub caps: Option<WallCaps>,
    /// The cliff kits' rock pieces along the map's walls ([`rocks`]).
    pub rocks: Option<rocks::RockLayout>,
    /// The map's grass, when it paints any.
    pub grass: Option<grass::GrassDesc>,
    /// The ground its light comes from, per vertex, where it differs from `heights`: as it
    /// stood before the walls sank it behind their tops, so the tops, the ground beside
    /// them and a rock kit's slabs are lit as one surface (a ramp's side one slope).
    pub lit: Option<Vec<f32>>,
    /// Per vertex, the ground units stand on where the drawn ground differs from it (it
    /// drops behind a cliff kit's rock and under lip plates): the camera never
    /// follows the drawn ground below it. `None`: the drawn ground.
    pub walkable: Option<Vec<f32>>,
    /// Keep the ground's material as a picture from above for rock that takes the ground
    /// under it (`statics::StaticInstance::ground`): [`crate::landscape::GroundPicture::for_terrain`].
    pub picture: bool,
}

/// One vertex of the walls' tops (D125).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct CapVertex {
    pub position: [f32; 3],
    /// Where its ground is read (world x, z): the cell the wall stands under, behind the
    /// steep cell the cap hides, so the cap is that cell's ground to its very edge.
    pub sample: [f32; 2],
}

/// The flat tops of the walls (D125), triangles over `vertices`: each wall's top reaches
/// back over the steep cell behind it at the plateau's height, shaded as the ground there
/// (its layers, painted cells and lighting), so a wall drops straight from the ground.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct WallCaps {
    pub vertices: Vec<CapVertex>,
    pub indices: Vec<u32>,
}

/// A map's voids (bottomless chasms of blocks): every forward surface under a ledge's rim
/// over a void fades into the abyss colour with depth (`scene_out`, `frame.wgsl`), and the
/// camera keeps to the rim over it.
#[derive(Debug, Clone, PartialEq)]
pub struct TerrainAbyss {
    /// Per vertex, `(span + 1)²`: the height of the ledge it falls from (its own ground
    /// off the voids).
    pub rim: Vec<f32>,
    /// Per vertex: 1 on and inside a void, 0 elsewhere.
    pub void: Vec<f32>,
    /// Linear colour everything fades into.
    pub color: [f32; 3],
    /// Metres under the rim over which it fades.
    pub fade: f32,
}

impl TerrainAbyss {
    /// The rim and the share of void at vertex coordinates (`fx`, `fz`) of a grid
    /// `vertices` per side.
    fn at(&self, vertices: usize, fx: f32, fz: f32) -> (f32, f32) {
        let last = (vertices - 1) as f32;
        let (fx, fz) = (fx.clamp(0.0, last), fz.clamp(0.0, last));
        let (x0, z0) = (fx.floor() as usize, fz.floor() as usize);
        let (x1, z1) = ((x0 + 1).min(vertices - 1), (z0 + 1).min(vertices - 1));
        let (tx, tz) = (fx - x0 as f32, fz - z0 as f32);
        let mut out = (0.0, 0.0);
        for (x, z, w) in [
            (x0, z0, (1.0 - tx) * (1.0 - tz)),
            (x1, z0, tx * (1.0 - tz)),
            (x0, z1, (1.0 - tx) * tz),
            (x1, z1, tx * tz),
        ] {
            let i = z * vertices + x;
            out.0 += self.rim[i] * w;
            out.1 += self.void[i] * w;
        }
        out
    }
}

/// A map's painted ground (`terrain.overlay` in map.json): an image laid over the ground
/// layers, composited by its (premultiplied) alpha before lighting.
#[derive(Debug, Clone, PartialEq)]
pub struct TerrainOverlay {
    /// Pack entry of the image.
    pub texture: String,
    /// World x, z of its corner and its width, depth.
    pub rect: [f32; 4],
}

impl TerrainDesc {
    pub fn vertices(&self) -> u32 {
        self.span + 1
    }

    /// Paint samples per side: [`PAINT_PER_CELL`] per cell, corners included.
    pub fn paint_side(&self) -> u32 {
        self.span * PAINT_PER_CELL + 1
    }

    /// Ground height at vertex `(x, z)` (clamped to the grid).
    pub fn height_at(&self, x: i64, z: i64) -> f32 {
        let last = i64::from(self.span);
        let w = self.vertices() as usize;
        self.heights[z.clamp(0, last) as usize * w + x.clamp(0, last) as usize]
    }

    /// Bilinear ground height at a world position.
    pub fn sample(&self, x: f32, z: f32) -> f32 {
        self.bilinear(&self.heights, x, z)
    }

    /// Bilinear height of the ground units stand on ([`TerrainDesc::walkable`]).
    pub fn sample_walkable(&self, x: f32, z: f32) -> f32 {
        match &self.walkable {
            Some(walkable) if walkable.len() == self.heights.len() => self.bilinear(walkable, x, z),
            _ => self.sample(x, z),
        }
    }

    fn bilinear(&self, grid: &[f32], x: f32, z: f32) -> f32 {
        let fx = (x - self.origin).clamp(0.0, self.span as f32);
        let fz = (z - self.origin).clamp(0.0, self.span as f32);
        let (x0, z0) = (fx.floor(), fz.floor());
        let (tx, tz) = (fx - x0, fz - z0);
        let last = self.span as usize;
        let w = self.vertices() as usize;
        let (x0, z0) = (x0 as usize, z0 as usize);
        let at = |x: usize, z: usize| grid[z.min(last) * w + x.min(last)];
        let a = at(x0, z0);
        let b = at(x0 + 1, z0);
        let c = at(x0, z0 + 1);
        let d = at(x0 + 1, z0 + 1);
        (a + (b - a) * tx) + ((c + (d - c) * tx) - (a + (b - a) * tx)) * tz
    }

    /// Checks sizes and limits.
    pub fn validate(&self) -> Result<(), String> {
        let n = (self.vertices() as usize).pow(2);
        if self.span == 0 || !self.span.is_multiple_of(CHUNK) {
            return Err(format!(
                "terrain span {} is not a multiple of {CHUNK}",
                self.span
            ));
        }
        if self.heights.len() != n || self.water.len() != n {
            return Err("height grids have the wrong size".into());
        }
        if let Some(abyss) = &self.abyss
            && (abyss.rim.len() != n
                || abyss.void.len() != n
                || abyss.fade.is_nan()
                || abyss.fade <= 0.0)
        {
            return Err("the abyss has the wrong size or no fade".into());
        }
        if self.layers.is_empty() || !matches!(self.layers[0].kind, LayerKind::Base { .. }) {
            return Err("the first layer must be the base".into());
        }
        if self.layers.len() > MAX_LAYERS {
            return Err(format!("more than {MAX_LAYERS} terrain layers"));
        }
        let samples = (self.paint_side() as usize).pow(2);
        for (i, layer) in self.layers.iter().enumerate() {
            if layer.mask.len() != samples {
                return Err(format!("layer {i}: weights have the wrong size"));
            }
        }
        Ok(())
    }
}

impl crate::camera::Ground for TerrainDesc {
    /// The ground, or over a void the rim of its ledge: the camera never sinks into one,
    /// nor drops where the drawn ground falls behind a cliff's rock (it keeps to the ground
    /// units stand on there).
    fn height(&self, x: f32, z: f32) -> f32 {
        let ground = self.sample(x, z).max(self.sample_walkable(x, z));
        match &self.abyss {
            Some(abyss) => {
                let (rim, void) =
                    abyss.at(self.vertices() as usize, x - self.origin, z - self.origin);
                ground + (rim.max(ground) - ground) * void
            }
            None => ground,
        }
    }

    fn water(&self, x: f32, z: f32) -> Option<f32> {
        let (fx, fz) = (
            (x - self.origin).round() as i64,
            (z - self.origin).round() as i64,
        );
        let last = i64::from(self.span);
        let i = fz.clamp(0, last) as usize * self.vertices() as usize + fx.clamp(0, last) as usize;
        (self.water[i] > self.heights[i]).then_some(self.water[i])
    }
}

/// For every one-unit cell (`span²`, row index z, starting at `origin`), the layers a pixel
/// there blends, padded with [`NO_LAYER`]: the base first, then those painted within reach
/// of the cell in order. With more than fit, those that weigh most. Returns the lists and
/// how many cells had to drop a layer.
pub fn select_layers(desc: &TerrainDesc) -> (Vec<[u8; MAX_CELL_LAYERS]>, usize) {
    let span = desc.span as usize;
    let side = desc.paint_side() as usize;
    let per = PAINT_PER_CELL as usize;
    let mut out = Vec::with_capacity(span * span);
    let mut dropped = 0;
    let mut candidates: Vec<(usize, u8)> = Vec::with_capacity(desc.layers.len());
    for z in 0..span {
        for x in 0..span {
            candidates.clear();
            for (index, layer) in desc.layers.iter().enumerate().skip(1) {
                // The samples whose weights reach into the cell; a layer whose edge wanders
                // (`breakup`) reads its paint up to a cell away (the shader's `EDGE_REACH`).
                let wanders =
                    matches!(layer.kind, LayerKind::Tiled { breakup, .. } if breakup > 0.0);
                let reach = if wanders { per } else { 0 };
                let (x0, z0) = (
                    (x * per).saturating_sub(reach),
                    (z * per).saturating_sub(reach),
                );
                let (x1, z1) = (
                    ((x + 1) * per + reach).min(side - 1),
                    ((z + 1) * per + reach).min(side - 1),
                );
                let mut weight = 0u8;
                for sz in z0..=z1 {
                    for sx in x0..=x1 {
                        weight = weight.max(layer.mask[sz * side + sx]);
                    }
                }
                if weight > 0 {
                    candidates.push((index, weight));
                }
            }
            if candidates.len() > MAX_CELL_LAYERS - 1 {
                dropped += 1;
                candidates.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
                candidates.truncate(MAX_CELL_LAYERS - 1);
                candidates.sort_by_key(|c| c.0);
            }
            let mut slots = [NO_LAYER; MAX_CELL_LAYERS];
            slots[0] = 0;
            for (slot, (index, _)) in slots.iter_mut().skip(1).zip(&candidates) {
                *slot = *index as u8;
            }
            out.push(slots);
        }
    }
    (out, dropped)
}

/// Largest height error of each level per chunk: how far the fine vertices are from
/// the coarser level's surface (bilinear between its vertices). Level 0 is exact.
pub fn chunk_errors(desc: &TerrainDesc) -> Vec<[f32; LODS]> {
    let chunks = desc.span / CHUNK;
    let mut out = Vec::with_capacity((chunks * chunks) as usize);
    for cz in 0..chunks {
        for cx in 0..chunks {
            let mut errors = [0.0f32; LODS];
            for (lod, error) in errors.iter_mut().enumerate().skip(1) {
                let step = 1i64 << lod;
                let (x0, z0) = (i64::from(cx * CHUNK), i64::from(cz * CHUNK));
                let mut worst = 0.0f32;
                for z in 0..=i64::from(CHUNK) {
                    for x in 0..=i64::from(CHUNK) {
                        let (gx, gz) = (x0 + x, z0 + z);
                        let (ax, az) = ((x / step) * step, (z / step) * step);
                        let (bx, bz) = (
                            (ax + step).min(i64::from(CHUNK)),
                            (az + step).min(i64::from(CHUNK)),
                        );
                        let tx = if bx > ax {
                            (x - ax) as f32 / (bx - ax) as f32
                        } else {
                            0.0
                        };
                        let tz = if bz > az {
                            (z - az) as f32 / (bz - az) as f32
                        } else {
                            0.0
                        };
                        let h = |px: i64, pz: i64| desc.height_at(x0 + px, z0 + pz);
                        let top = h(ax, az) + (h(bx, az) - h(ax, az)) * tx;
                        let bottom = h(ax, bz) + (h(bx, bz) - h(ax, bz)) * tx;
                        let coarse = top + (bottom - top) * tz;
                        worst = worst.max((desc.height_at(gx, gz) - coarse).abs());
                    }
                }
                *error = worst.max(errors_floor(lod));
            }
            // Coarser levels never claim to be better than finer ones.
            for lod in 1..LODS {
                errors[lod] = errors[lod].max(errors[lod - 1]);
            }
            out.push(errors);
        }
    }
    out
}

/// A small error every coarser level has even on flat ground (silhouettes, shading of
/// steps), so far chunks still prefer finer levels when affordable.
fn errors_floor(lod: usize) -> f32 {
    0.02 * (1u32 << lod) as f32
}

/// Chunk bounds and errors, built once per terrain.
#[derive(Debug, Clone)]
pub struct ChunkGrid {
    pub chunks: u32,
    pub origin: f32,
    /// Per chunk: min and max height.
    pub heights: Vec<[f32; 2]>,
    /// Per chunk: min and max height of the ground the sun can light, a void's sunken
    /// floor counted at its rim (all of it fades into the abyss).
    pub lit: Vec<[f32; 2]>,
    pub errors: Vec<[f32; LODS]>,
}

/// A chunk chosen for drawing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChunkDraw {
    pub x: u32,
    pub z: u32,
    pub lod: u8,
    /// Levels of the neighbours: −x, +x, −z, +z (own level where there is none).
    pub neighbours: [u8; 4],
}

impl ChunkGrid {
    pub fn new(desc: &TerrainDesc) -> Self {
        let chunks = desc.span / CHUNK;
        let mut heights = Vec::with_capacity((chunks * chunks) as usize);
        let mut lit = Vec::with_capacity((chunks * chunks) as usize);
        let w = desc.vertices() as usize;
        for cz in 0..chunks {
            for cx in 0..chunks {
                let (mut lo, mut hi) = (f32::MAX, f32::MIN);
                let (mut lit_lo, mut lit_hi) = (f32::MAX, f32::MIN);
                for z in 0..=CHUNK {
                    for x in 0..=CHUNK {
                        let (vx, vz) = (cx * CHUNK + x, cz * CHUNK + z);
                        let h = desc.height_at(i64::from(vx), i64::from(vz));
                        lo = lo.min(h);
                        hi = hi.max(h);
                        let i = vz as usize * w + vx as usize;
                        let l = match &desc.abyss {
                            Some(a) if a.void[i] > 0.0 => h.max(a.rim[i]),
                            _ => h,
                        };
                        lit_lo = lit_lo.min(l);
                        lit_hi = lit_hi.max(l);
                    }
                }
                heights.push([lo, hi]);
                lit.push([lit_lo, lit_hi]);
            }
        }
        Self {
            chunks,
            origin: desc.origin,
            heights,
            lit,
            errors: chunk_errors(desc),
        }
    }

    /// The lowest and highest ground the sun lights among the chunks `planes` (a view)
    /// can see; `None` when it sees none.
    pub fn lit_range(&self, planes: &[Vec4; 6]) -> Option<[f32; 2]> {
        let mut range: Option<[f32; 2]> = None;
        for cz in 0..self.chunks {
            for cx in 0..self.chunks {
                let [lo, hi] = self.lit[(cz * self.chunks + cx) as usize];
                let x0 = self.origin + (cx * CHUNK) as f32;
                let z0 = self.origin + (cz * CHUNK) as f32;
                let (min, max) = (
                    Vec3::new(x0, lo, z0),
                    Vec3::new(x0 + CHUNK as f32, hi, z0 + CHUNK as f32),
                );
                if box_visible(planes, min, max) {
                    range = Some(range.map_or([lo, hi], |[a, b]| [a.min(lo), b.max(hi)]));
                }
            }
        }
        range
    }

    fn bounds(&self, cx: u32, cz: u32) -> (Vec3, Vec3) {
        let [lo, hi] = self.heights[(cz * self.chunks + cx) as usize];
        let x0 = self.origin + (cx * CHUNK) as f32;
        let z0 = self.origin + (cz * CHUNK) as f32;
        (
            Vec3::new(x0, lo, z0),
            Vec3::new(x0 + CHUNK as f32, hi, z0 + CHUNK as f32),
        )
    }

    /// Visible chunks with their levels, for a view of `screen_height` pixels. A level is
    /// accepted while its error projects to at most `max_pixels`.
    pub fn select(
        &self,
        camera: &CameraView,
        screen_height: f32,
        max_pixels: f32,
        out: &mut Vec<ChunkDraw>,
        levels: &mut Vec<u8>,
    ) {
        out.clear();
        levels.clear();
        levels.resize((self.chunks * self.chunks) as usize, 0);
        let planes = camera.frustum();
        let pixels_per_unit = screen_height / (2.0 * (camera.fov_y / 2.0).tan());
        for cz in 0..self.chunks {
            for cx in 0..self.chunks {
                let (min, max) = self.bounds(cx, cz);
                let i = (cz * self.chunks + cx) as usize;
                let distance = (camera.eye.clamp(min, max) - camera.eye).length().max(1.0);
                levels[i] = select_lod(&self.errors[i], distance, pixels_per_unit, max_pixels);
                if !box_visible(&planes, min, max) {
                    levels[i] |= 0x80;
                }
            }
        }
        for cz in 0..self.chunks {
            for cx in 0..self.chunks {
                let i = (cz * self.chunks + cx) as usize;
                if levels[i] & 0x80 != 0 {
                    continue;
                }
                let lod = levels[i];
                let level = |x: i64, z: i64| -> u8 {
                    let n = i64::from(self.chunks);
                    if x < 0 || z < 0 || x >= n || z >= n {
                        lod
                    } else {
                        levels[(z * n + x) as usize] & 0x7f
                    }
                };
                let (x, z) = (i64::from(cx), i64::from(cz));
                out.push(ChunkDraw {
                    x: cx,
                    z: cz,
                    lod,
                    neighbours: [
                        level(x - 1, z),
                        level(x + 1, z),
                        level(x, z - 1),
                        level(x, z + 1),
                    ],
                });
            }
        }
        out.sort_by_key(|c| c.lod);
    }

    /// Chunks inside `planes` (the shadow view), all at one level so no edge needs
    /// stitching.
    pub fn visible_in(&self, planes: &[Vec4; 6], lod: u8, out: &mut Vec<ChunkDraw>) {
        out.clear();
        let lod = lod.min(LODS as u8 - 1);
        for cz in 0..self.chunks {
            for cx in 0..self.chunks {
                let (min, max) = self.bounds(cx, cz);
                if box_visible(planes, min, max) {
                    out.push(ChunkDraw {
                        x: cx,
                        z: cz,
                        lod,
                        neighbours: [lod; 4],
                    });
                }
            }
        }
    }
}

/// The coarsest level whose error stays within `max_pixels` at `distance`.
pub fn select_lod(
    errors: &[f32; LODS],
    distance: f32,
    pixels_per_unit: f32,
    max_pixels: f32,
) -> u8 {
    let mut lod = 0;
    for (level, &error) in errors.iter().enumerate() {
        if error / distance * pixels_per_unit <= max_pixels {
            lod = level as u8;
        } else {
            break;
        }
    }
    lod
}

/// Whether an axis-aligned box intersects the frustum (conservative).
pub fn box_visible(planes: &[Vec4; 6], min: Vec3, max: Vec3) -> bool {
    planes.iter().all(|p| {
        let corner = Vec3::new(
            if p.x >= 0.0 { max.x } else { min.x },
            if p.y >= 0.0 { max.y } else { min.y },
            if p.z >= 0.0 { max.z } else { min.z },
        );
        p.truncate().dot(corner) + p.w >= 0.0
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::{FlatGround, RtsCamera};

    fn flat(span: u32) -> TerrainDesc {
        let n = ((span + 1) * (span + 1)) as usize;
        let samples = ((span * PAINT_PER_CELL + 1) as usize).pow(2);
        TerrainDesc {
            span,
            origin: -16.0,
            heights: vec![0.0; n],
            water: vec![-17.0; n],
            layers: vec![TerrainLayer {
                kind: LayerKind::Base { tiling: 1.0 },
                albedo: "a".into(),
                normal: "n".into(),
                tint: [1.0; 3],
                frame: IDENTITY_FRAME,
                mask: vec![0; samples],
            }],
            shade: None,
            overlay: None,
            abyss: None,
            caps: None,
            rocks: None,
            grass: None,
            lit: None,
            walkable: None,
            picture: false,
        }
    }

    fn tiled(n: usize, weight: impl Fn(usize) -> u8) -> TerrainLayer {
        TerrainLayer {
            kind: LayerKind::Tiled {
                tiling: 1.0,
                blend: 0.5,
                edge: 0.0,
                breakup: 0.0,
            },
            mask: (0..n).map(weight).collect(),
            ..flat(32).layers[0].clone()
        }
    }

    /// Over a void the camera keeps to the rim and the shadow slice to the lit ground,
    /// however deep the abyss's floor lies.
    #[test]
    fn a_void_keeps_the_camera_and_the_shadow_slice_at_its_rim() {
        use crate::camera::Ground;
        let mut desc = flat(64);
        let w = 65;
        let n = w * w;
        // Ground at 6 m, a void over x 20–40 whose floor lies 24 m under its rim.
        let mut abyss = TerrainAbyss {
            rim: vec![6.0; n],
            void: vec![0.0; n],
            color: [0.0; 3],
            fade: 10.0,
        };
        for z in 0..w {
            for x in 0..w {
                let i = z * w + x;
                desc.heights[i] = 6.0;
                if (20..=40).contains(&x) {
                    abyss.void[i] = 1.0;
                    if (21..40).contains(&x) {
                        desc.heights[i] = -18.0;
                    }
                }
            }
        }
        let over = |d: &TerrainDesc| d.height(30.0 + d.origin, 10.0 + d.origin);
        assert_eq!(over(&desc), -18.0, "without the abyss, the floor");
        desc.abyss = Some(abyss);
        assert_eq!(over(&desc), 6.0);
        let grid = ChunkGrid::new(&desc);
        assert!(grid.lit.iter().all(|&[lo, hi]| lo == 6.0 && hi == 6.0));
        assert!(grid.heights.iter().any(|&[lo, _]| lo == -18.0));
    }

    #[test]
    fn flat_ground_takes_the_coarsest_level_far_away() {
        let mut desc = flat(64);
        let errors = chunk_errors(&desc);
        assert_eq!(errors.len(), 4);
        assert_eq!(select_lod(&errors[0], 1000.0, 1000.0, 1.0), 3);
        assert_eq!(select_lod(&errors[0], 1.0, 1000.0, 1.0), 0);
        // A spike makes coarse levels costly near it.
        let w = 65;
        desc.heights[10 * w + 11] = 5.0;
        let errors = chunk_errors(&desc);
        assert!(errors[0][1] >= 5.0 - 1e-3);
        assert_eq!(select_lod(&errors[0], 100.0, 1000.0, 1.0), 0);
        assert!(errors[0].windows(2).all(|p| p[0] <= p[1]));
    }

    #[test]
    fn chunks_outside_the_view_are_culled_and_levels_vary_with_distance() {
        // Gentle bumps: fine levels pay off near the camera only.
        let mut desc = flat(1056);
        for (i, h) in desc.heights.iter_mut().enumerate() {
            let (x, z) = ((i % 1057) as f32, (i / 1057) as f32);
            *h = ((x * 0.7).sin() + (z * 1.3).sin()) * 0.1;
        }
        let grid = ChunkGrid::new(&desc);
        let mut camera = RtsCamera::new([500.0, 500.0], None);
        camera.zoom_range = (0.5, 8.0);
        camera.set_zoom(6.0);
        let view = camera.view(16.0 / 9.0, &FlatGround);
        let (mut draws, mut levels) = (Vec::new(), Vec::new());
        grid.select(&view, 1080.0, 1.0, &mut draws, &mut levels);
        assert!(!draws.is_empty() && draws.len() < 33 * 33);
        assert!(draws.windows(2).all(|p| p[0].lod <= p[1].lod));
        let near = draws.iter().map(|d| d.lod).min().unwrap();
        let far = draws.iter().map(|d| d.lod).max().unwrap();
        assert!(far > near, "levels {near}..{far}");
        for d in &draws {
            assert!(d.neighbours.iter().all(|&n| n < LODS as u8));
        }
    }

    #[test]
    fn cells_list_the_base_then_the_layers_painted_within_reach() {
        let mut desc = flat(32);
        let side = 65;
        let n = side * side;
        // Two tiled layers: one everywhere, one only at sample (10, 10), cell (5, 5)'s corner.
        desc.layers.push(tiled(n, |_| 255));
        desc.layers
            .push(tiled(n, |i| if i == 10 * side + 10 { 128 } else { 0 }));
        let (cells, dropped) = select_layers(&desc);
        assert_eq!(dropped, 0);
        assert_eq!(cells[0], [0, 1, NO_LAYER, NO_LAYER]);
        assert_eq!(cells[4 * 32 + 4], [0, 1, 2, NO_LAYER]);
        assert_eq!(cells[5 * 32 + 5], [0, 1, 2, NO_LAYER]);
        assert_eq!(cells[6 * 32 + 6], [0, 1, NO_LAYER, NO_LAYER]);
    }

    #[test]
    fn crowded_cells_keep_the_base_and_the_heaviest() {
        let mut desc = flat(32);
        let n = 65 * 65;
        for w in [10u8, 200, 30, 220, 250] {
            desc.layers.push(tiled(n, move |_| w));
        }
        let (lists, dropped) = select_layers(&desc);
        assert_eq!(dropped, 32 * 32);
        assert_eq!(lists[0], [0, 2, 4, 5]);
    }

    #[test]
    fn boxes_are_tested_against_the_frustum() {
        let view = RtsCamera::new([100.0, 100.0], None).view(16.0 / 9.0, &FlatGround);
        let planes = view.frustum();
        assert!(box_visible(
            &planes,
            Vec3::new(90.0, 0.0, 90.0),
            Vec3::new(110.0, 1.0, 110.0)
        ));
        assert!(!box_visible(
            &planes,
            Vec3::new(900.0, 0.0, 900.0),
            Vec3::new(910.0, 1.0, 910.0)
        ));
        let desc = flat(64);
        assert_eq!(desc.sample(3.5, 7.25), 0.0);
        assert!(desc.validate().is_ok());
    }
}
