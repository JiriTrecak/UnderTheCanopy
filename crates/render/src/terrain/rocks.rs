//! Rock kits (D193, a biome's walls): the few rocks the generator lays along every wall
//! run (`canopy_scene::generate::kit`), drawn as instances in the terrain's shader. Render
//! only.
//!
//! - **Layout**: what the generator decided, as data: each rock's model, where it stands,
//!   its turn and scale, the wall's top and drop there, and a lip slab's ground line.
//! - **Instances**: each rock is its model unchanged under one affine transform: turned and
//!   scaled about its origin, its top at the wall's top (tilted with a ramp's side), scaled
//!   down the drop. Nothing is baked: a map's rock is its rocks' models once each, plus one
//!   small record per rock, so an edit only rebuilds the list (D144).
//! - **Drawing**: one draw per model per run of visible chunks, in the terrain's shader
//!   (`vs_rock` / `fs_rock`): a lip slab's top takes the ground's own material up to its
//!   ground line (`ground_at`, as the terrain draws it there), so the ground runs on over the
//!   slab and the stone shows past it; face rocks and rubble keep their own stone; culled by
//!   chunks of instances for the camera and for the sun's map.
//! - **Material**: a rock with baked textures (albedo, normal, occlusion and roughness, as
//!   scenery rock carries them) is shaded from them exactly as scenery is, so kit and masses
//!   read as one stone. The textures are layers of the terrain's tile arrays (the shader
//!   stage has no texture bindings to spare), so they must have the tiles' size or a power
//!   of two more (joining from their mip of that size, `texture::array_fit`). A rock without
//!   them is its vertex colour with the kit's rock texture as grain.

use crate::dressing::box_visible;
use crate::environment::RockLook;
use crate::{shadow::CasterCull, targets};
use anyhow::{Context, Result};
use bytemuck::{Pod, Zeroable};
use glam::{Vec2, Vec3, Vec4};
use std::collections::BTreeMap;
use std::ops::Range;
use wgpu::util::DeviceExt;

/// One placed rock: its model at `origin` (x, z), model +X along `along` (its turn, times
/// its scale), model +Z out of the wall.
#[derive(Debug, Clone, PartialEq)]
pub struct RockPiece {
    /// Pack model name.
    pub model: String,
    pub origin: Vec2,
    pub along: Vec2,
    /// The wall's top at `origin` and its drop to the foot, metres, the top rising `grade`
    /// metres a metre over the ground (x, z): a ramp's side tilts the rock with its fall.
    pub top: f32,
    pub drop: f32,
    pub grade: Vec2,
    /// Where the model's y = 0 stands below the wall's top, in nominal metres (its highest
    /// point at the top, `-max y`).
    pub offset: f32,
    /// The drop the rock is nominally scaled for: the wall's real drop over it scales y.
    pub nominal: f32,
    /// Metres the whole rock stands higher than `top` (a lip slab's rise past the wall's
    /// top, whose top the shader planes back onto it).
    pub lift: f32,
    /// A lip slab's wall line and how far the ground reaches past it (D193); a face rock's
    /// wall line alone. None for rubble.
    pub edge: Option<RockEdge>,
}

/// A lip slab's ground line (D193): the wall's curve over the slab, four points along it
/// (the drop on its left, out at (−dz, dx) of its direction), the ground covering the slab
/// up to the curve moved out by `reach` there (back where it is negative), then fading to
/// the slab's own stone.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RockEdge {
    /// The curve over the slab, in its direction, world x, z.
    pub points: [Vec2; 4],
    /// Metres the ground's line lies out past the curve at each point.
    pub reach: [f32; 4],
    /// The height the slab's top lies flat at, at each point (the wall's own top there):
    /// every slab of a wall planed onto the one surface, level on a plateau, falling with a
    /// ramp's side.
    pub tops: [f32; 4],
    /// Metres across which the top fades from the ground to its stone, centred on the line.
    /// 0 for a face rock, which only carries its wall's line (`points`): nothing of it is
    /// drawn behind that line, where it lies under the ground.
    pub fade: f32,
}

/// One kit's rocks of one kind on a map, in its rock material.
#[derive(Debug, Clone, PartialEq)]
pub struct RockKit {
    pub rock: RockLook,
    pub pieces: Vec<RockPiece>,
    /// How its up-facing tops are coloured.
    pub tops: RockTops,
}

/// How a kit's up-facing rock is coloured (`RockKit::tops`; the numbers are the shader's,
/// `terrain.wgsl` `rock.tiles.z`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RockTops {
    /// Lip slabs (D193): whatever ground lies there, the base ground too, up to each slab's
    /// wall line (`RockPiece::edge`), fading to the bare stone past it.
    Ground = 1,
    /// Face rocks and rubble (D193): their own stone only.
    Bare = 2,
}

/// Every kit's rocks on a map ([`super::TerrainDesc::rocks`]).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RockLayout {
    pub kits: Vec<RockKit>,
}

/// A piece's geometry in model space.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PieceModel {
    pub positions: Vec<Vec3>,
    pub normals: Vec<Vec3>,
    /// The piece's own look per vertex (`COLOR_0`, linear): its albedo × baked occlusion,
    /// which modulates the strata; white without.
    pub colors: Vec<Vec3>,
    /// `TEXCOORD_0` per vertex (none: no textures).
    pub uvs: Vec<Vec2>,
    pub indices: Vec<u32>,
    /// Its baked textures, when its material has a base colour image.
    pub textures: Option<PieceTextures>,
}

/// A piece's baked material: pack texture entries, and where they landed in the terrain's
/// tile arrays.
#[derive(Debug, Clone, PartialEq)]
pub struct PieceTextures {
    /// Base colour (sRGB).
    pub albedo: String,
    /// Tangent-space normal map (glTF's: green up the image).
    pub normal: Option<String>,
    /// The occlusion and roughness image (glTF's layout: r occlusion, g roughness).
    pub surface: Option<String>,
    /// Which of `surface`'s channels the material reads.
    pub occlusion: bool,
    pub rough: bool,
    /// The material's linear base colour and roughness factors.
    pub color: Vec3,
    pub roughness: f32,
    /// Layers in the terrain's albedo, normal and occlusion arrays (the terrain assigns
    /// them when it builds the arrays).
    pub layers: [u32; 3],
}

/// The most layers a tile array holds (WebGPU's limit, and an instance's 8 bits each).
pub const MAX_TILE_LAYERS: usize = 256;

const TEXTURED: u32 = 1 << 24;
const HAS_NORMAL: u32 = 1 << 25;
const HAS_OCCLUSION: u32 = 1 << 26;
const HAS_ROUGHNESS: u32 = 1 << 27;
/// An instance whose transform turns its model inside out (mirrored): its triangles face
/// the other way round, which the shader undoes.
const FLIPPED: u32 = 1 << 28;

impl PieceTextures {
    /// What an instance carries: the layers and which maps there are.
    fn bits(&self) -> u32 {
        let [albedo, normal, surface] = self.layers;
        let mut bits = TEXTURED | albedo;
        if self.normal.is_some() {
            bits |= HAS_NORMAL | normal << 8;
        }
        if self.surface.is_some() {
            bits |= surface << 16;
            if self.occlusion {
                bits |= HAS_OCCLUSION;
            }
            if self.rough {
                bits |= HAS_ROUGHNESS;
            }
        }
        bits
    }
}

impl PieceModel {
    /// The full mesh of pack model `name` (every section, level 0).
    pub fn from_pack(pack: &canopy_assets::Pack, name: &str) -> Result<Self> {
        let model = pack.model(name).with_context(|| name.to_owned())?;
        let meta = &model.meta;
        let (min, extent) = (
            Vec3::from(meta.position_min),
            Vec3::from(meta.position_extent),
        );
        let vertices = model.vertices();
        let positions = vertices
            .iter()
            .map(|v| {
                let q = Vec3::new(
                    f32::from(v.position[0]),
                    f32::from(v.position[1]),
                    f32::from(v.position[2]),
                ) / 65535.0;
                min + q * extent
            })
            .collect();
        let normals = vertices.iter().map(|v| octahedral(v.normal)).collect();
        let uvs = vertices
            .iter()
            .map(|v| Vec2::from(model.uv(v.uv)))
            .collect();
        // One material a piece: its first section's.
        let textures = meta
            .sections
            .first()
            .and_then(|s| meta.materials.get(s.material as usize))
            .and_then(|m| {
                let t = &m.textures;
                let albedo = t.base_color.clone()?;
                let surface = t.metallic_roughness.clone().or(t.occlusion.clone());
                Some(PieceTextures {
                    albedo,
                    normal: t.normal.clone(),
                    occlusion: surface.is_some() && t.occlusion == surface,
                    rough: surface.is_some() && t.metallic_roughness == surface,
                    surface,
                    color: Vec3::new(m.base_color[0], m.base_color[1], m.base_color[2]),
                    roughness: m.roughness,
                    layers: [0; 3],
                })
            });
        let colors = match model.colors() {
            Some(colors) => colors
                .iter()
                .map(|c| Vec3::new(linear(c[0]), linear(c[1]), linear(c[2])))
                .collect(),
            None => vec![Vec3::ONE; vertices.len()],
        };
        let source = model.indices();
        let mut indices = Vec::with_capacity(source.len());
        for section in &meta.sections {
            for i in section.first_index..section.first_index + section.index_count {
                indices.push(source.get(i as usize) + section.base_vertex);
            }
        }
        Ok(Self {
            positions,
            normals,
            colors,
            uvs,
            indices,
            textures,
        })
    }

    /// Its triangles without the slivers (an area under 1 % of the longest edge squared),
    /// which on open generated shells show as dark flaps.
    fn solid_indices(&self) -> Vec<u32> {
        self.indices
            .chunks_exact(3)
            .filter(|t| {
                let [a, b, c] = [t[0], t[1], t[2]]
                    .map(|i| self.positions.get(i as usize).copied().unwrap_or_default());
                let longest = (b - a)
                    .length_squared()
                    .max((c - b).length_squared())
                    .max((a - c).length_squared());
                (b - a).cross(c - a).length() * 0.5 >= 0.01 * longest
            })
            .flatten()
            .copied()
            .collect()
    }

    /// The box its positions span.
    fn bounds(&self) -> (Vec3, Vec3) {
        self.positions.iter().fold(
            (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)),
            |(lo, hi), &p| (lo.min(p), hi.max(p)),
        )
    }
}

/// Every model `layout`'s pieces name, from the pack (one that cannot be read is left out
/// with a warning, and its pieces are not shown).
pub fn models(pack: &canopy_assets::Pack, layout: &RockLayout) -> BTreeMap<String, PieceModel> {
    let mut out = BTreeMap::new();
    let mut missing = std::collections::BTreeSet::new();
    for piece in layout.kits.iter().flat_map(|k| &k.pieces) {
        if out.contains_key(&piece.model) || missing.contains(&piece.model) {
            continue;
        }
        match PieceModel::from_pack(pack, &entry(&piece.model)) {
            Ok(m) => {
                out.insert(piece.model.clone(), m);
            }
            Err(e) => {
                tracing::warn!(model = piece.model, error = %e, "cliff kit piece not shown");
                missing.insert(piece.model.clone());
            }
        }
    }
    out
}

/// A display value (sRGB, 0–255) in linear light.
fn linear(c: u8) -> f32 {
    let c = f32::from(c) / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// A kit's model reference as a pack entry: an asset id names its first geometry.
/// The pack entry of a piece's model (an asset id names its `geometry.glb`).
pub fn entry(model: &str) -> String {
    if model.contains('/') {
        model.to_owned()
    } else {
        format!("{model}/geometry.glb")
    }
}

/// Decodes an octahedral snorm16 normal.
fn octahedral(e: [i16; 2]) -> Vec3 {
    let (x, y) = (f32::from(e[0]) / 32767.0, f32::from(e[1]) / 32767.0);
    let z = 1.0 - x.abs() - y.abs();
    let t = (-z).max(0.0);
    let sign = |v: f32| if v >= 0.0 { 1.0 } else { -1.0 };
    Vec3::new(x - t * sign(x), y - t * sign(y), z).normalize_or(Vec3::Y)
}

/// One placed piece on the GPU: its model's space to the world (an affine map, its rows),
/// and what the shader needs of it.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
pub struct RockInstance {
    /// Rows of the 3×4 transform: world = rows · (x, y, z, 1).
    pub rows: [[f32; 4]; 3],
    /// Metres the model's y = 0 stands below the wall's top, how much a metre of model y
    /// is in the world, its roughness, and a lip slab's fade past its wall line (metres).
    pub params: [f32; 4],
    /// The texture layers and what it carries ([`PieceTextures::bits`], [`FLIPPED`]).
    pub layers: u32,
    /// A lip slab's ground line ([`RockEdge`]): its four points (x, z each).
    pub line: [[f32; 4]; 2],
    /// How far out past the curve the ground's line lies at each point.
    pub reach: [f32; 4],
    /// The height its top lies flat at, at each point.
    pub tops: [f32; 4],
}

impl RockInstance {
    /// Where model point `p` lands.
    pub fn apply(&self, p: Vec3) -> Vec3 {
        let p = p.extend(1.0);
        Vec3::new(
            Vec4::from(self.rows[0]).dot(p),
            Vec4::from(self.rows[1]).dot(p),
            Vec4::from(self.rows[2]).dot(p),
        )
    }
}

/// How far a piece's feet reach under the ground at its foot, metres.
pub const FOOT_SINK: f32 = 0.5;

/// The transform that lays `piece`: model x along `along`, z out of the wall, y down the
/// drop scaled to it from the wall's top.
pub fn transform(piece: &RockPiece) -> [[f32; 4]; 3] {
    let nominal = piece.nominal.max(0.5);
    let (origin, along) = (piece.origin, piece.along);
    let out = Vec2::new(-along.y, along.x);
    // Scaled to the drop, never squashed much: where the drop gives out (a ramp's side) the
    // foot sinks. Its feet reach on under the ground at the foot (`FOOT_SINK`), so their
    // ragged ends never open on the sheer ground behind them.
    let k = ((piece.drop + FOOT_SINK) / nominal).max(0.75);
    let height = piece.top + piece.offset * k + piece.lift;
    [
        [along.x, 0.0, out.x, origin.x],
        [piece.grade.dot(along), k, piece.grade.dot(out), height],
        [along.y, 0.0, out.y, origin.y],
    ]
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct RockUniform {
    /// 1 / tile, 1 / band, roughness.
    params: [f32; 3],
    _pad: f32,
    /// The rock texture's albedo and normal layers in the terrain's tile arrays (none: no
    /// normal), how its tops are coloured ([`RockTops`]), and whether the rocks carry their
    /// own colour.
    tiles: [u32; 4],
    /// The faces' grade: gain, saturation.
    grade: [f32; 4],
}

/// One vertex of a piece's model on the GPU.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
struct ModelVertex {
    position: [f32; 3],
    normal: [f32; 3],
    /// The piece's own albedo × baked occlusion (linear; a textured piece's base colour
    /// factor; white where a kit's pieces carry none).
    tint: [f32; 3],
    uv: [f32; 2],
}

/// How large a square of the ground one chunk of instances covers, metres: the unit of
/// culling.
const CHUNK: f32 = 32.0;

/// One model of a kit on the GPU: where its triangles lie in the kit's buffers, and its
/// instances' chunks (each a range of the kit's instances).
struct GpuModel {
    indices: Range<u32>,
    base: i32,
    chunks: Chunks,
}

/// A model's instances by chunk: each chunk's index and its range of the kit's instances.
type Chunks = Vec<(usize, Range<u32>)>;

/// One kit's rock on the GPU.
struct GpuRockKit {
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    instances: wgpu::Buffer,
    group: wgpu::BindGroup,
    models: Vec<GpuModel>,
    /// Each chunk's box over all its instances.
    boxes: Vec<(Vec3, Vec3)>,
    /// Per model, the instance ranges the frame draws for the camera and into the sun's
    /// map.
    main: Vec<Vec<Range<u32>>>,
    shadow: Vec<Vec<Range<u32>>>,
}

/// The kits' rock on the GPU.
pub struct RocksGpu {
    kits: Vec<GpuRockKit>,
    forward: wgpu::RenderPipeline,
    /// Into the occlusion prepass ([`crate::occlusion`]).
    occlusion: wgpu::RenderPipeline,
    shadow: wgpu::RenderPipeline,
    pub bytes: u64,
    /// Model vertices held, over all kits.
    pub vertices: u64,
    /// Pieces placed.
    pub instances: u64,
    /// Triangles the latest frame draws for the camera and into the sun's map.
    pub triangles: u64,
    pub shadow_triangles: u64,
}

/// The instance ranges of `chunks` that `keep` admits, adjacent ones merged.
fn ranges(chunks: &[(usize, Range<u32>)], out: &mut Vec<Range<u32>>, keep: impl Fn(usize) -> bool) {
    out.clear();
    for (_, range) in chunks.iter().filter(|(c, _)| keep(*c)) {
        match out.last_mut() {
            Some(last) if last.end == range.start => last.end = range.end,
            _ => out.push(range.clone()),
        }
    }
}

/// A kit's instances, model by model and chunk by chunk: the instance records, each
/// model's chunks, the chunks' boxes, and each model's place in the shared buffers.
struct Laid {
    instances: Vec<RockInstance>,
    models: Vec<(String, Chunks)>,
    boxes: Vec<(Vec3, Vec3)>,
}

/// Lays `kit`'s pieces as instances of `models`.
fn lay(kit: &RockKit, models: &BTreeMap<String, PieceModel>) -> Laid {
    let _span = tracing::info_span!("rocks_lay", pieces = kit.pieces.len()).entered();
    // Chunk keys, then per model the instances sorted by chunk.
    let mut chunk_of: BTreeMap<(i32, i32), usize> = BTreeMap::new();
    let mut by_model: BTreeMap<&str, Vec<(usize, RockInstance)>> = BTreeMap::new();
    let mut boxes: Vec<(Vec3, Vec3)> = Vec::new();
    for piece in &kit.pieces {
        let Some(model) = models.get(&piece.model) else {
            continue;
        };
        let rows = transform(piece);
        let textures = model.textures.as_ref();
        let mut instance = RockInstance {
            rows,
            params: [
                -piece.offset * rows[1][1] - piece.lift,
                rows[1][1],
                textures.map_or(kit.rock.roughness, |t| t.roughness),
                piece.edge.map_or(0.0, |e| e.fade),
            ],
            layers: textures.map_or(0, PieceTextures::bits),
            line: piece.edge.map_or([[0.0; 4]; 2], |e| {
                let p = e.points;
                [
                    [p[0].x, p[0].y, p[1].x, p[1].y],
                    [p[2].x, p[2].y, p[3].x, p[3].y],
                ]
            }),
            reach: piece.edge.map_or([0.0; 4], |e| e.reach),
            tops: piece.edge.map_or([0.0; 4], |e| e.tops),
        };
        let [a, b, c] = [0, 1, 2].map(|i| Vec3::new(rows[0][i], rows[1][i], rows[2][i]));
        if a.dot(b.cross(c)) < 0.0 {
            instance.layers |= FLIPPED;
        }
        // Its box: its model's, carried over.
        let (lo, hi) = model.bounds();
        let mut wlo = Vec3::splat(f32::MAX);
        let mut whi = Vec3::splat(f32::MIN);
        for i in 0..8 {
            let p = Vec3::new(
                if i & 1 == 0 { lo.x } else { hi.x },
                if i & 2 == 0 { lo.y } else { hi.y },
                if i & 4 == 0 { lo.z } else { hi.z },
            );
            let w = instance.apply(p);
            wlo = wlo.min(w);
            whi = whi.max(w);
        }
        let centre = (wlo + whi) * 0.5;
        let key = (
            (centre.x / CHUNK).floor() as i32,
            (centre.z / CHUNK).floor() as i32,
        );
        let next = chunk_of.len();
        let chunk = *chunk_of.entry(key).or_insert(next);
        if chunk == boxes.len() {
            boxes.push((wlo, whi));
        } else {
            let b = &mut boxes[chunk];
            *b = (b.0.min(wlo), b.1.max(whi));
        }
        by_model
            .entry(piece.model.as_str())
            .or_default()
            .push((chunk, instance));
    }
    // Chunks in rows over the ground, so the visible ones lie in few runs.
    let mut order: Vec<((i32, i32), usize)> = chunk_of.into_iter().collect();
    order.sort_by_key(|((x, z), _)| (*z, *x));
    let mut rank = vec![0usize; order.len()];
    for (r, (_, chunk)) in order.iter().enumerate() {
        rank[*chunk] = r;
    }
    let mut instances = Vec::new();
    let mut laid = Vec::new();
    for (name, mut list) in by_model {
        list.sort_by_key(|(chunk, _)| rank[*chunk]);
        let mut chunks: Chunks = Vec::new();
        for (chunk, instance) in list {
            let at = instances.len() as u32;
            instances.push(instance);
            match chunks.last_mut() {
                Some((c, range)) if *c == chunk => range.end = at + 1,
                _ => chunks.push((chunk, at..at + 1)),
            }
        }
        laid.push((name.to_owned(), chunks));
    }
    Laid {
        instances,
        models: laid,
        boxes,
    }
}

/// Every placed piece of `kit` as model triangles in the world, for checks: each
/// triangle's corners.
pub fn triangles(kit: &RockKit, models: &BTreeMap<String, PieceModel>) -> Vec<[Vec3; 3]> {
    let mut out = Vec::new();
    for piece in &kit.pieces {
        let Some(model) = models.get(&piece.model) else {
            continue;
        };
        let rows = transform(piece);
        let instance = RockInstance {
            rows,
            ..Zeroable::zeroed()
        };
        for t in model.solid_indices().chunks_exact(3) {
            out.push([t[0], t[1], t[2]].map(|i| instance.apply(model.positions[i as usize])));
        }
    }
    out
}

impl RocksGpu {
    /// Lays out and uploads `layout`, its pieces' models from `models` ([`models`], their
    /// textures' layers assigned); `tiles` are each kit's albedo and normal layers in the
    /// terrain's tile arrays, `terrain_layout` and `shader` the terrain's.
    pub fn new(
        device: &wgpu::Device,
        models: BTreeMap<String, PieceModel>,
        layout: &RockLayout,
        tiles: &[[u32; 2]],
        frame_layout: &wgpu::BindGroupLayout,
        terrain_layout: &wgpu::BindGroupLayout,
        shader: &wgpu::ShaderModule,
    ) -> Result<Option<Self>> {
        if layout.kits.iter().all(|k| k.pieces.is_empty()) {
            return Ok(None);
        }
        let _span = tracing::info_span!("rocks_upload").entered();
        let rock_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("rock"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 2,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let (mut bytes, mut held, mut placed) = (0u64, 0u64, 0u64);
        let mut kits = Vec::new();
        for (kit, tile) in layout.kits.iter().zip(tiles) {
            let laid = lay(kit, &models);
            if laid.instances.is_empty() {
                continue;
            }
            // The kit's models, one after another in one pair of buffers.
            let mut vertices: Vec<ModelVertex> = Vec::new();
            let mut indices: Vec<u32> = Vec::new();
            let mut gpu_models = Vec::new();
            let mut coloured = false;
            for (name, chunks) in laid.models {
                let Some(model) = models.get(&name) else {
                    continue;
                };
                let base = vertices.len() as i32;
                let tint = model.textures.as_ref().map(|t| t.color);
                coloured |= tint.is_none() && model.colors.iter().any(|c| c.min_element() < 0.99);
                vertices.extend(model.positions.iter().enumerate().map(|(i, p)| {
                    ModelVertex {
                        position: p.to_array(),
                        normal: model.normals.get(i).copied().unwrap_or(Vec3::Y).to_array(),
                        tint: tint
                            .unwrap_or_else(|| model.colors.get(i).copied().unwrap_or(Vec3::ONE))
                            .to_array(),
                        uv: model.uvs.get(i).copied().unwrap_or_default().to_array(),
                    }
                }));
                let first = indices.len() as u32;
                indices.extend(model.solid_indices());
                gpu_models.push(GpuModel {
                    indices: first..indices.len() as u32,
                    base,
                    chunks,
                });
            }
            let rock = &kit.rock;
            let uniform = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("rock"),
                contents: bytemuck::bytes_of(&RockUniform {
                    params: [
                        1.0 / rock.tile.max(0.1),
                        1.0 / rock.band.max(0.1),
                        rock.roughness,
                    ],
                    _pad: 0.0,
                    tiles: [tile[0], tile[1], kit.tops as u32, u32::from(coloured)],
                    grade: rock.face.as_ref().map_or([1.0, 1.0, 0.0, 0.0], |f| {
                        [f.gain.max(0.0), f.saturation.max(0.0), 0.0, 0.0]
                    }),
                }),
                usage: wgpu::BufferUsages::UNIFORM,
            });
            let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("rock"),
                layout: &rock_layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 2,
                    resource: uniform.as_entire_binding(),
                }],
            });
            let vertex_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("rock models"),
                contents: bytemuck::cast_slice(&vertices),
                usage: wgpu::BufferUsages::VERTEX,
            });
            let index_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("rock model indices"),
                contents: bytemuck::cast_slice(&indices),
                usage: wgpu::BufferUsages::INDEX,
            });
            let instance_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("rock instances"),
                contents: bytemuck::cast_slice(&laid.instances),
                usage: wgpu::BufferUsages::VERTEX,
            });
            bytes += vertex_buffer.size() + index_buffer.size() + instance_buffer.size();
            held += vertices.len() as u64;
            placed += laid.instances.len() as u64;
            tracing::info!(
                models = gpu_models.len(),
                vertices = vertices.len(),
                instances = laid.instances.len(),
                chunks = laid.boxes.len(),
                "cliff kit rock"
            );
            let count = gpu_models.len();
            kits.push(GpuRockKit {
                vertices: vertex_buffer,
                indices: index_buffer,
                instances: instance_buffer,
                group,
                models: gpu_models,
                boxes: laid.boxes,
                main: vec![Vec::new(); count],
                shadow: vec![Vec::new(); count],
            });
        }
        if kits.is_empty() {
            return Ok(None);
        }
        let vertex_attributes = wgpu::vertex_attr_array![
            0 => Float32x3, 1 => Float32x3, 2 => Float32x3, 3 => Float32x2
        ];
        let instance_attributes = wgpu::vertex_attr_array![
            4 => Float32x4, 5 => Float32x4, 6 => Float32x4, 7 => Float32x4, 8 => Uint32, 9 => Float32x4, 10 => Float32x4, 11 => Float32x4, 12 => Float32x4
        ];
        let buffers = [
            Some(wgpu::VertexBufferLayout {
                array_stride: std::mem::size_of::<ModelVertex>() as u64,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &vertex_attributes,
            }),
            Some(wgpu::VertexBufferLayout {
                array_stride: std::mem::size_of::<RockInstance>() as u64,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &instance_attributes,
            }),
        ];
        let forward_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("rock"),
            bind_group_layouts: &[Some(frame_layout), Some(terrain_layout), Some(&rock_layout)],
            immediate_size: 0,
        });
        let forward = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("rock"),
            layout: Some(&forward_layout),
            vertex: wgpu::VertexState {
                module: shader,
                entry_point: Some("vs_rock"),
                compilation_options: Default::default(),
                buffers: &buffers,
            },
            // Generated pieces are open shells (double-sided in their glTF): their insides
            // draw too, shaded as the side facing the eye.
            primitive: wgpu::PrimitiveState {
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(targets::scene_depth_prepassed(true)),
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: shader,
                entry_point: Some("fs_rock"),
                compilation_options: Default::default(),
                targets: &targets::forward_targets(None, true),
            }),
            multiview_mask: None,
            cache: None,
        });
        let occlusion = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("rock occlusion"),
            layout: Some(&forward_layout),
            vertex: wgpu::VertexState {
                module: shader,
                entry_point: Some("vs_rock"),
                compilation_options: Default::default(),
                buffers: &buffers,
            },
            primitive: wgpu::PrimitiveState {
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(crate::occlusion::depth_state()),
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: shader,
                entry_point: Some("fs_rock_occlusion"),
                compilation_options: Default::default(),
                targets: &crate::occlusion::targets(),
            }),
            multiview_mask: None,
            cache: None,
        });
        let shadow_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("rock shadow"),
            bind_group_layouts: &[Some(frame_layout)],
            immediate_size: 0,
        });
        let shadow = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("rock shadow"),
            layout: Some(&shadow_layout),
            vertex: wgpu::VertexState {
                module: shader,
                entry_point: Some("vs_rock_shadow"),
                compilation_options: Default::default(),
                buffers: &buffers,
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(targets::shadow_depth()),
            multisample: wgpu::MultisampleState::default(),
            // A lip slab casts no shadow where it is the ground (D193).
            fragment: Some(wgpu::FragmentState {
                module: shader,
                entry_point: Some("fs_rock_shadow"),
                compilation_options: Default::default(),
                targets: &[],
            }),
            multiview_mask: None,
            cache: None,
        });
        Ok(Some(Self {
            kits,
            forward,
            occlusion,
            shadow,
            bytes,
            vertices: held,
            instances: placed,
            triangles: 0,
            shadow_triangles: 0,
        }))
    }

    /// How many kits' rock it holds.
    pub fn parts(&self) -> usize {
        self.kits.len()
    }

    /// Chooses the chunks the frame draws: those in the camera's view (`view`, its frustum
    /// planes), and with `sun` those whose shadow can fall into it.
    pub fn prepare(&mut self, view: &[Vec4; 6], sun: Option<(&[Vec4; 6], &CasterCull)>) {
        let _span = tracing::trace_span!("rocks_prepare").entered();
        self.triangles = 0;
        self.shadow_triangles = 0;
        for kit in &mut self.kits {
            let seen: Vec<bool> = kit
                .boxes
                .iter()
                .map(|(lo, hi)| box_visible(view, *lo, *hi))
                .collect();
            let cast: Vec<bool> = match sun {
                Some((planes, casters)) => kit
                    .boxes
                    .iter()
                    .map(|(lo, hi)| {
                        let centre = (*lo + *hi) * 0.5;
                        box_visible(planes, *lo, *hi)
                            && casters.casts_into_view(centre.extend((*hi - centre).length()))
                    })
                    .collect(),
                None => vec![false; kit.boxes.len()],
            };
            for (m, model) in kit.models.iter().enumerate() {
                ranges(&model.chunks, &mut kit.main[m], |c| seen[c]);
                ranges(&model.chunks, &mut kit.shadow[m], |c| cast[c]);
                let per = u64::from(model.indices.len() as u32 / 3);
                let count =
                    |r: &[Range<u32>]| r.iter().map(|r| u64::from(r.len() as u32)).sum::<u64>();
                self.triangles += per * count(&kit.main[m]);
                self.shadow_triangles += per * count(&kit.shadow[m]);
            }
        }
    }

    /// The rock in the camera's view; `terrain` is the terrain's bind group. The draw count.
    pub fn draw_forward<'a>(
        &'a self,
        pass: &mut wgpu::RenderPass<'a>,
        terrain: &'a wgpu::BindGroup,
    ) -> u32 {
        self.draw_main(pass, terrain, &self.forward)
    }

    /// The same rock into the occlusion prepass.
    pub fn draw_occlusion<'a>(
        &'a self,
        pass: &mut wgpu::RenderPass<'a>,
        terrain: &'a wgpu::BindGroup,
    ) -> u32 {
        self.draw_main(pass, terrain, &self.occlusion)
    }

    fn draw_main<'a>(
        &'a self,
        pass: &mut wgpu::RenderPass<'a>,
        terrain: &'a wgpu::BindGroup,
        pipeline: &'a wgpu::RenderPipeline,
    ) -> u32 {
        let mut draws = 0;
        for kit in &self.kits {
            if kit.main.iter().all(Vec::is_empty) {
                continue;
            }
            if draws == 0 {
                pass.set_pipeline(pipeline);
                pass.set_bind_group(1, terrain, &[]);
            }
            pass.set_bind_group(2, &kit.group, &[]);
            pass.set_vertex_buffer(0, kit.vertices.slice(..));
            pass.set_vertex_buffer(1, kit.instances.slice(..));
            pass.set_index_buffer(kit.indices.slice(..), wgpu::IndexFormat::Uint32);
            for (model, ranges) in kit.models.iter().zip(&kit.main) {
                for range in ranges {
                    pass.draw_indexed(model.indices.clone(), model.base, range.clone());
                    draws += 1;
                }
            }
        }
        draws
    }

    /// The rock whose shadow can reach the view, into the sun's map.
    pub fn draw_shadow<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>) -> u32 {
        let mut draws = 0;
        for kit in &self.kits {
            if kit.shadow.iter().all(Vec::is_empty) {
                continue;
            }
            if draws == 0 {
                pass.set_pipeline(&self.shadow);
            }
            pass.set_vertex_buffer(0, kit.vertices.slice(..));
            pass.set_vertex_buffer(1, kit.instances.slice(..));
            pass.set_index_buffer(kit.indices.slice(..), wgpu::IndexFormat::Uint32);
            for (model, ranges) in kit.models.iter().zip(&kit.shadow) {
                for range in ranges {
                    pass.draw_indexed(model.indices.clone(), model.base, range.clone());
                    draws += 1;
                }
            }
        }
        draws
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A unit quad facing +Z at the wall's face, from the top down one level, over x 0…4,
    /// and a point on its top 2 m back.
    fn slab() -> PieceModel {
        let positions = vec![
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(4.0, 0.0, 0.0),
            Vec3::new(0.0, -3.0, 0.0),
            Vec3::new(4.0, -3.0, 0.0),
            Vec3::new(2.0, 0.0, -2.0),
        ];
        PieceModel {
            normals: vec![Vec3::Z; positions.len()],
            colors: vec![Vec3::ONE; positions.len()],
            positions,
            indices: vec![0, 2, 1, 1, 2, 3],
            ..Default::default()
        }
    }

    fn piece(origin: Vec2, along: Vec2) -> RockPiece {
        RockPiece {
            model: "slab".into(),
            origin,
            along,
            top: 6.0,
            drop: 3.3,
            grade: Vec2::ZERO,
            offset: 0.0,
            nominal: 3.0,
            lift: 0.0,
            edge: None,
        }
    }

    /// A rock turned along its `along`, scaled by its length, z out of the wall, y down by
    /// the wall's real drop; a ramp's side tilts it with its fall.
    #[test]
    fn rocks_turn_scale_and_tilt_with_their_wall() {
        // Running +Z (twice its size), the wall's drop on −X.
        let mut rock = piece(Vec2::new(10.0, 5.0), Vec2::new(0.0, 2.0));
        let laid = RockInstance {
            rows: transform(&rock),
            ..Zeroable::zeroed()
        };
        let near = |a: Vec3, b: Vec3| (a - b).length() < 1e-4;
        assert!(near(laid.apply(Vec3::ZERO), Vec3::new(10.0, 6.0, 5.0)));
        assert!(near(
            laid.apply(Vec3::new(4.0, 0.0, 0.0)),
            Vec3::new(10.0, 6.0, 13.0)
        ));
        assert!(near(
            laid.apply(Vec3::new(0.0, 0.0, 1.0)),
            Vec3::new(8.0, 6.0, 5.0)
        ));
        // Down by the wall's own drop, its feet under the foot's ground.
        assert!(near(
            laid.apply(Vec3::new(0.0, -3.0, 0.0)),
            Vec3::new(10.0, 6.0 - 3.3 - FOOT_SINK, 5.0)
        ));
        // On a ramp's side falling along +Z, its far end lower by the fall.
        rock.grade = Vec2::new(0.0, -0.25);
        let tilted = RockInstance {
            rows: transform(&rock),
            ..Zeroable::zeroed()
        };
        assert!(near(
            tilted.apply(Vec3::new(4.0, 0.0, 0.0)),
            Vec3::new(10.0, 4.0, 13.0)
        ));
    }

    /// A kit is laid model by model, its instances in chunks whose boxes hold them, every
    /// rock once.
    #[test]
    fn a_kit_is_laid_in_chunks_that_hold_its_pieces() {
        let pieces: Vec<RockPiece> = (0..25)
            .map(|i| piece(Vec2::new(i as f32 * 4.0, 0.0), Vec2::X))
            .collect();
        let kit = RockKit {
            rock: rock(),
            pieces,
            tops: RockTops::Bare,
        };
        let models = BTreeMap::from([("slab".to_owned(), slab())]);
        let laid = lay(&kit, &models);
        assert_eq!(laid.instances.len(), 25);
        assert_eq!(laid.boxes.len(), 4, "100 m in chunks of {CHUNK} m");
        let (_, chunks) = &laid.models[0];
        let mut seen = 0;
        for (chunk, range) in chunks {
            let (lo, hi) = laid.boxes[*chunk];
            for i in range.clone() {
                let p = laid.instances[i as usize].apply(Vec3::new(2.0, -1.0, 0.0));
                assert!(p.cmpge(lo - 1e-3).all() && p.cmple(hi + 1e-3).all());
                seen += 1;
            }
        }
        assert_eq!(seen, 25);
    }

    fn rock() -> RockLook {
        RockLook {
            albedo: "a".into(),
            normal: None,
            band: 3.0,
            tile: 4.0,
            roughness: 0.8,
            face: None,
        }
    }
}
