//! Terrain on the GPU: textures and chunk lists.

use super::{
    CHUNK, ChunkDraw, ChunkGrid, LODS, LayerKind, MAX_LAYERS, NO_LAYER, TerrainDesc, box_visible,
    foundations::{self, Foundation},
};
use crate::{camera::CameraView, device::GpuFeatures, targets, texture};
use anyhow::{Context, Result};
use bytemuck::{Pod, Zeroable};
use glam::Vec4;
use wgpu::util::DeviceExt;

/// Projected height error a chunk level may have, in pixels.
pub const MAX_ERROR_PIXELS: f32 = 1.0;
/// Level used for the terrain in the shadow map.
pub const SHADOW_LOD: u8 = 1;

const NONE: u32 = 0xffff;
const KIND_BASE: u32 = 0;
const KIND_TILED: u32 = 1;

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct LayerUniform {
    /// kind, albedo, normal (array layers), 0
    kind: [u32; 4],
    /// tiling, blend, edge, breakup
    params: [f32; 4],
    tint: [f32; 4],
    /// the texture's turn (cosine, sine) and offset (`TerrainLayer::frame`)
    frame: [f32; 4],
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct TerrainUniform {
    grid: [f32; 4],
    /// Paint samples per side, per cell, 1 / per side, 0.
    paint: [f32; 4],
    counts: [u32; 4],
    /// Painted ground: corner x, z, 1 / width, 1 / depth; zero width when absent.
    overlay: [f32; 4],
    /// The first of the ground-under-grass mask slices + 1; 0 without grass.
    under: [u32; 4],
    layers: [LayerUniform; MAX_LAYERS],
}

/// One foundation in view (`foundations.rs`), as the vertex shader reads it.
#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct FoundationRecord {
    /// Centre x, z and half width, depth.
    rect: [f32; 4],
    /// Base height.
    base: [f32; 4],
}

impl FoundationRecord {
    fn of(f: &Foundation) -> Self {
        Self {
            rect: [f.center[0], f.center[1], f.half[0], f.half[1]],
            base: [f.base, 0.0, 0.0, 0.0],
        }
    }
}

/// The foundations' GPU side: the records in view and their pipelines.
struct FoundationsGpu {
    shown: Vec<Foundation>,
    layout: wgpu::BindGroupLayout,
    main: (wgpu::Buffer, wgpu::BindGroup),
    shadow: (wgpu::Buffer, wgpu::BindGroup),
    capacity: usize,
    main_count: u32,
    shadow_count: u32,
    forward: wgpu::RenderPipeline,
    depth: wgpu::RenderPipeline,
    records: Vec<FoundationRecord>,
}

impl FoundationsGpu {
    fn buffers(
        device: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
        capacity: usize,
    ) -> [(wgpu::Buffer, wgpu::BindGroup); 2] {
        ["foundations", "foundation shadows"].map(|label| {
            let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: (capacity * std::mem::size_of::<FoundationRecord>()) as u64,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(label),
                layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 1,
                    resource: buffer.as_entire_binding(),
                }],
            });
            (buffer, group)
        })
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct ChunkRecord {
    position: u32,
    levels: u32,
    extra: u32,
    pad: u32,
}

impl ChunkRecord {
    fn of(c: &ChunkDraw) -> Self {
        let [l, r, t, b] = c.neighbours;
        Self {
            position: c.x | (c.z << 16),
            levels: u32::from(c.lod)
                | (u32::from(l) << 8)
                | (u32::from(r) << 16)
                | (u32::from(t) << 24),
            extra: u32::from(b),
            pad: 0,
        }
    }
}

/// Index ranges of the chunk grid at each level.
/// Why pack texture `name` cannot be a layer of the tile array `first` began (every layer
/// of an array has one size, format and mip count), or none when it can.
fn tile_misfit(pack: &canopy_assets::Pack, first: &str, name: &str) -> Option<String> {
    let texture = match pack.texture(name) {
        Ok(t) => t,
        Err(e) => return Some(format!("{name}: {e}")),
    };
    let array = pack.texture(first).ok()?;
    let (m, a) = (&texture.meta, &array.meta);
    let fits = crate::texture::array_fit(m, a).is_some();
    (!fits).then(|| {
        format!(
            "{name} is {:?} {}×{} with {} mips; the terrain's tiles are {:?} {}×{} with {}",
            m.format,
            m.width,
            m.height,
            m.mips.len(),
            a.format,
            a.width,
            a.height,
            a.mips.len()
        )
    })
}

fn lod_indices() -> (Vec<u32>, [(u32, u32); LODS]) {
    let mut indices = Vec::new();
    let mut ranges = [(0, 0); LODS];
    for (lod, range) in ranges.iter_mut().enumerate() {
        let n = CHUNK >> lod;
        let start = indices.len() as u32;
        let row = n + 1;
        for j in 0..n {
            for i in 0..n {
                let a = j * row + i;
                let b = a + 1;
                let c = a + row;
                let d = c + 1;
                indices.extend_from_slice(&[a, c, b, b, c, d]);
            }
        }
        *range = (start, indices.len() as u32 - start);
    }
    (indices, ranges)
}

/// The least rise across a vertex's neighbour that is a cliff's, not the ground's slope:
/// half a level (the generator's least wall, D159). Ground never rises that much a metre.
const CLIFF_RISE: f32 = 1.5;

/// The ground's slope through a vertex at `h` between neighbours `before` and `after` (a
/// metre each side): their central difference; a neighbour a cliff away is left out, the
/// other side's slope taken alone, so ground running to a cliff's edge is lit flat to it
/// rather than bending over the drop (D185).
fn ground_slope(before: f32, h: f32, after: f32) -> f32 {
    let cliff = |d: f32| d.abs() >= CLIFF_RISE;
    match (cliff(h - before), cliff(after - h)) {
        (false, false) => (after - before) * 0.5,
        (true, false) => after - h,
        (false, true) => h - before,
        (true, true) => 0.0,
    }
}

/// Per-vertex normals from the ground's slope ([`ground_slope`]: central differences, no
/// cliff's drop in them; the ground as it stood before the walls sank it, `lit`), as the old ground normal (≈ (−1.02 ∂h/∂x, 1, −1.02 ∂h/∂z)),
/// packed as RGBA8 snorm.
fn normals(desc: &TerrainDesc) -> Vec<[i8; 4]> {
    let w = desc.vertices() as i64;
    let lit = desc.lit.as_ref().filter(|l| l.len() == desc.heights.len());
    let height_at = |x: i64, z: i64| match lit {
        Some(lit) => {
            let last = w - 1;
            lit[(z.clamp(0, last) * w + x.clamp(0, last)) as usize]
        }
        None => desc.height_at(x, z),
    };
    let mut out = Vec::with_capacity((w * w) as usize);
    for z in 0..w {
        for x in 0..w {
            let h = height_at(x, z);
            let gx = ground_slope(height_at(x - 1, z), h, height_at(x + 1, z));
            let gz = ground_slope(height_at(x, z - 1), h, height_at(x, z + 1));
            let n = glam::Vec3::new(-1.02 * gx, 1.0, -1.02 * gz).normalize();
            out.push([
                (n.x * 127.0).round() as i8,
                (n.y * 127.0).round() as i8,
                (n.z * 127.0).round() as i8,
                0,
            ]);
        }
    }
    out
}

/// Which tiles were added to the arrays for a layer: pack entries, or tiles in memory
/// (by address: the editor makes them once and keeps them).
#[derive(Debug, Clone, PartialEq)]
enum TileKey {
    Pack(String, String),
    Memory(usize),
}

/// The terrain's binding as made, kept so the editor's ground textures (D171) can change
/// a layer's numbers and tiles in place: the uniform is written again, and tiles not in
/// the arrays join copies of them that grow by those tiles.
struct Ground {
    layout: wgpu::BindGroupLayout,
    /// Heights, normals, masks, atlas cells, layer lists, albedo, normal and occlusion
    /// tiles: bindings 0–7.
    views: [wgpu::TextureView; 8],
    overlay: wgpu::TextureView,
    /// Clamp and tile samplers: bindings 8 and 9.
    samplers: [wgpu::Sampler; 2],
    buffer: wgpu::Buffer,
    /// The uniform as made.
    uniform: Box<TerrainUniform>,
    /// The tile arrays as made.
    albedo: wgpu::Texture,
    normal: wgpu::Texture,
    /// Each layer's albedo and normal pack entries as made.
    tiles: Vec<(String, String)>,
    /// The tiles added to the arrays now, by layer, and the grown arrays' views.
    added: Vec<(usize, TileKey)>,
    grown: Option<(wgpu::TextureView, wgpu::TextureView)>,
    /// The grass roots' colour bake: its pipeline and target.
    bake: Option<(wgpu::RenderPipeline, wgpu::TextureView)>,
}

impl Ground {
    /// The terrain's bind group, with other albedo and normal tile arrays when given.
    fn bind(
        &self,
        device: &wgpu::Device,
        tiles: Option<(&wgpu::TextureView, &wgpu::TextureView)>,
    ) -> wgpu::BindGroup {
        let mut entries: Vec<wgpu::BindGroupEntry> = self
            .views
            .iter()
            .enumerate()
            .map(|(i, v)| wgpu::BindGroupEntry {
                binding: i as u32,
                resource: wgpu::BindingResource::TextureView(match (i, tiles) {
                    (5, Some((albedo, _))) => albedo,
                    (6, Some((_, normal))) => normal,
                    _ => v,
                }),
            })
            .collect();
        for (i, sampler) in self.samplers.iter().enumerate() {
            entries.push(wgpu::BindGroupEntry {
                binding: 8 + i as u32,
                resource: wgpu::BindingResource::Sampler(sampler),
            });
        }
        entries.push(wgpu::BindGroupEntry {
            binding: 10,
            resource: self.buffer.as_entire_binding(),
        });
        entries.push(wgpu::BindGroupEntry {
            binding: 11,
            resource: wgpu::BindingResource::TextureView(&self.overlay),
        });
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("terrain"),
            layout: &self.layout,
            entries: &entries,
        })
    }

    /// Bakes the ground's colour from above (again) for the grass roots.
    fn rebake(&self, device: &wgpu::Device, queue: &wgpu::Queue, group: &wgpu::BindGroup) {
        let Some((pipeline, target)) = &self.bake else {
            return;
        };
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("grass ground bake"),
        });
        {
            let mut rp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("grass ground bake"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            rp.set_pipeline(pipeline);
            rp.set_bind_group(1, group, &[]);
            rp.draw(0..3, 0..1);
        }
        queue.submit([encoder.finish()]);
    }
}

/// Where an added tile comes from.
enum TileSource<'a> {
    Pack(&'a str),
    Memory(&'a super::TileImage),
}

/// A copy of tile array `base` with `extra` tiles after its layers.
fn grown_array(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    features: GpuFeatures,
    pack: &canopy_assets::Pack,
    base: &wgpu::Texture,
    extra: &[TileSource<'_>],
) -> Result<wgpu::Texture> {
    let count = base.depth_or_array_layers();
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("terrain tiles, grown"),
        size: wgpu::Extent3d {
            width: base.width(),
            height: base.height(),
            depth_or_array_layers: count + extra.len() as u32,
        },
        mip_level_count: base.mip_level_count(),
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: base.format(),
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("terrain tiles, grown"),
    });
    for level in 0..base.mip_level_count() {
        let at = |t| wgpu::TexelCopyTextureInfo {
            texture: t,
            mip_level: level,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        };
        // Whole blocks: a compressed level is copied at block size.
        let size = base
            .size()
            .mip_level_size(level, wgpu::TextureDimension::D2)
            .physical_size(base.format());
        encoder.copy_texture_to_texture(
            at(base),
            at(&texture),
            wgpu::Extent3d {
                depth_or_array_layers: count,
                ..size
            },
        );
    }
    queue.submit([encoder.finish()]);
    for (j, source) in extra.iter().enumerate() {
        let packed;
        let (stored, width, height, levels): (_, _, _, Vec<&[u8]>) = match source {
            TileSource::Pack(name) => {
                packed = pack.texture(name).with_context(|| name.to_string())?;
                let m = &packed.meta;
                let levels = (0..m.mips.len()).map(|l| packed.level(l)).collect();
                (m.format, m.width, m.height, levels)
            }
            TileSource::Memory(image) => (
                image.format,
                image.width,
                image.height,
                image.levels.iter().map(Vec::as_slice).collect(),
            ),
        };
        let format = if stored.is_compressed() && !features.bc {
            stored.uncompressed()
        } else {
            stored
        };
        if width != base.width()
            || height != base.height()
            || levels.len() != base.mip_level_count() as usize
            || texture::wgpu_format(format) != base.format()
        {
            anyhow::bail!(
                "a tile is {stored:?} {width}×{height} with {} mips; the terrain's are {:?} {}×{} with {}",
                levels.len(),
                base.format(),
                base.width(),
                base.height(),
                base.mip_level_count()
            );
        }
        let (mut w, mut h) = (width, height);
        for (level, bytes) in levels.into_iter().enumerate() {
            let decoded;
            let bytes = if format == stored {
                bytes
            } else {
                decoded = canopy_assets::decode_texture(stored, w, h, 1, bytes);
                &decoded
            };
            let layer = count + j as u32;
            texture::write_level(
                queue,
                &texture,
                format,
                level as u32,
                layer,
                (w, h, 1),
                bytes,
            );
            (w, h) = ((w / 2).max(1), (h / 2).max(1));
        }
    }
    Ok(texture)
}

/// Terrain resources and pipelines.
pub struct TerrainGpu {
    grid: ChunkGrid,
    /// The lowest ground, less a metre.
    lowest: f32,
    index_buffer: wgpu::Buffer,
    ranges: [(u32, u32); LODS],
    bind_group: wgpu::BindGroup,
    main_chunks: wgpu::Buffer,
    shadow_chunks: wgpu::Buffer,
    main_group: wgpu::BindGroup,
    shadow_group: wgpu::BindGroup,
    forward: wgpu::RenderPipeline,
    /// Into the occlusion prepass ([`crate::occlusion`]).
    occlusion: wgpu::RenderPipeline,
    shadow: wgpu::RenderPipeline,
    /// The walls' tops (D125): vertices, indices, their count, the pipeline and the one
    /// into the occlusion prepass.
    caps: Option<(
        wgpu::Buffer,
        wgpu::Buffer,
        u32,
        wgpu::RenderPipeline,
        wgpu::RenderPipeline,
    )>,
    /// The cliff kits' rock along the walls.
    pub rocks: Option<super::rocks::RocksGpu>,
    foundations: FoundationsGpu,
    /// The map's grass blades (D127).
    grass: Option<super::grass::GrassGpu>,
    /// The binding as made, for the editor's ground textures (D171).
    ground: Ground,
    // Scratch, reused every frame.
    draws: Vec<ChunkDraw>,
    shadow_draws: Vec<ChunkDraw>,
    levels: Vec<u8>,
    records: Vec<ChunkRecord>,
    main_counts: [(u32, u32); LODS],
    shadow_count: u32,
    /// The level the shadow pass draws its chunks at ([`SHADOW_LOD`]; the light bake's 0).
    shadow_lod: u8,
    /// Draws the ground's albedo from above over the whole terrain (`terrain.wgsl fs_bake`).
    albedo_pipeline: wgpu::RenderPipeline,
    /// The ground's material picture, for rock that takes the ground under it.
    picture: Option<TerrainPicture>,
    /// Bytes of GPU memory.
    pub bytes: u64,
    /// Cells whose layer list had to drop a layer.
    pub crowded_cells: usize,
}

/// The terrain's ground picture ([`crate::landscape::GroundPicture::for_terrain`]): the
/// pipeline that draws it whole (`terrain.wgsl fs_picture`), the fine level's colour and
/// normal layers it draws into, and its square as the frame names it.
struct TerrainPicture {
    pipeline: wgpu::RenderPipeline,
    colour: wgpu::TextureView,
    normal: wgpu::TextureView,
    square: [f32; 4],
}

/// Counts of the last prepared frame.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TerrainStats {
    pub chunks: u32,
    pub shadow_chunks: u32,
    pub triangles: u64,
    pub shadow_triangles: u64,
    pub draws: u32,
    /// Building foundations in view.
    pub foundations: u32,
}

impl TerrainGpu {
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        features: GpuFeatures,
        pack: &canopy_assets::Pack,
        desc: &TerrainDesc,
        frame_layout: &wgpu::BindGroupLayout,
        picture: Option<&crate::landscape::GroundPicture>,
    ) -> Result<Self> {
        let _span = tracing::info_span!("terrain_upload").entered();
        desc.validate().map_err(anyhow::Error::msg)?;
        let vertices = desc.vertices();
        let mut bytes = 0u64;
        let tex2d = |label: &str, format, w: u32, h: u32, layers: u32| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: w,
                    height: h,
                    depth_or_array_layers: layers,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            })
        };
        let write = |tex: &wgpu::Texture, layer: u32, data: &[u8], row: u32, w: u32, h: u32| {
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: tex,
                    mip_level: 0,
                    origin: wgpu::Origin3d {
                        x: 0,
                        y: 0,
                        z: layer,
                    },
                    aspect: wgpu::TextureAspect::All,
                },
                data,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row),
                    rows_per_image: Some(h),
                },
                wgpu::Extent3d {
                    width: w,
                    height: h,
                    depth_or_array_layers: 1,
                },
            );
        };

        let heights = tex2d(
            "terrain heights",
            wgpu::TextureFormat::R32Float,
            vertices,
            vertices,
            1,
        );
        write(
            &heights,
            0,
            bytemuck::cast_slice(&desc.heights),
            vertices * 4,
            vertices,
            vertices,
        );
        let normal_tex = tex2d(
            "terrain normals",
            wgpu::TextureFormat::Rgba8Snorm,
            vertices,
            vertices,
            1,
        );
        write(
            &normal_tex,
            0,
            bytemuck::cast_slice(&normals(desc)),
            vertices * 4,
            vertices,
            vertices,
        );
        bytes += u64::from(vertices * vertices) * 8;

        let layer_count = desc.layers.len() as u32;
        // The layers' painted weights (D188), one slice each at the paint's samples.
        let side = desc.paint_side();
        let masks = tex2d(
            "terrain paint",
            wgpu::TextureFormat::R8Unorm,
            side,
            side,
            layer_count,
        );
        for (i, layer) in desc.layers.iter().enumerate() {
            write(&masks, i as u32, &layer.mask, side, side, side);
        }
        bytes += u64::from(side * side * layer_count);
        // The ground under the grass (grass.rs `under`), at the vertices.
        let under = desc
            .grass
            .as_ref()
            .map(|g| super::grass::under(g, desc.span as usize));
        let under_tex = tex2d(
            "terrain under grass",
            wgpu::TextureFormat::R8Unorm,
            vertices,
            vertices,
            under.as_ref().map_or(1, |u| u.len() as u32),
        );
        for (i, slice) in under.iter().flatten().enumerate() {
            write(&under_tex, i as u32, slice, vertices, vertices, vertices);
            bytes += u64::from(vertices * vertices);
        }

        let (selection, crowded_cells) = super::select_layers(desc);
        if crowded_cells > 0 {
            tracing::warn!(crowded_cells, "terrain cells reached by more than 4 layers");
        }
        let select_tex = tex2d(
            "terrain layer lists",
            wgpu::TextureFormat::Rgba8Uint,
            desc.span,
            desc.span,
            1,
        );
        write(
            &select_tex,
            0,
            bytemuck::cast_slice(&selection),
            desc.span * 4,
            desc.span,
            desc.span,
        );
        bytes += u64::from(desc.span * desc.span * 4);

        // Tile arrays: only layers some cell uses are loaded.
        let used: Vec<bool> = (0..desc.layers.len())
            .map(|i| {
                selection
                    .iter()
                    .any(|s| s.contains(&(i as u8)) && i as u8 != NO_LAYER)
            })
            .collect();
        let mut albedo_names: Vec<String> = Vec::new();
        let mut normal_names: Vec<String> = Vec::new();
        let mut occlusion_names: Vec<String> = Vec::new();
        let index_of = |names: &mut Vec<String>, name: &str| -> u32 {
            match names.iter().position(|n| n == name) {
                Some(i) => i as u32,
                None => {
                    names.push(name.to_owned());
                    names.len() as u32 - 1
                }
            }
        };
        let mut layer_uniforms = [LayerUniform::zeroed(); MAX_LAYERS];
        for (i, layer) in desc.layers.iter().enumerate() {
            let (kind, params) = match &layer.kind {
                LayerKind::Base { tiling } => (KIND_BASE, [*tiling, 0.0, 0.0, 0.0]),
                LayerKind::Tiled {
                    tiling,
                    blend,
                    edge,
                    breakup,
                } => (KIND_TILED, [*tiling, *blend, *edge, *breakup]),
            };
            let (ar, nh) = if used[i] {
                (
                    index_of(&mut albedo_names, &layer.albedo),
                    index_of(&mut normal_names, &layer.normal),
                )
            } else {
                (NONE, NONE)
            };
            layer_uniforms[i] = LayerUniform {
                kind: [kind, ar, nh, 0],
                params,
                tint: [layer.tint[0], layer.tint[1], layer.tint[2], 0.0],
                frame: layer.frame,
            };
        }
        // The cliff kits' rock samples the same tile arrays (the shader stage has no
        // texture bindings to spare).
        let rock_tiles: Vec<[u32; 2]> = desc
            .rocks
            .iter()
            .flat_map(|r| &r.kits)
            .map(|k| {
                [
                    index_of(&mut albedo_names, &k.rock.albedo),
                    k.rock
                        .normal
                        .as_deref()
                        .map_or(NONE, |n| index_of(&mut normal_names, n)),
                ]
            })
            .collect();
        // Their pieces' baked textures are further layers of the arrays: a piece whose
        // images do not fit them (another size, or no room) is drawn without, from its
        // vertex colour.
        let mut rock_models = desc
            .rocks
            .as_ref()
            .map(|r| super::rocks::models(pack, r))
            .unwrap_or_default();
        for (name, model) in &mut rock_models {
            let Some(t) = &mut model.textures else {
                continue;
            };
            let wanted = [
                (&albedo_names, Some(&t.albedo)),
                (&normal_names, t.normal.as_ref()),
                (&occlusion_names, t.surface.as_ref()),
            ];
            let misfit = wanted.iter().find_map(|(names, texture)| {
                let texture = (*texture)?;
                (!names.contains(texture)).then_some(())?;
                if names.len() >= super::rocks::MAX_TILE_LAYERS {
                    return Some(format!("{texture}: the tile array is full"));
                }
                tile_misfit(pack, names.first()?, texture)
            });
            if let Some(why) = misfit {
                tracing::warn!(
                    model = name,
                    why,
                    "cliff kit piece drawn without its textures"
                );
                model.textures = None;
                continue;
            }
            t.layers = [
                index_of(&mut albedo_names, &t.albedo),
                t.normal
                    .as_deref()
                    .map_or(0, |n| index_of(&mut normal_names, n)),
                t.surface
                    .as_deref()
                    .map_or(0, |n| index_of(&mut occlusion_names, n)),
            ];
        }
        let array = |label: &str, names: &[String]| -> Result<wgpu::Texture> {
            if names.is_empty() {
                return Ok(texture::solid(
                    device,
                    queue,
                    label,
                    wgpu::TextureFormat::Rgba8Unorm,
                    [255, 0, 0, 255],
                ));
            }
            let (tex, size) = texture::upload_array(device, queue, features, pack, label, names)?;
            tracing::debug!(label, layers = names.len(), size, "terrain tiles");
            Ok(tex)
        };
        let albedo = array("terrain albedo", &albedo_names)?;
        let normal = array("terrain normal", &normal_names)?;
        let occlusion = array("terrain occlusion", &occlusion_names)?;
        for (names, t) in [
            (&albedo_names, &albedo),
            (&normal_names, &normal),
            (&occlusion_names, &occlusion),
        ] {
            let per_layer: u64 = (0..t.mip_level_count())
                .map(|l| {
                    let (w, h) = ((t.width() >> l).max(1), (t.height() >> l).max(1));
                    u64::from(w.div_ceil(4) * h.div_ceil(4) * 16)
                })
                .sum();
            bytes += per_layer * names.len().max(1) as u64;
        }

        let uniform = TerrainUniform {
            grid: [
                desc.origin,
                desc.span as f32,
                vertices as f32,
                1.0 / vertices as f32,
            ],
            paint: [
                side as f32,
                super::PAINT_PER_CELL as f32,
                1.0 / side as f32,
                0.0,
            ],
            // The sheer ground behind kit pieces is drawn in the first kit's rock.
            counts: [
                0,
                0,
                layer_count,
                rock_tiles.first().map_or(0, |t| t[0] + 1),
            ],
            overlay: desc.overlay.as_ref().map_or([0.0; 4], |o| {
                [o.rect[0], o.rect[1], 1.0 / o.rect[2], 1.0 / o.rect[3]]
            }),
            // `CANOPY_SHOW_BACKING` (a debug view, D159): the sheer ground behind kit rock
            // drawn pure magenta, so any of it that shows can be seen and counted.
            under: [
                under.as_ref().map_or(0, |_| 1),
                u32::from(std::env::var_os("CANOPY_SHOW_BACKING").is_some()),
                // `CANOPY_SHOW_MESH` (a debug view): the ground's cells and their triangles,
                // the walls' tops tinted magenta, lip slabs red, face rocks and rubble blue.
                u32::from(std::env::var_os("CANOPY_SHOW_MESH").is_some()),
                0,
            ],
            layers: layer_uniforms,
        };
        let uniform_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("terrain"),
            contents: bytemuck::bytes_of(&uniform),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });

        let clamp_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("terrain clamp"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let tile_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("terrain tiles"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            anisotropy_clamp: 8,
            ..Default::default()
        });

        let vf = wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT;
        let tex_entry = |binding, visibility, sample_type, dim| wgpu::BindGroupLayoutEntry {
            binding,
            visibility,
            ty: wgpu::BindingType::Texture {
                sample_type,
                view_dimension: dim,
                multisampled: false,
            },
            count: None,
        };
        let filterable = wgpu::TextureSampleType::Float { filterable: true };
        let d2 = wgpu::TextureViewDimension::D2;
        let d2a = wgpu::TextureViewDimension::D2Array;
        let frag = wgpu::ShaderStages::FRAGMENT;
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("terrain"),
            entries: &[
                tex_entry(
                    0,
                    vf,
                    wgpu::TextureSampleType::Float { filterable: false },
                    d2,
                ),
                tex_entry(1, frag, filterable, d2),
                tex_entry(2, frag, filterable, d2a),
                tex_entry(3, frag, filterable, d2a),
                tex_entry(4, frag, wgpu::TextureSampleType::Uint, d2),
                tex_entry(5, frag, filterable, d2a),
                tex_entry(6, frag, filterable, d2a),
                tex_entry(7, frag, filterable, d2a),
                wgpu::BindGroupLayoutEntry {
                    binding: 8,
                    visibility: frag,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 9,
                    visibility: frag,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                tex_entry(11, frag, filterable, d2),
                wgpu::BindGroupLayoutEntry {
                    binding: 10,
                    visibility: vf,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let array_view = |t: &wgpu::Texture| {
            t.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(wgpu::TextureViewDimension::D2Array),
                ..Default::default()
            })
        };
        let plain = |t: &wgpu::Texture| t.create_view(&wgpu::TextureViewDescriptor::default());
        let overlay_texture = match &desc.overlay {
            Some(o) => texture::upload(
                device,
                queue,
                features,
                &pack
                    .texture(&o.texture)
                    .with_context(|| o.texture.clone())?,
            ),
            None => texture::solid(
                device,
                queue,
                "no overlay",
                wgpu::TextureFormat::Rgba8UnormSrgb,
                [0; 4],
            ),
        };
        let ground = Ground {
            views: [
                plain(&heights),
                plain(&normal_tex),
                array_view(&masks),
                array_view(&under_tex),
                plain(&select_tex),
                array_view(&albedo),
                array_view(&normal),
                array_view(&occlusion),
            ],
            overlay: plain(&overlay_texture),
            samplers: [clamp_sampler, tile_sampler],
            buffer: uniform_buffer,
            uniform: Box::new(uniform),
            layout,
            albedo,
            normal,
            tiles: desc
                .layers
                .iter()
                .map(|l| (l.albedo.clone(), l.normal.clone()))
                .collect(),
            added: Vec::new(),
            grown: None,
            bake: None,
        };
        let bind_group = ground.bind(device, None);
        let layout = ground.layout.clone();

        let chunk_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("terrain chunks"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let grid = ChunkGrid::new(desc);
        let capacity =
            u64::from(grid.chunks * grid.chunks) * std::mem::size_of::<ChunkRecord>() as u64;
        let chunk_buffer = |label| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: capacity,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let main_chunks = chunk_buffer("terrain chunks");
        let shadow_chunks = chunk_buffer("terrain shadow chunks");
        let group = |buffer: &wgpu::Buffer| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("terrain chunks"),
                layout: &chunk_layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: buffer.as_entire_binding(),
                }],
            })
        };
        let main_group = group(&main_chunks);
        let shadow_group = group(&shadow_chunks);

        let (indices, ranges) = lod_indices();
        let index_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("terrain indices"),
            contents: bytemuck::cast_slice(&indices),
            usage: wgpu::BufferUsages::INDEX,
        });
        bytes += (indices.len() * 4) as u64 + capacity * 2;

        let shader = crate::shader::module(
            device,
            "terrain",
            crate::shader::LIT,
            include_str!("../../shaders/terrain.wgsl"),
        );
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("terrain"),
            bind_group_layouts: &[Some(frame_layout), Some(&layout), Some(&chunk_layout)],
            immediate_size: 0,
        });
        let primitive = wgpu::PrimitiveState {
            cull_mode: Some(wgpu::Face::Back),
            ..Default::default()
        };
        let forward = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("terrain"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive,
            depth_stencil: Some(targets::scene_depth_prepassed(true)),
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &targets::forward_targets(None, true),
            }),
            multiview_mask: None,
            cache: None,
        });
        let occlusion = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("terrain occlusion"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive,
            depth_stencil: Some(crate::occlusion::depth_state()),
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_occlusion"),
                compilation_options: Default::default(),
                targets: &crate::occlusion::targets(),
            }),
            multiview_mask: None,
            cache: None,
        });
        let shadow = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("terrain shadow"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_shadow"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState {
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(targets::shadow_depth()),
            multisample: wgpu::MultisampleState::default(),
            fragment: None,
            multiview_mask: None,
            cache: None,
        });

        let foundation_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("foundations"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let foundation_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("foundations"),
                bind_group_layouts: &[Some(frame_layout), Some(&layout), Some(&foundation_layout)],
                immediate_size: 0,
            });
        let foundation_forward = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("foundations"),
            layout: Some(&foundation_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_foundation"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState {
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(targets::scene_depth(true)),
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_foundation"),
                compilation_options: Default::default(),
                targets: &targets::forward_targets(None, true),
            }),
            multiview_mask: None,
            cache: None,
        });
        let foundation_depth = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("foundation shadows"),
            layout: Some(&foundation_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_foundation_shadow"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState {
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(targets::shadow_depth()),
            multisample: wgpu::MultisampleState::default(),
            fragment: None,
            multiview_mask: None,
            cache: None,
        });
        let capacity = 64;
        let [foundation_main, foundation_shadow] =
            FoundationsGpu::buffers(device, &foundation_layout, capacity);
        let foundations = FoundationsGpu {
            shown: Vec::new(),
            layout: foundation_layout,
            main: foundation_main,
            shadow: foundation_shadow,
            capacity,
            main_count: 0,
            shadow_count: 0,
            forward: foundation_forward,
            depth: foundation_depth,
            records: Vec::new(),
        };

        let lowest = desc.heights.iter().copied().fold(f32::MAX, f32::min);

        // The walls' tops, shaded as the ground (D125).
        let caps = desc
            .caps
            .as_ref()
            .filter(|c| !c.indices.is_empty())
            .map(|caps| {
                let vertices = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("wall tops"),
                    contents: bytemuck::cast_slice(&caps.vertices),
                    usage: wgpu::BufferUsages::VERTEX,
                });
                let indices = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("wall top indices"),
                    contents: bytemuck::cast_slice(&caps.indices),
                    usage: wgpu::BufferUsages::INDEX,
                });
                let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("wall tops"),
                    bind_group_layouts: &[Some(frame_layout), Some(&layout)],
                    immediate_size: 0,
                });
                let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some("wall tops"),
                    layout: Some(&layout),
                    vertex: wgpu::VertexState {
                        module: &shader,
                        entry_point: Some("vs_cap"),
                        compilation_options: Default::default(),
                        buffers: &[Some(wgpu::VertexBufferLayout {
                            array_stride: std::mem::size_of::<super::CapVertex>() as u64,
                            step_mode: wgpu::VertexStepMode::Vertex,
                            attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x2],
                        })],
                    },
                    primitive: wgpu::PrimitiveState {
                        cull_mode: None,
                        ..Default::default()
                    },
                    depth_stencil: Some(targets::scene_depth_prepassed(true)),
                    multisample: wgpu::MultisampleState::default(),
                    fragment: Some(wgpu::FragmentState {
                        module: &shader,
                        entry_point: Some("fs_cap"),
                        compilation_options: Default::default(),
                        targets: &targets::forward_targets(None, true),
                    }),
                    multiview_mask: None,
                    cache: None,
                });
                // Into the occlusion prepass too, so the ambient occlusion sees the top, not
                // the ground the wall sank under it.
                let occlusion = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some("wall tops occlusion"),
                    layout: Some(&layout),
                    vertex: wgpu::VertexState {
                        module: &shader,
                        entry_point: Some("vs_cap"),
                        compilation_options: Default::default(),
                        buffers: &[Some(wgpu::VertexBufferLayout {
                            array_stride: std::mem::size_of::<super::CapVertex>() as u64,
                            step_mode: wgpu::VertexStepMode::Vertex,
                            attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x2],
                        })],
                    },
                    primitive: wgpu::PrimitiveState {
                        cull_mode: None,
                        ..Default::default()
                    },
                    depth_stencil: Some(crate::occlusion::depth_state()),
                    multisample: wgpu::MultisampleState::default(),
                    fragment: Some(wgpu::FragmentState {
                        module: &shader,
                        entry_point: Some("fs_cap_occlusion"),
                        compilation_options: Default::default(),
                        targets: &crate::occlusion::targets(),
                    }),
                    multiview_mask: None,
                    cache: None,
                });
                (
                    vertices,
                    indices,
                    caps.indices.len() as u32,
                    pipeline,
                    occlusion,
                )
            });
        let rocks = match &desc.rocks {
            Some(rocks) => super::rocks::RocksGpu::new(
                device,
                rock_models,
                rocks,
                &rock_tiles,
                frame_layout,
                &layout,
                &shader,
            )?,
            None => None,
        };
        bytes += rocks.as_ref().map_or(0, |r| r.bytes);

        // The map's grass: the ground's albedo baked from above once (its roots' colour),
        // then the blades' own resources.
        let mut ground = ground;
        // The ground's albedo from above (the grass roots' colour, the light bake's bounce).
        let albedo_pipeline = {
            let bake_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("ground albedo"),
                bind_group_layouts: &[None, Some(&layout)],
                immediate_size: 0,
            });
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("ground albedo"),
                layout: Some(&bake_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_bake"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs_bake"),
                    compilation_options: Default::default(),
                    targets: &[Some(crate::bake::ALBEDO_FORMAT.into())],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        // The ground's material picture, drawn whole into the fine level (for rock that takes
        // the ground under it, D189 addendum).
        let picture = picture.filter(|p| p.size().0 > 1).map(|p| {
            let (colour, normal) = p.layers(0);
            let picture_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("terrain picture"),
                bind_group_layouts: &[None, Some(&layout)],
                immediate_size: 0,
            });
            let format = crate::landscape::GroundPicture::FORMAT;
            let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("terrain picture"),
                layout: Some(&picture_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_bake"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs_picture"),
                    compilation_options: Default::default(),
                    targets: &[Some(format.into()), Some(format.into())],
                }),
                multiview_mask: None,
                cache: None,
            });
            TerrainPicture {
                pipeline,
                colour: colour.clone(),
                normal: normal.clone(),
                square: [desc.origin, desc.origin, 1.0 / desc.span as f32, 1.0],
            }
        });
        let grass = match &desc.grass {
            Some(grass) => {
                let _span = tracing::info_span!("grass_ground_bake").entered();
                let bake = super::grass::GroundBake::target(device, desc.span);
                let target = bake
                    .texture
                    .create_view(&wgpu::TextureViewDescriptor::default());
                ground.bake = Some((albedo_pipeline.clone(), target));
                ground.rebake(device, queue, &bind_group);
                let gpu =
                    super::grass::GrassGpu::new(device, queue, grass, desc, &bake, frame_layout)?;
                bytes += gpu.bytes;
                Some(gpu)
            }
            None => None,
        };

        let terrain = Self {
            grass,
            ground,
            lowest: lowest - 1.0,
            draws: Vec::with_capacity((grid.chunks * grid.chunks) as usize),
            shadow_draws: Vec::with_capacity((grid.chunks * grid.chunks) as usize),
            levels: Vec::with_capacity((grid.chunks * grid.chunks) as usize),
            records: Vec::with_capacity((grid.chunks * grid.chunks) as usize),
            grid,
            index_buffer,
            ranges,
            bind_group,
            main_chunks,
            shadow_chunks,
            main_group,
            shadow_group,
            forward,
            occlusion,
            shadow,
            caps,
            rocks,
            foundations,
            main_counts: [(0, 0); LODS],
            shadow_count: 0,
            shadow_lod: SHADOW_LOD,
            albedo_pipeline,
            picture,
            bytes,
            crowded_cells,
        };
        terrain.draw_picture(device, queue);
        Ok(terrain)
    }

    /// Draws the ground's material picture whole, when the terrain keeps one.
    fn draw_picture(&self, device: &wgpu::Device, queue: &wgpu::Queue) {
        let Some(p) = &self.picture else {
            return;
        };
        let _span = tracing::info_span!("terrain_picture").entered();
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("terrain picture"),
        });
        {
            let attachment = |view| {
                Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })
            };
            let mut rp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("terrain picture"),
                color_attachments: &[attachment(&p.colour), attachment(&p.normal)],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            rp.set_pipeline(&p.pipeline);
            rp.set_bind_group(1, &self.bind_group, &[]);
            rp.draw(0..3, 0..1);
        }
        queue.submit([encoder.finish()]);
    }

    /// The square the ground's picture covers as the frame names it (low x, low z,
    /// 1 / side, 1), when the terrain keeps one.
    pub fn picture_square(&self) -> Option<[f32; 4]> {
        self.picture.as_ref().map(|p| p.square)
    }

    /// Chooses chunks and levels for the camera and the shadow view and uploads them.
    /// The lowest ground, less a metre: nothing below it can be seen.
    pub fn lowest(&self) -> f32 {
        self.lowest
    }

    /// Draws the biome's ground layers by `looks` (the editor's ground textures, D171):
    /// each named layer with its numbers and, when given, other tiles; every other layer
    /// as made. Tiles not in the arrays join copies of them (made again only when the
    /// added tiles change), and the grass roots' colour is baked again.
    pub fn set_ground(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        features: GpuFeatures,
        pack: &canopy_assets::Pack,
        looks: &[super::GroundLayerLook],
    ) -> Result<()> {
        let _span = tracing::info_span!("terrain_set_ground").entered();
        let g = &mut self.ground;
        let mut uniform = *g.uniform;
        let count = g.tiles.len();
        let mut added: Vec<(usize, TileKey)> = Vec::new();
        let mut albedo: Vec<TileSource<'_>> = Vec::new();
        let mut normal: Vec<TileSource<'_>> = Vec::new();
        for look in looks.iter().filter(|l| l.layer < count) {
            let layer = &mut uniform.layers[look.layer];
            match layer.kind[0] {
                KIND_BASE => layer.params[0] = look.tiling,
                KIND_TILED => layer.params = [look.tiling, look.blend, look.edge, look.breakup],
                _ => continue,
            }
            layer.tint[..3].copy_from_slice(&look.tint);
            layer.frame = look.frame;
            // Only a layer some cell uses has tiles.
            if layer.kind[1] == NONE {
                continue;
            }
            let own = &g.tiles[look.layer];
            match &look.tiles {
                Some(super::GroundTiles::Pack {
                    albedo: a,
                    normal: n,
                }) if (a, n) != (&own.0, &own.1) => {
                    added.push((look.layer, TileKey::Pack(a.clone(), n.clone())));
                    albedo.push(TileSource::Pack(a));
                    normal.push(TileSource::Pack(n));
                }
                Some(super::GroundTiles::Memory(pair)) => {
                    let at = std::sync::Arc::as_ptr(pair) as usize;
                    added.push((look.layer, TileKey::Memory(at)));
                    albedo.push(TileSource::Memory(&pair.albedo));
                    normal.push(TileSource::Memory(&pair.normal));
                }
                _ => {}
            }
        }
        if added != g.added {
            g.grown = if added.is_empty() {
                None
            } else {
                let view = |t: wgpu::Texture| {
                    t.create_view(&wgpu::TextureViewDescriptor {
                        dimension: Some(wgpu::TextureViewDimension::D2Array),
                        ..Default::default()
                    })
                };
                let a = grown_array(device, queue, features, pack, &g.albedo, &albedo)?;
                let n = grown_array(device, queue, features, pack, &g.normal, &normal)?;
                Some((view(a), view(n)))
            };
            g.added = added;
            self.bind_group = g.bind(device, g.grown.as_ref().map(|(a, n)| (a, n)));
        }
        let (albedo_count, normal_count) = (
            g.albedo.depth_or_array_layers(),
            g.normal.depth_or_array_layers(),
        );
        for (j, (layer, _)) in g.added.iter().enumerate() {
            uniform.layers[*layer].kind[1] = albedo_count + j as u32;
            uniform.layers[*layer].kind[2] = normal_count + j as u32;
        }
        queue.write_buffer(&g.buffer, 0, bytemuck::bytes_of(&uniform));
        g.rebake(device, queue, &self.bind_group);
        self.draw_picture(device, queue);
        Ok(())
    }

    pub fn prepare(
        &mut self,
        queue: &impl crate::upload::Writes,
        camera: &CameraView,
        screen_height: f32,
        shadow_planes: Option<&[Vec4; 6]>,
    ) -> TerrainStats {
        let _span = tracing::trace_span!("terrain_prepare").entered();
        self.grid.select(
            camera,
            screen_height,
            MAX_ERROR_PIXELS,
            &mut self.draws,
            &mut self.levels,
        );
        self.records.clear();
        self.records.extend(self.draws.iter().map(ChunkRecord::of));
        if !self.records.is_empty() {
            queue.write_buffer(&self.main_chunks, 0, bytemuck::cast_slice(&self.records));
        }
        self.main_counts = [(0, 0); LODS];
        let mut start = 0u32;
        for lod in 0..LODS {
            let count = self.draws.iter().filter(|d| d.lod as usize == lod).count() as u32;
            self.main_counts[lod] = (start, count);
            start += count;
        }
        self.shadow_count = 0;
        self.shadow_lod = SHADOW_LOD;
        if let Some(planes) = shadow_planes {
            self.grid
                .visible_in(planes, SHADOW_LOD, &mut self.shadow_draws);
            self.records.clear();
            self.records
                .extend(self.shadow_draws.iter().map(ChunkRecord::of));
            if !self.records.is_empty() {
                queue.write_buffer(&self.shadow_chunks, 0, bytemuck::cast_slice(&self.records));
            }
            self.shadow_count = self.records.len() as u32;
        }
        self.prepare_foundations(queue, camera, shadow_planes);
        let triangles = self
            .main_counts
            .iter()
            .enumerate()
            .map(|(lod, (_, n))| u64::from(*n) * u64::from(self.ranges[lod].1 / 3))
            .sum();
        TerrainStats {
            chunks: self.draws.len() as u32,
            shadow_chunks: self.shadow_count,
            triangles,
            shadow_triangles: u64::from(self.shadow_count)
                * u64::from(self.ranges[SHADOW_LOD as usize].1 / 3),
            draws: self.main_counts.iter().filter(|c| c.1 > 0).count() as u32,
            foundations: self.foundations.main_count,
        }
    }

    /// The light bake's casters (D186): every chunk at full detail into the shadow pass, the
    /// cliff kit's rock whole, no foundations (buildings are not baked). The next
    /// [`Self::prepare`] puts the frame's back.
    pub fn prepare_bake(&mut self, queue: &impl crate::upload::Writes) {
        let all = crate::bake::ALL_PLANES;
        self.grid.visible_in(&all, 0, &mut self.shadow_draws);
        self.records.clear();
        self.records
            .extend(self.shadow_draws.iter().map(ChunkRecord::of));
        if !self.records.is_empty() {
            queue.write_buffer(&self.shadow_chunks, 0, bytemuck::cast_slice(&self.records));
        }
        self.shadow_count = self.records.len() as u32;
        self.shadow_lod = 0;
        self.foundations.shadow_count = 0;
        if let Some(rocks) = &mut self.rocks {
            let casters = crate::bake::all_casters();
            rocks.prepare(&all, Some((&all, &casters)));
        }
    }

    /// Draws the ground's albedo from above into `target` ([`crate::bake::ALBEDO_FORMAT`]),
    /// its texels spanning the whole terrain: the light bake's bounce (D186).
    pub fn draw_albedo(&self, encoder: &mut wgpu::CommandEncoder, target: &wgpu::TextureView) {
        let mut rp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("ground albedo"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        rp.set_pipeline(&self.albedo_pipeline);
        rp.set_bind_group(1, &self.bind_group, &[]);
        rp.draw(0..3, 0..1);
    }

    /// The building foundations to draw (D44); only a changed list costs anything.
    pub fn set_foundations(&mut self, device: &wgpu::Device, list: &[Foundation]) {
        let f = &mut self.foundations;
        if f.shown == list {
            return;
        }
        if list.len() > f.capacity {
            f.capacity = list.len().next_power_of_two();
            [f.main, f.shadow] = FoundationsGpu::buffers(device, &f.layout, f.capacity);
        }
        f.shown.clear();
        f.shown.extend_from_slice(list);
    }

    /// Culls the foundations against the camera and the sun's view and uploads them.
    fn prepare_foundations(
        &mut self,
        queue: &impl crate::upload::Writes,
        camera: &CameraView,
        shadow_planes: Option<&[Vec4; 6]>,
    ) {
        let f = &mut self.foundations;
        let mut upload = |planes: &[Vec4; 6], buffer: &wgpu::Buffer| -> u32 {
            f.records.clear();
            f.records.extend(
                f.shown
                    .iter()
                    .filter(|x| {
                        let (min, max) = x.bounds();
                        box_visible(planes, min, max)
                    })
                    .map(FoundationRecord::of),
            );
            if !f.records.is_empty() {
                queue.write_buffer(buffer, 0, bytemuck::cast_slice(&f.records));
            }
            f.records.len() as u32
        };
        f.main_count = upload(&camera.frustum(), &f.main.0);
        f.shadow_count = match shadow_planes {
            Some(planes) => upload(planes, &f.shadow.0),
            None => 0,
        };
    }

    /// Into the occlusion prepass: the ground and the cliff kit's rock (as `draw_forward`
    /// shades them).
    pub fn draw_occlusion<'a>(
        &'a self,
        pass: &mut wgpu::RenderPass<'a>,
        frame: &'a wgpu::BindGroup,
    ) -> u32 {
        pass.set_pipeline(&self.occlusion);
        pass.set_bind_group(0, frame, &[]);
        pass.set_bind_group(1, &self.bind_group, &[]);
        pass.set_bind_group(2, &self.main_group, &[]);
        pass.set_index_buffer(self.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
        let mut draws = 0;
        for (lod, &(start, count)) in self.main_counts.iter().enumerate() {
            if count == 0 {
                continue;
            }
            let (first, n) = self.ranges[lod];
            pass.draw_indexed(first..first + n, 0, start..start + count);
            draws += 1;
        }
        if let Some((vertices, indices, count, _, occlusion)) = &self.caps {
            pass.set_pipeline(occlusion);
            pass.set_vertex_buffer(0, vertices.slice(..));
            pass.set_index_buffer(indices.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..*count, 0, 0..1);
            draws += 1;
        }
        if let Some(rocks) = &self.rocks {
            draws += rocks.draw_occlusion(pass, &self.bind_group);
        }
        draws
    }

    pub fn draw_forward<'a>(
        &'a self,
        pass: &mut wgpu::RenderPass<'a>,
        frame: &'a wgpu::BindGroup,
    ) -> u32 {
        pass.set_pipeline(&self.forward);
        pass.set_bind_group(0, frame, &[]);
        pass.set_bind_group(1, &self.bind_group, &[]);
        pass.set_bind_group(2, &self.main_group, &[]);
        pass.set_index_buffer(self.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
        let mut draws = 0;
        for (lod, &(start, count)) in self.main_counts.iter().enumerate() {
            if count == 0 {
                continue;
            }
            let (first, n) = self.ranges[lod];
            pass.draw_indexed(first..first + n, 0, start..start + count);
            draws += 1;
        }
        if let Some((vertices, indices, count, pipeline, _)) = &self.caps {
            pass.set_pipeline(pipeline);
            pass.set_vertex_buffer(0, vertices.slice(..));
            pass.set_index_buffer(indices.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..*count, 0, 0..1);
            draws += 1;
        }
        if let Some(rocks) = &self.rocks {
            draws += rocks.draw_forward(pass, &self.bind_group);
        }
        let f = &self.foundations;
        if f.main_count > 0 {
            pass.set_pipeline(&f.forward);
            pass.set_bind_group(2, &f.main.1, &[]);
            pass.draw(0..foundations::VERTICES, 0..f.main_count);
            draws += 1;
        }
        draws
    }

    pub fn draw_shadow<'a>(
        &'a self,
        pass: &mut wgpu::RenderPass<'a>,
        frame: &'a wgpu::BindGroup,
    ) -> u32 {
        let mut draws = 0;
        pass.set_bind_group(0, frame, &[]);
        pass.set_bind_group(1, &self.bind_group, &[]);
        if self.shadow_count > 0 {
            pass.set_pipeline(&self.shadow);
            pass.set_bind_group(2, &self.shadow_group, &[]);
            pass.set_index_buffer(self.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
            let (first, n) = self.ranges[self.shadow_lod as usize];
            pass.draw_indexed(first..first + n, 0, 0..self.shadow_count);
            draws += 1;
        }
        let f = &self.foundations;
        if f.shadow_count > 0 {
            pass.set_pipeline(&f.depth);
            pass.set_bind_group(2, &f.shadow.1, &[]);
            pass.draw(0..foundations::VERTICES, 0..f.shadow_count);
            draws += 1;
        }
        if let Some(rocks) = &self.rocks {
            draws += rocks.draw_shadow(pass);
        }
        draws
    }

    /// The focus ground height and terrain queries for cameras.
    pub fn chunk_grid(&self) -> &ChunkGrid {
        &self.grid
    }

    /// The map's grass, when it has any.
    pub fn grass(&self) -> Option<&super::grass::GrassGpu> {
        self.grass.as_ref()
    }

    pub fn grass_mut(&mut self) -> Option<&mut super::grass::GrassGpu> {
        self.grass.as_mut()
    }
}
