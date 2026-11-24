//! Grass (D127): blades over the cells a map paints (`terrain/grass-cover.grid`), in the
//! kinds its biome lists (`grass`).
//!
//! - **Placing** (`grass_cull.wgsl`, in the culling's compute pass): the CPU keeps the
//!   8 × 8-cell patches that hold grass with their bounds and lists those in view each
//!   frame; on the GPU each cell places its candidates where a hash of the cell puts them,
//!   keeps those its grass holds, thins them with distance and appends the blades in view
//!   to one list, with the ground's colour at each root (baked once from the terrain's own
//!   composite, [`GROUND_TEXELS`] a metre). The same map always grows the same grass.
//! - **Drawing** (`grass.wgsl`): one indirect draw of five-triangle strips in the forward
//!   pass, opaque (no alpha), swaying in the wind by the frame's time, lit as the ground
//!   and taking the sun's shadows; blades cast none.
//! - **Ground**: under a sward the ground takes its blades' colour and less of the sky
//!   ([`under`], terrain.wgsl), as far as its kind closes, so a sward is one carpet.
//! - **Edges**: grass has a share per vertex ([`GrassDesc::weight`], [`fade`]): full
//!   inside what is painted, fading over [`FADE_IN`] metres in from its edge and
//!   [`FADE_OUT`] metres out, and the cells it fades into grow the nearest painted kind.
//!   Blades read the share and their kind a little away from where they stand (a broad
//!   and a fine wander, their own jitter), thin and shorten with it, so an edge meanders
//!   and feathers out over a few metres and never follows a cell line.

use super::{TerrainDesc, box_visible};
use crate::camera::CameraView;
use bytemuck::{Pod, Zeroable};
use canopy_content::look::{GRASS_MAX_KINDS, GrassKind};
use glam::{Vec3, Vec4};
use wgpu::util::DeviceExt;

/// Cells per patch side (the compute shader's workgroup).
pub const PATCH: u32 = 8;
/// A cell's flag: its ground is flat at its highest corner (a wall's top covers it).
pub const FLAT: u8 = 0x80;
/// A cell's kind bits.
pub const KIND_MASK: u8 = 0x0f;
/// Most blades one frame draws.
pub const CAPACITY: u32 = 1 << 20;
/// Vertices of a blade (a strip: three segments and the tip).
pub const BLADE_VERTICES: u32 = 7;
/// Most texels a metre of the ground-colour bake holds.
pub const GROUND_TEXELS: u32 = 4;
/// The bake's widest side.
const GROUND_MAX_SIZE: u32 = 4096;
/// Pixels a metre of ground spans where grass is at its full density, and where none is
/// left (beyond the view's play).
const FULL_PIXELS_PER_METRE: f32 = 9.0;
const NO_PIXELS_PER_METRE: f32 = 3.5;
/// Grass thins from this many times the focus distance and is gone at the second.
const FOCUS_REACH: [f32; 2] = [1.6, 2.4];
/// Cells away a blade may read its kind (grass_cull.wgsl `REACH`).
const REACH: u32 = 2;
/// How far a blade may stand past its patch's cells (metres).
const PATCH_MARGIN: f32 = REACH as f32;
/// Metres over which grass fades in from a painted area's edge, and out beyond it.
pub const FADE_IN: f32 = 1.5;
pub const FADE_OUT: f32 = 2.5;

/// A map's grass, as the renderer draws it.
#[derive(Debug, Clone, PartialEq)]
pub struct GrassDesc {
    /// Per cell, `span²` (row index z): 0 none, n the kind `kinds[n - 1]` growing there
    /// (painted, or the nearest painted kind where grass fades out), and [`FLAT`] where
    /// the ground is flat at the cell's highest corner.
    pub cells: Vec<u8>,
    /// The grass's share per vertex, `(span + 1)²`, 0–255: how densely and tall it grows
    /// ([`fade`] makes it from the painted cells; a ground layer's own fading weight may
    /// stand in for it).
    pub weight: Vec<u8>,
    /// The ground the grass stands on per vertex, `(span + 1)²`: the heights before the
    /// walls sink behind them (D125).
    pub heights: Vec<f32>,
    pub kinds: Vec<GrassKind>,
}

impl GrassDesc {
    pub fn validate(&self, terrain: &TerrainDesc) -> Result<(), String> {
        let span = terrain.span as usize;
        let vertices = (span + 1).pow(2);
        if self.cells.len() != span * span
            || self.heights.len() != vertices
            || self.weight.len() != vertices
        {
            return Err("grass grids have the wrong size".into());
        }
        if self.kinds.is_empty() || self.kinds.len() > GRASS_MAX_KINDS {
            return Err(format!("grass needs 1–{GRASS_MAX_KINDS} kinds"));
        }
        if let Some(c) = self
            .cells
            .iter()
            .find(|&&c| usize::from(c & KIND_MASK) > self.kinds.len())
        {
            return Err(format!(
                "grass cell of kind {} the biome lacks",
                c & KIND_MASK
            ));
        }
        Ok(())
    }
}

/// Distance in cells to the nearest place where `seed` holds, over a `side`² grid
/// (two-pass chamfer).
fn chamfer(side: usize, seed: impl Fn(usize) -> bool) -> Vec<f32> {
    let far = 1e6f32;
    let mut d: Vec<f32> = (0..side * side)
        .map(|i| if seed(i) { 0.0 } else { far })
        .collect();
    let (a, b) = (1.0f32, std::f32::consts::SQRT_2);
    let mut pass = |order: &mut dyn Iterator<Item = usize>, sign: isize| {
        for i in order {
            let (x, z) = ((i % side) as isize, (i / side) as isize);
            let mut v = d[i];
            for (dx, dz, w) in [(-1, 0, a), (0, -1, a), (-1, -1, b), (1, -1, b)] {
                let (nx, nz) = (x + dx * sign, z + dz * sign);
                if nx >= 0 && nz >= 0 && (nx as usize) < side && (nz as usize) < side {
                    v = v.min(d[nz as usize * side + nx as usize] + w);
                }
            }
            d[i] = v;
        }
    };
    pass(&mut (0..side * side), 1);
    pass(&mut (0..side * side).rev(), -1);
    d
}

/// The grass's share per vertex from the cells a map paints (`painted`, `span²`, the
/// kind or 0), and the kind every cell within the fade grows: full inside, fading over
/// [`FADE_IN`] metres in from the painted area's edge and [`FADE_OUT`] metres out
/// (smoothly), the cells beyond the edge taking the nearest painted cell's kind. Where
/// grass meets an `end` (a drop or water: cells grass cannot spread into) it stays full
/// to the edge and spreads no further.
pub fn fade(painted: &[u8], ends: &[bool], span: usize) -> (Vec<u8>, Vec<u8>) {
    let side = span + 1;
    let at = |x: usize, z: usize| z.min(span - 1) * span + x.min(span - 1);
    let around = |i: usize| {
        let (x, z) = (i % side, i / side);
        let (x0, z0) = (x.saturating_sub(1), z.saturating_sub(1));
        [(x0, z0), (x, z0), (x0, z), (x, z)].map(|(x, z)| at(x, z))
    };
    // The edge runs through vertices touching both painted and bare cells (not ends).
    let outside = chamfer(side, |i| around(i).iter().any(|&c| painted[c] != 0));
    let inside = chamfer(side, |i| {
        around(i).iter().any(|&c| painted[c] == 0 && !ends[c])
    });
    let weight = (0..side * side)
        .map(|i| {
            let signed = if outside[i] > 0.0 {
                -outside[i]
            } else {
                inside[i]
            };
            let t = ((signed + FADE_OUT) / (FADE_IN + FADE_OUT)).clamp(0.0, 1.0);
            (t * t * (3.0 - 2.0 * t) * 255.0).round() as u8
        })
        .collect();
    // Bare cells within the fade take the nearest painted kind (breadth first).
    let reach = FADE_OUT.ceil() as usize + 1;
    let mut kinds = painted.to_vec();
    let mut front: Vec<usize> = (0..span * span).filter(|&i| painted[i] != 0).collect();
    for _ in 0..reach {
        let mut next = Vec::new();
        for &i in &front {
            let (x, z) = ((i % span) as isize, (i / span) as isize);
            for (dx, dz) in [
                (1, 0),
                (-1, 0),
                (0, 1),
                (0, -1),
                (1, 1),
                (-1, -1),
                (1, -1),
                (-1, 1),
            ] {
                let (nx, nz) = (x + dx, z + dz);
                if nx < 0 || nz < 0 || nx as usize >= span || nz as usize >= span {
                    continue;
                }
                let j = nz as usize * span + nx as usize;
                if kinds[j] == 0 && !ends[j] {
                    kinds[j] = kinds[i];
                    next.push(j);
                }
            }
        }
        front = next;
    }
    (kinds, weight)
}

/// Blade area over ground area (density × mean height × width × ½) at which a sward hides
/// the ground under it entirely.
const UNDER_COVER: f32 = 3.0;
/// The ground under a sward is its blades' own colour, this much darker (their shade).
const UNDER_SHADE: f32 = 0.9;

/// The ground under the grass per vertex (`(span + 1)²` each; terrain.wgsl reads them as
/// four mask slices): its colour (red, green, blue, sqrt-encoded: the colour of the blades
/// growing round it, in their shade) and how much of it shows (the grass's share times how
/// closed its kinds' sward is), so a sward reads as one carpet with its ground.
pub fn under(desc: &GrassDesc, span: usize) -> [Vec<u8>; 4] {
    let side = span + 1;
    let at = |x: usize, z: usize| z.min(span - 1) * span + x.min(span - 1);
    let kinds: Vec<(Vec3, f32)> = desc
        .kinds
        .iter()
        .map(|k| {
            let area = k.density * (k.height[0] + k.height[1]) * 0.5 * k.width * 0.5;
            (
                k.color.linear() * UNDER_SHADE,
                (area / UNDER_COVER).min(1.0),
            )
        })
        .collect();
    let mut out: [Vec<u8>; 4] = std::array::from_fn(|_| vec![0u8; side * side]);
    // One vertex index addresses the weights and all four outputs.
    #[allow(clippy::needless_range_loop)]
    for i in 0..side * side {
        let (x, z) = (i % side, i / side);
        let (x0, z0) = (x.saturating_sub(1), z.saturating_sub(1));
        let (mut color, mut cover, mut n) = (Vec3::ZERO, 0.0f32, 0.0f32);
        for c in [(x0, z0), (x, z0), (x0, z), (x, z)].map(|(x, z)| at(x, z)) {
            let kind = usize::from(desc.cells[c] & KIND_MASK);
            if kind == 0 {
                continue;
            }
            let (c, k) = kinds[kind - 1];
            color += c * k;
            cover += k;
            n += 1.0;
        }
        if cover <= 0.0 {
            continue;
        }
        let color = (color / cover).max(Vec3::ZERO);
        let share = f32::from(desc.weight[i]) / 255.0 * cover / n;
        let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        out[0][i] = byte(color.x.sqrt());
        out[1][i] = byte(color.y.sqrt());
        out[2][i] = byte(color.z.sqrt());
        out[3][i] = byte(share);
    }
    out
}

/// One kind as the shaders read it (grass_cull.wgsl `Kind`).
#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct KindRecord {
    size: [f32; 4],
    color: [f32; 4],
    tip: [f32; 4],
    motion: [f32; 4],
    extra: [u32; 4],
}

impl KindRecord {
    fn of(k: &GrassKind) -> Self {
        let color = k.color.linear();
        let tip = k.tip.linear();
        Self {
            size: [k.height[0], k.height[1], k.width, k.density],
            color: [color.x, color.y, color.z, k.root],
            tip: [tip.x, tip.y, tip.z, k.variation],
            motion: [k.lean, k.wind, k.clump, k.mix.map_or(0.0, |m| m.share)],
            extra: [k.mix.map_or(0, |m| u32::from(m.kind)), 0, 0, 0],
        }
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct Params {
    planes: [[f32; 4]; 6],
    eye: [f32; 4],
    lod: [f32; 4],
    grid: [f32; 4],
    counts: [u32; 4],
}

/// A patch that holds grass: its place and bounds.
#[derive(Debug, Clone, Copy)]
struct Patch {
    packed: u32,
    min: Vec3,
    max: Vec3,
}

/// The patches holding grass, cut from `desc` (CPU side, tested).
fn patches(desc: &GrassDesc, span: u32, origin: f32) -> Vec<Patch> {
    let side = span.div_ceil(PATCH);
    let vertices = span as usize + 1;
    let tallest = desc
        .kinds
        .iter()
        .map(|k| k.height[1])
        .fold(0.0f32, f32::max);
    let mut out = Vec::new();
    for pz in 0..side {
        for px in 0..side {
            // Cells within reach of the patch (blades read their kind a little away).
            let (x0, z0) = (
                (px * PATCH).saturating_sub(REACH),
                (pz * PATCH).saturating_sub(REACH),
            );
            let (x1, z1) = (
                ((px + 1) * PATCH + REACH).min(span),
                ((pz + 1) * PATCH + REACH).min(span),
            );
            let any = (z0..z1)
                .any(|z| (x0..x1).any(|x| desc.cells[(z * span + x) as usize] & KIND_MASK != 0));
            if !any {
                continue;
            }
            let (mut lo, mut hi) = (f32::MAX, f32::MIN);
            for z in z0..=z1.min(span) {
                for x in x0..=x1.min(span) {
                    let h = desc.heights[z as usize * vertices + x as usize];
                    lo = lo.min(h);
                    hi = hi.max(h);
                }
            }
            let corner = |c: u32| origin + c as f32;
            out.push(Patch {
                packed: px | pz << 16,
                min: Vec3::new(
                    corner(px * PATCH) - PATCH_MARGIN,
                    lo,
                    corner(pz * PATCH) - PATCH_MARGIN,
                ),
                max: Vec3::new(
                    corner((px + 1) * PATCH) + PATCH_MARGIN,
                    hi + tallest + PATCH_MARGIN,
                    corner((pz + 1) * PATCH) + PATCH_MARGIN,
                ),
            });
        }
    }
    out
}

/// Distance from `p` to the box.
fn box_distance(p: Vec3, min: Vec3, max: Vec3) -> f32 {
    (p.clamp(min, max) - p).length()
}

/// The grass's GPU side.
pub struct GrassGpu {
    patches: Vec<Patch>,
    origin: f32,
    span: u32,
    kinds: u32,
    params: wgpu::Buffer,
    patch_buffer: wgpu::Buffer,
    args: wgpu::Buffer,
    place_group: wgpu::BindGroup,
    draw_group: wgpu::BindGroup,
    place: wgpu::ComputePipeline,
    place_ordered: wgpu::ComputePipeline,
    finish: wgpu::ComputePipeline,
    draw: wgpu::RenderPipeline,
    // Scratch, reused every frame.
    visible: Vec<u32>,
    /// Patches in view the latest frame.
    pub shown: u32,
    /// Bytes of GPU memory.
    pub bytes: u64,
}

/// The ground's albedo from above, baked once for the roots' colour.
pub struct GroundBake {
    pub texture: wgpu::Texture,
    pub size: u32,
}

impl GroundBake {
    /// The texture the terrain draws its albedo into (`terrain.wgsl` `fs_bake`).
    pub fn target(device: &wgpu::Device, span: u32) -> Self {
        let size = (span * GROUND_TEXELS).clamp(1, GROUND_MAX_SIZE);
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("grass ground colour"),
            size: wgpu::Extent3d {
                width: size,
                height: size,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        Self { texture, size }
    }
}

impl GrassGpu {
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        desc: &GrassDesc,
        terrain: &TerrainDesc,
        ground: &GroundBake,
        frame_layout: &wgpu::BindGroupLayout,
    ) -> anyhow::Result<Self> {
        let _span = tracing::info_span!("grass_upload").entered();
        desc.validate(terrain).map_err(anyhow::Error::msg)?;
        let span = terrain.span;
        let vertices = span + 1;
        let patches = patches(desc, span, terrain.origin);
        let texture = |label: &str, format, side: u32, data: &[u8]| {
            device.create_texture_with_data(
                queue,
                &wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d {
                        width: side,
                        height: side,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                },
                wgpu::util::TextureDataOrder::LayerMajor,
                data,
            )
        };
        let cells = texture(
            "grass cells",
            wgpu::TextureFormat::R8Uint,
            span,
            &desc.cells,
        );
        let heights = texture(
            "grass ground",
            wgpu::TextureFormat::R32Float,
            vertices,
            bytemuck::cast_slice(&desc.heights),
        );
        let weight = texture(
            "grass share",
            wgpu::TextureFormat::R8Unorm,
            vertices,
            &desc.weight,
        );
        let mut kinds = [KindRecord::zeroed(); GRASS_MAX_KINDS];
        for (record, kind) in kinds.iter_mut().zip(&desc.kinds) {
            *record = KindRecord::of(kind);
        }
        let kinds_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("grass kinds"),
            contents: bytemuck::cast_slice(&kinds),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let params = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("grass params"),
            size: std::mem::size_of::<Params>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let patch_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("grass patches"),
            size: (patches.len().max(1) * 4) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let blade_bytes = u64::from(CAPACITY) * 32;
        let blades = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("grass blades"),
            size: blade_bytes,
            usage: wgpu::BufferUsages::STORAGE,
            mapped_at_creation: false,
        });
        let args = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("grass draw"),
            size: 32,
            usage: wgpu::BufferUsages::STORAGE
                | wgpu::BufferUsages::INDIRECT
                | wgpu::BufferUsages::COPY_DST
                | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("grass ground"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let bytes = blade_bytes
            + u64::from(span * span)
            + u64::from(vertices * vertices) * 5
            + u64::from(ground.size * ground.size) * 4
            + (patches.len() * 4) as u64;

        let compute = wgpu::ShaderStages::COMPUTE;
        let uniform = |binding, visibility| wgpu::BindGroupLayoutEntry {
            binding,
            visibility,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let storage = |binding, visibility, read_only| wgpu::BindGroupLayoutEntry {
            binding,
            visibility,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Storage { read_only },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let tex = |binding, sample_type| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: compute,
            ty: wgpu::BindingType::Texture {
                sample_type,
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let place_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("grass place"),
            entries: &[
                uniform(0, compute),
                uniform(1, compute),
                tex(2, wgpu::TextureSampleType::Uint),
                tex(3, wgpu::TextureSampleType::Float { filterable: false }),
                tex(4, wgpu::TextureSampleType::Float { filterable: true }),
                wgpu::BindGroupLayoutEntry {
                    binding: 5,
                    visibility: compute,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                storage(6, compute, true),
                storage(7, compute, false),
                storage(8, compute, false),
                tex(9, wgpu::TextureSampleType::Float { filterable: true }),
            ],
        });
        let view = |t: &wgpu::Texture| t.create_view(&wgpu::TextureViewDescriptor::default());
        let (cells_view, heights_view, ground_view, weight_view) = (
            view(&cells),
            view(&heights),
            view(&ground.texture),
            view(&weight),
        );
        let entry = |binding, resource| wgpu::BindGroupEntry { binding, resource };
        let place_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("grass place"),
            layout: &place_layout,
            entries: &[
                entry(0, params.as_entire_binding()),
                entry(1, kinds_buffer.as_entire_binding()),
                entry(2, wgpu::BindingResource::TextureView(&cells_view)),
                entry(3, wgpu::BindingResource::TextureView(&heights_view)),
                entry(4, wgpu::BindingResource::TextureView(&ground_view)),
                entry(5, wgpu::BindingResource::Sampler(&sampler)),
                entry(6, patch_buffer.as_entire_binding()),
                entry(7, blades.as_entire_binding()),
                entry(8, args.as_entire_binding()),
                entry(9, wgpu::BindingResource::TextureView(&weight_view)),
            ],
        });
        let place_module = crate::shader::module(
            device,
            "grass place",
            &[],
            include_str!("../../shaders/grass_cull.wgsl"),
        );
        let place_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("grass place"),
                bind_group_layouts: &[Some(&place_layout)],
                immediate_size: 0,
            });
        let compute_pipeline = |entry| {
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(entry),
                layout: Some(&place_pipeline_layout),
                module: &place_module,
                entry_point: Some(entry),
                compilation_options: Default::default(),
                cache: None,
            })
        };
        let (place, place_ordered, finish) = (
            compute_pipeline("place"),
            compute_pipeline("place_ordered"),
            compute_pipeline("finish"),
        );

        let vertex = wgpu::ShaderStages::VERTEX;
        let draw_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("grass draw"),
            entries: &[storage(0, vertex, true), uniform(1, vertex)],
        });
        let draw_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("grass draw"),
            layout: &draw_layout,
            entries: &[
                entry(0, blades.as_entire_binding()),
                entry(1, kinds_buffer.as_entire_binding()),
            ],
        });
        let draw_module = crate::shader::module(
            device,
            "grass",
            crate::shader::LIT,
            include_str!("../../shaders/grass.wgsl"),
        );
        let draw_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("grass"),
            bind_group_layouts: &[Some(frame_layout), Some(&draw_layout)],
            immediate_size: 0,
        });
        let draw = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("grass"),
            layout: Some(&draw_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &draw_module,
                entry_point: Some("vs_blade"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(crate::targets::scene_depth(true)),
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &draw_module,
                entry_point: Some("fs_blade"),
                compilation_options: Default::default(),
                targets: &crate::targets::forward_targets(None, true),
            }),
            multiview_mask: None,
            cache: None,
        });
        Ok(Self {
            patches,
            origin: terrain.origin,
            span,
            kinds: desc.kinds.len() as u32,
            params,
            patch_buffer,
            args,
            place_group,
            draw_group,
            place,
            place_ordered,
            finish,
            draw,
            visible: Vec::new(),
            shown: 0,
            bytes,
        })
    }

    /// Lists the patches in view and what the placing reads this frame.
    pub fn prepare(
        &mut self,
        queue: &impl crate::upload::Writes,
        camera: &CameraView,
        screen_height: f32,
        density: f32,
    ) {
        let _span = tracing::trace_span!("grass_prepare").entered();
        let planes = camera.frustum();
        // Pixels a metre spans at one metre's distance; full density down to `near`, none
        // beyond `far`, and never far past the focus (the view's play).
        let pixels = screen_height / (2.0 * (camera.fov_y * 0.5).tan());
        let focus = (camera.target - camera.eye).length();
        let near = (pixels / FULL_PIXELS_PER_METRE).min(focus * FOCUS_REACH[0]);
        let far = (pixels / NO_PIXELS_PER_METRE)
            .min(focus * FOCUS_REACH[1])
            .max(near + 1.0);
        self.visible.clear();
        if density > 0.0 {
            self.visible.extend(
                self.patches
                    .iter()
                    .filter(|p| {
                        box_distance(camera.eye, p.min, p.max) < far
                            && box_visible(&planes, p.min, p.max)
                    })
                    .map(|p| p.packed),
            );
        }
        self.shown = self.visible.len() as u32;
        if self.visible.is_empty() {
            return;
        }
        queue.write_buffer(&self.patch_buffer, 0, bytemuck::cast_slice(&self.visible));
        let params = Params {
            planes: planes.map(|p: Vec4| p.to_array()),
            eye: [camera.eye.x, camera.eye.y, camera.eye.z, CAPACITY as f32],
            lod: [near, far, pixels, density.min(1.0)],
            grid: [self.origin, self.span as f32, self.kinds as f32, 0.0],
            counts: [self.shown, 0, 0, 0],
        };
        queue.write_buffer(&self.params, 0, bytemuck::bytes_of(&params));
        queue.write_buffer(
            &self.args,
            0,
            bytemuck::cast_slice(&[BLADE_VERTICES, 0, 0, 0, 0, 0, 0, 0u32]),
        );
    }

    /// Places this frame's blades (in the culling's compute pass); `ordered` lays them in
    /// the same order on every run (one workgroup, slower) where the default's varies.
    pub fn place(&self, pass: &mut wgpu::ComputePass<'_>, ordered: bool) {
        if self.shown == 0 {
            return;
        }
        pass.set_bind_group(0, &self.place_group, &[]);
        if ordered {
            pass.set_pipeline(&self.place_ordered);
            pass.dispatch_workgroups(1, 1, 1);
        } else {
            pass.set_pipeline(&self.place);
            pass.dispatch_workgroups(self.shown, 1, 1);
        }
        pass.set_pipeline(&self.finish);
        pass.dispatch_workgroups(1, 1, 1);
    }

    /// Draws them (forward pass).
    pub fn draw(&self, pass: &mut wgpu::RenderPass<'_>, frame: &wgpu::BindGroup) -> u32 {
        if self.shown == 0 {
            return 0;
        }
        pass.set_pipeline(&self.draw);
        pass.set_bind_group(0, frame, &[]);
        pass.set_bind_group(1, &self.draw_group, &[]);
        pass.draw_indirect(&self.args, 0);
        1
    }

    /// Blades the latest frame drew, read back from the draw's arguments (shots and
    /// benchmarks; waits for the GPU).
    pub fn read_blades(&self, device: &wgpu::Device, queue: &wgpu::Queue) -> u32 {
        if self.shown == 0 {
            return 0;
        }
        let readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("grass draw readback"),
            size: 16,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&Default::default());
        encoder.copy_buffer_to_buffer(&self.args, 0, &readback, 0, 16);
        queue.submit([encoder.finish()]);
        readback.map_async(wgpu::MapMode::Read, .., |_| {});
        if device.poll(wgpu::PollType::wait_indefinitely()).is_err() {
            return 0;
        }
        let Ok(view) = readback.get_mapped_range(..) else {
            return 0;
        };
        bytemuck::cast_slice::<u8, u32>(&view)[1]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kind() -> GrassKind {
        GrassKind {
            name: "Short".into(),
            height: [0.2, 0.4],
            width: 0.03,
            density: 40.0,
            color: canopy_content::look::Hex([60, 80, 30]),
            tip: canopy_content::look::Hex([120, 130, 60]),
            root: 0.3,
            variation: 0.1,
            lean: 0.3,
            wind: 0.5,
            clump: 0.0,
            mix: None,
        }
    }

    #[test]
    fn only_patches_near_painted_cells_hold_grass() {
        let span = 32u32;
        let mut cells = vec![0u8; (span * span) as usize];
        // One painted cell at (8, 3): the patch holding it and its western neighbour,
        // whose blades may read it.
        cells[(3 * span + 8) as usize] = 1;
        let desc = GrassDesc {
            cells,
            weight: vec![255; ((span + 1) * (span + 1)) as usize],
            heights: vec![2.0; ((span + 1) * (span + 1)) as usize],
            kinds: vec![kind()],
        };
        let found = patches(&desc, span, -8.0);
        assert_eq!(
            found.iter().map(|p| p.packed).collect::<Vec<_>>(),
            vec![0, 1]
        );
        assert!(
            found[1].min.y <= 2.0 && found[1].max.y >= 2.4,
            "bounds reach the blades' tips"
        );
    }

    #[test]
    fn a_closed_sward_hides_its_ground_and_a_sparse_one_shows_it() {
        // Left half a sparse kind, right half a dense one, a bare row at the top.
        let span = 8usize;
        let sparse = kind();
        let dense = GrassKind {
            density: 160.0,
            height: [1.0, 1.4],
            width: 0.08,
            ..kind()
        };
        let cells: Vec<u8> = (0..span * span)
            .map(|i| match (i % span, i / span) {
                (_, 0) => 0,
                (x, _) if x < 4 => 1,
                _ => 2,
            })
            .collect();
        let side = span + 1;
        let desc = GrassDesc {
            cells,
            weight: vec![255; side * side],
            heights: vec![0.0; side * side],
            kinds: vec![sparse, dense],
        };
        let [r, _, _, share] = under(&desc, span);
        assert_eq!(share[0], 0, "bare ground keeps its own colour");
        let (left, right) = (share[4 * side + 1], share[4 * side + 7]);
        assert_eq!(right, 255);
        assert!(
            left > 0 && left < 64,
            "a sparse sward shows its ground: {left}"
        );
        // The colour is the blades' own, darker.
        let red = (f32::from(r[4 * side + 7]) / 255.0).powi(2);
        let own = kind().color.linear().x;
        assert!(red > own * 0.5 && red < own, "{red} against {own}");
    }

    #[test]
    fn grass_fades_over_metres_round_what_is_painted() {
        // A 10-cell square of kind 2 in a 40-cell span.
        let span = 40;
        let mut painted = vec![0u8; span * span];
        for z in 15..25 {
            for x in 15..25 {
                painted[z * span + x] = 2;
            }
        }
        let (kinds, weight) = fade(&painted, &vec![false; span * span], span);
        let side = span + 1;
        let w = |x: usize, z: usize| weight[z * side + x];
        assert_eq!(w(20, 20), 255, "full inside");
        assert_eq!(w(5, 5), 0, "none far out");
        // Along a row through the middle: rising steadily across the edge (x = 15).
        let row: Vec<u8> = (10..20).map(|x| w(x, 20)).collect();
        assert!(row.windows(2).all(|p| p[0] <= p[1]), "{row:?}");
        assert!(
            w(13, 20) > 0 && w(15, 20) < 255,
            "the edge is a slope, not a step"
        );
        // Cells just outside grow the painted kind; far ones nothing.
        assert_eq!(kinds[20 * span + 13], 2);
        assert_eq!(kinds[20 * span + 5], 0);
    }

    #[test]
    fn grass_stays_full_to_a_drop() {
        // Painted x < 20; the cells from x = 20 on are a drop.
        let span = 40;
        let painted: Vec<u8> = (0..span * span).map(|i| u8::from(i % span < 20)).collect();
        let ends: Vec<bool> = (0..span * span).map(|i| i % span >= 20).collect();
        let (kinds, weight) = fade(&painted, &ends, span);
        assert_eq!(weight[20 * (span + 1) + 20], 255, "full at the rim");
        assert_eq!(kinds[20 * span + 21], 0, "nothing below it");
    }
}
