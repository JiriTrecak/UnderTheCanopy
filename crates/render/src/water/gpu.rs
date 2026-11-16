//! Water on the GPU: the surface (chunked index lists over the terrain's vertex grid,
//! vertex-pulled from level and depth textures), the ripple field and the caustics.

use super::{
    WAVES_SIZE, WaterDecal, WaterDesc, WaterMesh, f16_bits, hash_lattice,
    ripples::{self, RingInstance, Ripples},
    vertex_fields, wave_slopes,
};
use crate::{
    camera::CameraView,
    device::GpuFeatures,
    targets,
    terrain::{CHUNK, TerrainDesc, box_visible},
    texture,
};
use anyhow::{Context, Result};
use bytemuck::{Pod, Zeroable};
use glam::Vec3;
use wgpu::util::DeviceExt;

/// Texels per side of the caustics texture (old: 256).
pub const CAUSTICS_SIZE: u32 = 256;
/// Formats of the generated fields.
pub const RIPPLE_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
/// The caustics' sharp lines, and their glow half blurred.
pub const CAUSTICS_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::R16Float;
/// What the water reads: r the sharp lines, g their glow.
pub const CAUSTICS_GLOW_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rg16Float;

/// The old woodland reflection cube in the pack: an entry of RGBA8 sRGB faces (+X, −X,
/// +Y, −Y, +Z, −Z) for every level, largest first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReflectionCube {
    pub entry: String,
    pub size: u32,
    pub levels: u32,
}

/// Pack textures the water samples. Absent ones fall back to neutral values.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WaterTextures {
    pub reflection: Option<ReflectionCube>,
    /// The caustics source image (RGB channels used as distortion and light).
    pub caustics: Option<String>,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct WaterInfo {
    grid: [f32; 4],
    ripples: [f32; 4],
    mirrored: [[f32; 4]; 4],
    mirror: [f32; 4],
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct FieldUniform {
    bounds: [f32; 4],
}

/// Counts of the last prepared frame.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WaterStats {
    pub cells: u32,
    pub draws: u32,
    pub rings: u32,
}

/// One piece lying on the surface (D164), as the decal shader reads it.
#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct DecalInstance {
    /// x, 0, z, yaw.
    place: [f32; 4],
    /// Metres across, its sway's phase, 0, 0.
    size: [f32; 4],
}

/// The pieces of one image: its group and their instances.
struct DecalBatch {
    group: wgpu::BindGroup,
    instances: std::ops::Range<u32>,
}

/// The pieces lying on the surface, drawn over it (D164).
struct Decals {
    pipeline: wgpu::RenderPipeline,
    batches: Vec<DecalBatch>,
}

/// Unreal's Single Layer Water on the GPU (`water.wgsl fs_unreal`, group 3): its values,
/// its ripples, and what lies behind the water (`set_behind`).
struct UnrealGpu {
    pipeline: wgpu::RenderPipeline,
    base: wgpu::BindGroup,
    layout: wgpu::BindGroupLayout,
    uniform: wgpu::Buffer,
    ripples: wgpu::TextureView,
    sampler: wgpu::Sampler,
    group: Option<wgpu::BindGroup>,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct UnrealWaterUniform {
    absorption: [f32; 4],
    scattering: [f32; 4],
    refraction: [f32; 4],
    surface: [f32; 4],
    ripples: [f32; 4],
    strength: [f32; 4],
}

pub struct WaterGpu {
    unreal: Option<UnrealGpu>,
    mesh: WaterMesh,
    decals: Option<Decals>,
    origin: f32,
    index_buffer: wgpu::Buffer,
    pipeline: wgpu::RenderPipeline,
    group: wgpu::BindGroup,
    info: wgpu::Buffer,
    draws: Vec<(u32, u32)>,
    ripple_view: wgpu::TextureView,
    ripple_pipeline: wgpu::RenderPipeline,
    ripple_group: wgpu::BindGroup,
    ripple_buffer: wgpu::Buffer,
    ripple_uniform: wgpu::Buffer,
    rings: Vec<RingInstance>,
    /// The field holds rings from an earlier frame and must be cleared.
    ripples_dirty: bool,
    caustics_view: wgpu::TextureView,
    caustics_pipeline: wgpu::RenderPipeline,
    caustics_group: wgpu::BindGroup,
    caustics_uniform: wgpu::Buffer,
    /// The glow round the caustics' lines: blurred across into `caustics_across`, then
    /// down into `caustics_glow`, which the water reads.
    caustics_across: wgpu::TextureView,
    caustics_glow: wgpu::TextureView,
    blur_across: (wgpu::RenderPipeline, wgpu::BindGroup),
    blur_down: (wgpu::RenderPipeline, wgpu::BindGroup),
    /// Bytes of GPU memory.
    pub bytes: u64,
    pub stats: WaterStats,
}

fn texture_2d(
    device: &wgpu::Device,
    label: &str,
    format: wgpu::TextureFormat,
    size: [u32; 2],
    usage: wgpu::TextureUsages,
) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width: size[0],
            height: size[1],
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage,
        view_formats: &[],
    })
}

fn write_2d(queue: &wgpu::Queue, texture: &wgpu::Texture, bytes: &[u8], row: u32, size: [u32; 2]) {
    queue.write_texture(
        texture.as_image_copy(),
        bytes,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(row),
            rows_per_image: None,
        },
        wgpu::Extent3d {
            width: size[0],
            height: size[1],
            depth_or_array_layers: 1,
        },
    );
}

fn entry(
    binding: u32,
    visibility: wgpu::ShaderStages,
    ty: wgpu::BindingType,
) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility,
        ty,
        count: None,
    }
}

fn tex(
    sample_type: wgpu::TextureSampleType,
    view_dimension: wgpu::TextureViewDimension,
) -> wgpu::BindingType {
    wgpu::BindingType::Texture {
        sample_type,
        view_dimension,
        multisampled: false,
    }
}

const FILTERABLE: wgpu::TextureSampleType = wgpu::TextureSampleType::Float { filterable: true };
const UNFILTERED: wgpu::TextureSampleType = wgpu::TextureSampleType::Float { filterable: false };
const D2: wgpu::TextureViewDimension = wgpu::TextureViewDimension::D2;

fn uniform() -> wgpu::BindingType {
    wgpu::BindingType::Buffer {
        ty: wgpu::BufferBindingType::Uniform,
        has_dynamic_offset: false,
        min_binding_size: None,
    }
}

fn storage() -> wgpu::BindingType {
    wgpu::BindingType::Buffer {
        ty: wgpu::BufferBindingType::Storage { read_only: true },
        has_dynamic_offset: false,
        min_binding_size: None,
    }
}

/// The reflection cube from the pack, or a neutral grey sky.
fn reflection_cube(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    pack: &canopy_assets::Pack,
    cube: Option<&ReflectionCube>,
) -> Result<(wgpu::TextureView, u64)> {
    let (size, levels, bytes) = match cube {
        Some(c) => {
            let data = pack
                .get(&c.entry)
                .and_then(|b| b.bytes().map(<[u8]>::to_vec))
                .with_context(|| c.entry.clone())?;
            let expected: u64 = (0..c.levels)
                .map(|l| 6 * u64::from((c.size >> l).max(1)).pow(2) * 4)
                .sum();
            if data.len() as u64 != expected {
                anyhow::bail!(
                    "{}: {} bytes, a {}² cube with {} levels has {expected}",
                    c.entry,
                    data.len(),
                    c.size,
                    c.levels
                );
            }
            (c.size, c.levels, data)
        }
        None => (1, 1, [140u8, 150, 150, 255].repeat(6)),
    };
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("water reflection"),
        size: wgpu::Extent3d {
            width: size,
            height: size,
            depth_or_array_layers: 6,
        },
        mip_level_count: levels,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8UnormSrgb,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let mut offset = 0usize;
    for level in 0..levels {
        let s = (size >> level).max(1);
        let face = (s * s * 4) as usize;
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: level,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &bytes[offset..offset + face * 6],
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(s * 4),
                rows_per_image: Some(s),
            },
            wgpu::Extent3d {
                width: s,
                height: s,
                depth_or_array_layers: 6,
            },
        );
        offset += face * 6;
    }
    let view = texture.create_view(&wgpu::TextureViewDescriptor {
        dimension: Some(wgpu::TextureViewDimension::Cube),
        ..Default::default()
    });
    Ok((view, bytes.len() as u64))
}

impl WaterGpu {
    /// Uploads the water of `terrain`; `None` when nothing is wet. `profiles` is the
    /// profile table the frame's group holds too ([`crate::shade::ShadeGpu`]).
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        features: GpuFeatures,
        pack: &canopy_assets::Pack,
        terrain: &TerrainDesc,
        water: &WaterDesc,
        textures: &WaterTextures,
        frame_layout: &wgpu::BindGroupLayout,
        profiles: &wgpu::Buffer,
        mirror_layout: &wgpu::BindGroupLayout,
    ) -> Result<Option<Self>> {
        let _span = tracing::info_span!("water_upload").entered();
        water.validate(terrain).map_err(anyhow::Error::msg)?;
        // The surface lies on the water's plane, reaching in under banks and walls (the
        // medium's levels), never down to a dry vertex's own water height.
        let medium = super::medium::WaterMedium::new(terrain, water);
        let (levels, depths) = vertex_fields(terrain, medium.as_ref());
        let mesh = WaterMesh::build_on(terrain, &levels);
        if mesh.indices.is_empty() {
            return Ok(None);
        }
        let mut bytes = 0u64;
        let usage = wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST;
        let n = terrain.vertices();
        let span = terrain.span;
        let level_texture = texture_2d(
            device,
            "water levels",
            wgpu::TextureFormat::R32Float,
            [n, n],
            usage,
        );
        write_2d(
            queue,
            &level_texture,
            bytemuck::cast_slice(&levels),
            n * 4,
            [n, n],
        );
        // Depth, the distance to the nearest bank and its height, together.
        let banks = match medium {
            Some(m) => m.banks,
            None => super::medium::banks(terrain),
        };
        let depth_bits: Vec<u16> = depths
            .iter()
            .zip(&banks)
            .flat_map(|(&d, b)| [f16_bits(d), f16_bits(b[0]), f16_bits(b[1]), 0])
            .collect();
        // Rows of 8-byte texels must be a multiple of 256 bytes for buffer copies, not for
        // `write_texture`, so the grid uploads as is.
        let depth_texture = texture_2d(
            device,
            "water depth",
            wgpu::TextureFormat::Rgba16Float,
            [n, n],
            usage,
        );
        write_2d(
            queue,
            &depth_texture,
            bytemuck::cast_slice(&depth_bits),
            n * 8,
            [n, n],
        );
        let flow_texture = texture_2d(
            device,
            "water flow",
            wgpu::TextureFormat::Rgba8Unorm,
            [span, span],
            usage,
        );
        write_2d(
            queue,
            &flow_texture,
            bytemuck::cast_slice(&water.flow),
            span * 4,
            [span, span],
        );
        let hash_texture = texture_2d(
            device,
            "water hash",
            wgpu::TextureFormat::Rg8Unorm,
            [256, 256],
            usage,
        );
        write_2d(queue, &hash_texture, &hash_lattice(), 512, [256, 256]);
        bytes += u64::from(n * n) * 12 + u64::from(span * span) * 4 + 256 * 256 * 2;
        // The small waves' slopes, every mip.
        let waves = wave_slopes();
        let wave_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("water waves"),
            size: wgpu::Extent3d {
                width: WAVES_SIZE,
                height: WAVES_SIZE,
                depth_or_array_layers: 1,
            },
            mip_level_count: waves.len() as u32,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rg8Snorm,
            usage,
            view_formats: &[],
        });
        for (level, texels) in waves.iter().enumerate() {
            let side = (WAVES_SIZE >> level).max(1);
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &wave_texture,
                    mip_level: level as u32,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                bytemuck::cast_slice(texels),
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(side * 2),
                    rows_per_image: Some(side),
                },
                wgpu::Extent3d {
                    width: side,
                    height: side,
                    depth_or_array_layers: 1,
                },
            );
            bytes += u64::from(side * side) * 2;
        }

        let (reflection, cube_bytes) =
            reflection_cube(device, queue, pack, textures.reflection.as_ref())?;
        bytes += cube_bytes;
        let caustics_source = match &textures.caustics {
            Some(name) => {
                let t = pack.texture(name).with_context(|| name.clone())?;
                bytes += t.meta.mips.iter().map(|m| m.len as u64).sum::<u64>();
                texture::upload(device, queue, features, &t)
            }
            None => texture::solid(
                device,
                queue,
                "no caustics",
                wgpu::TextureFormat::Rgba8Unorm,
                [128, 128, 0, 255],
            ),
        };
        let info = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("water info"),
            size: std::mem::size_of::<WaterInfo>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let index_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("water indices"),
            contents: bytemuck::cast_slice(&mesh.indices),
            usage: wgpu::BufferUsages::INDEX,
        });
        bytes += mesh.indices.len() as u64 * 4;

        let clamp_linear = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("water clamp"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        let repeat_linear = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("water repeat"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        // Ripple field and caustics targets.
        let target_usage =
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING;
        let r = ripples::RESOLUTION;
        let ripple_view = texture_2d(device, "ripple field", RIPPLE_FORMAT, [r, r], target_usage)
            .create_view(&Default::default());
        let caustics_view = texture_2d(
            device,
            "caustics",
            CAUSTICS_FORMAT,
            [CAUSTICS_SIZE, CAUSTICS_SIZE],
            target_usage,
        )
        .create_view(&Default::default());
        let caustics_across = texture_2d(
            device,
            "caustics across",
            CAUSTICS_FORMAT,
            [CAUSTICS_SIZE, CAUSTICS_SIZE],
            target_usage,
        )
        .create_view(&Default::default());
        let caustics_glow = texture_2d(
            device,
            "caustics glow",
            CAUSTICS_GLOW_FORMAT,
            [CAUSTICS_SIZE, CAUSTICS_SIZE],
            target_usage,
        )
        .create_view(&Default::default());
        bytes += u64::from(r * r) * 8 + u64::from(CAUSTICS_SIZE * CAUSTICS_SIZE) * 8;

        let frag = wgpu::ShaderStages::FRAGMENT;
        let vf = wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT;
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("water"),
            entries: &[
                entry(0, vf, tex(UNFILTERED, D2)),
                entry(1, vf, tex(FILTERABLE, D2)),
                entry(2, vf, tex(FILTERABLE, D2)),
                entry(3, vf, tex(FILTERABLE, D2)),
                entry(4, frag, tex(FILTERABLE, D2)),
                entry(5, frag, tex(FILTERABLE, D2)),
                entry(6, frag, tex(FILTERABLE, wgpu::TextureViewDimension::Cube)),
                entry(7, vf, storage()),
                entry(8, vf, uniform()),
                entry(
                    9,
                    vf,
                    wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                ),
                entry(10, frag, tex(FILTERABLE, D2)),
            ],
        });
        let view = |t: &wgpu::Texture| t.create_view(&Default::default());
        let views = [
            view(&level_texture),
            view(&depth_texture),
            view(&flow_texture),
            view(&hash_texture),
            view(&wave_texture),
        ];
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("water"),
            layout: &layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&views[0]),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&views[1]),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&views[2]),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(&views[3]),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::TextureView(&caustics_glow),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: wgpu::BindingResource::TextureView(&ripple_view),
                },
                wgpu::BindGroupEntry {
                    binding: 6,
                    resource: wgpu::BindingResource::TextureView(&reflection),
                },
                wgpu::BindGroupEntry {
                    binding: 7,
                    resource: profiles.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 8,
                    resource: info.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 9,
                    resource: wgpu::BindingResource::Sampler(&clamp_linear),
                },
                wgpu::BindGroupEntry {
                    binding: 10,
                    resource: wgpu::BindingResource::TextureView(&views[4]),
                },
            ],
        });
        let module = crate::shader::module(
            device,
            "water",
            crate::shader::LIT,
            include_str!("../../shaders/water.wgsl"),
        );
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("water"),
            bind_group_layouts: &[Some(frame_layout), Some(&layout), Some(mirror_layout)],
            immediate_size: 0,
        });
        let keep_alpha = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::Zero,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Add,
        };
        // The premultiplied surface over what lies under it, already seen through the
        // water (`scene_out`).
        let over = wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: keep_alpha,
        };
        let surface = |entry: &str, blend: wgpu::BlendState, depth: bool| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("water"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vs_main"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: Some(targets::scene_depth(false)),
                multisample: targets::scene_multisample(false),
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(entry),
                    compilation_options: Default::default(),
                    targets: &targets::forward_targets(Some(blend), depth),
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        // The surface writes its depth: post effects see the water, not the bed.
        let pipeline = surface("fs_main", over, true);
        let decals = decals(
            device,
            queue,
            features,
            pack,
            &water.decals,
            &module,
            frame_layout,
            &layout,
            over,
            &mut bytes,
        );

        // Ripples: one instanced additive draw.
        let ripple_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ripples"),
            entries: &[
                entry(0, wgpu::ShaderStages::VERTEX, uniform()),
                entry(1, wgpu::ShaderStages::VERTEX, storage()),
            ],
        });
        let ripple_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("rings"),
            size: (ripples::CAPACITY * std::mem::size_of::<RingInstance>()) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let ripple_uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("ripple field"),
            size: std::mem::size_of::<FieldUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        bytes += ripple_buffer.size();
        let ripple_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("ripples"),
            layout: &ripple_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: ripple_uniform.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: ripple_buffer.as_entire_binding(),
                },
            ],
        });
        let additive = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Add,
        };
        let ripple_pipeline = fullscreen_like(
            device,
            "ripples",
            &[],
            include_str!("../../shaders/ripples.wgsl"),
            &ripple_layout,
            RIPPLE_FORMAT,
            Some(wgpu::BlendState {
                color: additive,
                alpha: additive,
            }),
        );

        // Caustics.
        let caustics_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("caustics"),
            entries: &[
                entry(0, frag, tex(FILTERABLE, D2)),
                entry(
                    1,
                    frag,
                    wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                ),
                entry(2, frag, uniform()),
            ],
        });
        let caustics_uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("caustics"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let caustics_source_view = caustics_source.create_view(&Default::default());
        let caustics_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("caustics"),
            layout: &caustics_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&caustics_source_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&repeat_linear),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: caustics_uniform.as_entire_binding(),
                },
            ],
        });
        let caustics_pipeline = fullscreen_like(
            device,
            "caustics",
            &[crate::shader::Module::Color],
            include_str!("../../shaders/caustics.wgsl"),
            &caustics_layout,
            CAUSTICS_FORMAT,
            None,
        );
        // The caustics' glow: one blur pass per axis.
        let blur_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("caustics blur"),
            entries: &[
                entry(0, frag, tex(FILTERABLE, D2)),
                entry(1, frag, tex(FILTERABLE, D2)),
            ],
        });
        let blur_group = |label: &str, blurred: &wgpu::TextureView| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(label),
                layout: &blur_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(blurred),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&caustics_view),
                    },
                ],
            })
        };
        let blur_source = include_str!("../../shaders/caustics_blur.wgsl");
        let blur_across = (
            fullscreen_entry(
                device,
                "caustics across",
                &[],
                blur_source,
                &blur_layout,
                CAUSTICS_FORMAT,
                "fs_across",
            ),
            blur_group("caustics across", &caustics_view),
        );
        let blur_down = (
            fullscreen_entry(
                device,
                "caustics down",
                &[],
                blur_source,
                &blur_layout,
                CAUSTICS_GLOW_FORMAT,
                "fs_down",
            ),
            blur_group("caustics down", &caustics_across),
        );
        tracing::info!(cells = mesh.cells(), "water");
        // Unreal's Single Layer Water, when the water has its look.
        // Its own slim group 1 (what its vertex stage and fragment read: the water's levels,
        // depths, flow, hash, profiles and info), so the stage stays within WebGPU's 16
        // sampled textures with the scene and depth behind it.
        let unreal = match &water.unreal {
            Some(look) => {
                let base_layout =
                    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                        label: Some("unreal water base"),
                        entries: &[
                            entry(0, vf, tex(UNFILTERED, D2)),
                            entry(1, vf, tex(FILTERABLE, D2)),
                            entry(2, vf, tex(FILTERABLE, D2)),
                            entry(3, vf, tex(FILTERABLE, D2)),
                            entry(7, vf, storage()),
                            entry(8, vf, uniform()),
                            entry(
                                9,
                                vf,
                                wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                            ),
                        ],
                    });
                let t = wgpu::BindingResource::TextureView;
                let base = device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("unreal water base"),
                    layout: &base_layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: t(&views[0]),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: t(&views[1]),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: t(&views[2]),
                        },
                        wgpu::BindGroupEntry {
                            binding: 3,
                            resource: t(&views[3]),
                        },
                        wgpu::BindGroupEntry {
                            binding: 7,
                            resource: profiles.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 8,
                            resource: info.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 9,
                            resource: wgpu::BindingResource::Sampler(&clamp_linear),
                        },
                    ],
                });
                Some(unreal_gpu(
                    device,
                    queue,
                    features,
                    pack,
                    look,
                    &module,
                    frame_layout,
                    &base_layout,
                    base,
                    &mut bytes,
                )?)
            }
            None => None,
        };
        Ok(Some(Self {
            unreal,
            draws: Vec::with_capacity(mesh.ranges.len()),
            origin: terrain.origin,
            mesh,
            decals,
            index_buffer,
            pipeline,
            group,
            info,
            ripple_view,
            ripple_pipeline,
            ripple_group,
            ripple_buffer,
            ripple_uniform,
            rings: Vec::with_capacity(ripples::CAPACITY),
            ripples_dirty: true,
            caustics_view,
            caustics_pipeline,
            caustics_group,
            caustics_uniform,
            caustics_across,
            caustics_glow,
            blur_across,
            blur_down,
            bytes,
            stats: WaterStats::default(),
        }))
    }

    /// Culls chunks for `camera` and uploads this frame's values and live rings;
    /// `mirrored` is the view-projection of the frame the water's mirror holds, if any
    /// ([`super::mirror`]).
    pub fn prepare(
        &mut self,
        queue: &impl crate::upload::Writes,
        camera: &CameraView,
        seconds: f32,
        ripples: &Ripples,
        mirrored: Option<glam::Mat4>,
    ) -> WaterStats {
        let _span = tracing::trace_span!("water_prepare").entered();
        let planes = camera.frustum();
        let (chunks, origin) = (self.mesh.chunks as usize, self.origin);
        let size = CHUNK as f32;
        let levels = &self.mesh.levels;
        // Swells stay within half a unit; the margin also covers their crests.
        self.mesh.draw_ranges(
            |c| {
                let (cx, cz) = ((c % chunks) as f32, (c / chunks) as f32);
                let [low, high] = levels[c];
                box_visible(
                    &planes,
                    Vec3::new(origin + cx * size, low - 1.0, origin + cz * size),
                    Vec3::new(
                        origin + (cx + 1.0) * size,
                        high + 1.0,
                        origin + (cz + 1.0) * size,
                    ),
                )
            },
            &mut self.draws,
        );
        let half = ripples::SPAN / 2.0;
        let focus = [camera.target.x - half, camera.target.z - half];
        let span = self.mesh.chunks * CHUNK;
        let info = WaterInfo {
            grid: [origin, span as f32, (span + 1) as f32, 0.0],
            ripples: [focus[0], focus[1], 1.0 / ripples::SPAN, 0.0],
            mirrored: mirrored.unwrap_or_default().to_cols_array_2d(),
            mirror: [
                if mirrored.is_some() { 1.0 } else { 0.0 },
                (super::mirror::LEVELS - 1) as f32,
                0.0,
                0.0,
            ],
        };
        queue.write_buffer(&self.info, 0, bytemuck::bytes_of(&info));
        queue.write_buffer(
            &self.ripple_uniform,
            0,
            bytemuck::bytes_of(&FieldUniform {
                bounds: [focus[0], focus[1], ripples::SPAN, 0.0],
            }),
        );
        ripples.live(seconds, &mut self.rings);
        if !self.rings.is_empty() {
            queue.write_buffer(&self.ripple_buffer, 0, bytemuck::cast_slice(&self.rings));
        }
        queue.write_buffer(
            &self.caustics_uniform,
            0,
            bytemuck::cast_slice(&[seconds, 0.0, 0.0, 0.0]),
        );
        self.stats = WaterStats {
            cells: self.draws.iter().map(|d| d.1 / 6).sum(),
            draws: self.draws.len() as u32,
            rings: self.rings.len() as u32,
        };
        self.stats
    }

    /// Whether the ripple pass has work: live rings, or a field to clear.
    pub fn ripples_pending(&self) -> bool {
        !self.rings.is_empty() || self.ripples_dirty
    }

    /// Draws the live rings into the ripple field (cleared first).
    pub fn encode_ripples(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        timestamps: Option<wgpu::RenderPassTimestampWrites<'_>>,
    ) -> u32 {
        let mut rp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("ripples"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &self.ripple_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: timestamps,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        self.ripples_dirty = !self.rings.is_empty();
        if self.rings.is_empty() {
            return 0;
        }
        rp.set_pipeline(&self.ripple_pipeline);
        rp.set_bind_group(0, &self.ripple_group, &[]);
        rp.draw(0..6, 0..self.rings.len() as u32);
        1
    }

    /// Renders this frame's caustics, then their glow (a blur along each axis); the
    /// timestamps span all three passes.
    pub fn encode_caustics(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        timestamps: Option<wgpu::RenderPassTimestampWrites<'_>>,
    ) -> u32 {
        let passes = [
            (
                "caustics",
                &self.caustics_view,
                &self.caustics_pipeline,
                &self.caustics_group,
            ),
            (
                "caustics across",
                &self.caustics_across,
                &self.blur_across.0,
                &self.blur_across.1,
            ),
            (
                "caustics down",
                &self.caustics_glow,
                &self.blur_down.0,
                &self.blur_down.1,
            ),
        ];
        let last = passes.len() - 1;
        for (i, (label, view, pipeline, group)) in passes.into_iter().enumerate() {
            // The first pass writes the start, the last the end; a pass between writes none.
            let timestamp_writes = timestamps
                .as_ref()
                .filter(|_| i == 0 || i == last)
                .map(|t| wgpu::RenderPassTimestampWrites {
                    query_set: t.query_set,
                    beginning_of_pass_write_index: t
                        .beginning_of_pass_write_index
                        .filter(|_| i == 0),
                    end_of_pass_write_index: t.end_of_pass_write_index.filter(|_| i == last),
                });
            let mut rp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some(label),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            rp.set_pipeline(pipeline);
            rp.set_bind_group(0, group, &[]);
            rp.draw(0..3, 0..1);
        }
        3
    }

    /// Triangles of the latest prepared frame.
    pub fn triangles(&self) -> u64 {
        self.draws
            .iter()
            .map(|&(_, n)| u64::from(n / 3))
            .sum::<u64>()
    }

    /// The water surface, after every opaque surface of the forward pass (which saw what
    /// lies under it through the water already); `mirror` is the mirror's group
    /// ([`super::mirror::Mirror::group`]).
    pub fn draw<'a>(
        &'a self,
        pass: &mut wgpu::RenderPass<'a>,
        frame: &'a wgpu::BindGroup,
        mirror: &'a wgpu::BindGroup,
    ) -> u32 {
        if self.draws.is_empty() {
            return 0;
        }
        pass.set_bind_group(0, frame, &[]);
        pass.set_bind_group(1, &self.group, &[]);
        pass.set_bind_group(2, mirror, &[]);
        pass.set_index_buffer(self.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
        pass.set_pipeline(&self.pipeline);
        for &(start, count) in &self.draws {
            pass.draw_indexed(start..start + count, 0, 0..1);
        }
        let mut draws = self.draws.len() as u32;
        // The pieces lying on it, over it: the surface's reflections and depth show
        // round them (D164).
        if let Some(decals) = &self.decals {
            pass.set_pipeline(&decals.pipeline);
            for batch in &decals.batches {
                pass.set_bind_group(3, &batch.group, &[]);
                pass.draw(0..6, batch.instances.clone());
                draws += 1;
            }
        }
        draws
    }

    /// Whether the water draws as Unreal's Single Layer Water (`draw_unreal`), reading what
    /// lies behind it.
    pub fn unreal_active(&self) -> bool {
        self.unreal.is_some()
    }

    /// What lies behind the water for Unreal's Single Layer Water: the scene and its linear
    /// depth as the opaque pass left them (call when they are made).
    pub fn set_behind(
        &mut self,
        device: &wgpu::Device,
        scene: &wgpu::TextureView,
        depth: &wgpu::TextureView,
    ) {
        let Some(u) = &mut self.unreal else { return };
        let t = wgpu::BindingResource::TextureView;
        u.group = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("unreal water"),
            layout: &u.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: u.uniform.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: t(&u.ripples),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: wgpu::BindingResource::Sampler(&u.sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 6,
                    resource: t(scene),
                },
                wgpu::BindGroupEntry {
                    binding: 7,
                    resource: t(depth),
                },
            ],
        }));
    }

    /// The water as Unreal's Single Layer Water, over the scene the opaque pass left (with
    /// its depth): it writes its own colour and depth.
    pub fn draw_unreal<'a>(
        &'a self,
        pass: &mut wgpu::RenderPass<'a>,
        frame: &'a wgpu::BindGroup,
    ) -> u32 {
        let (Some(u), false) = (&self.unreal, self.draws.is_empty()) else {
            return 0;
        };
        let Some(group) = &u.group else { return 0 };
        pass.set_bind_group(0, frame, &[]);
        pass.set_bind_group(1, &u.base, &[]);
        pass.set_bind_group(3, group, &[]);
        pass.set_index_buffer(self.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
        pass.set_pipeline(&u.pipeline);
        for &(start, count) in &self.draws {
            pass.draw_indexed(start..start + count, 0, 0..1);
        }
        self.draws.len() as u32
    }

    /// How many pieces lie on the surface (D164).
    pub fn decals(&self) -> u32 {
        self.decals.as_ref().map_or(0, |d| {
            d.batches.iter().map(|b| b.instances.len() as u32).sum()
        })
    }
}

/// The pieces lying on the surface (D164), one batch per image, drawn with the water's
/// own groups and one of their own; none when there are none. An image the pack lacks
/// leaves its pieces out, with a warning.
#[allow(clippy::too_many_arguments)]
fn decals(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    features: GpuFeatures,
    pack: &canopy_assets::Pack,
    list: &[WaterDecal],
    module: &wgpu::ShaderModule,
    frame_layout: &wgpu::BindGroupLayout,
    water_layout: &wgpu::BindGroupLayout,
    blend: wgpu::BlendState,
    bytes: &mut u64,
) -> Option<Decals> {
    if list.is_empty() {
        return None;
    }
    let _span = tracing::info_span!("water_decals", pieces = list.len()).entered();
    // Their images, in the order they first come; the pieces of each together.
    let mut images: Vec<&str> = Vec::new();
    for d in list {
        if !images.contains(&d.image.as_str()) {
            images.push(&d.image);
        }
    }
    let mut instances = Vec::with_capacity(list.len());
    let mut ranges = Vec::new();
    let mut views = Vec::new();
    for image in images {
        let texture = match pack.texture(image) {
            Ok(texture) => texture,
            Err(error) => {
                tracing::warn!(%error, image, "water piece image missing: its pieces not shown");
                continue;
            }
        };
        *bytes += texture
            .meta
            .mips
            .iter()
            .map(|m| u64::from(m.len))
            .sum::<u64>();
        views.push(
            texture::upload(device, queue, features, &texture).create_view(&Default::default()),
        );
        let start = instances.len() as u32;
        for d in list.iter().filter(|d| d.image == image) {
            // A phase of its own from where it lies, for its sway.
            let phase = (d.x * 12.9898 + d.z * 78.233).sin() * 43.758;
            instances.push(DecalInstance {
                place: [d.x, 0.0, d.z, d.yaw],
                size: [d.size, phase, 0.0, 0.0],
            });
        }
        ranges.push(start..instances.len() as u32);
    }
    if instances.is_empty() {
        return None;
    }
    let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("water pieces"),
        contents: bytemuck::cast_slice(&instances),
        usage: wgpu::BufferUsages::STORAGE,
    });
    *bytes += buffer.size();
    let frag = wgpu::ShaderStages::FRAGMENT;
    let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("water pieces"),
        entries: &[
            entry(
                0,
                wgpu::ShaderStages::VERTEX,
                wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
            ),
            entry(1, frag, tex(FILTERABLE, wgpu::TextureViewDimension::D2)),
            entry(
                2,
                frag,
                wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
            ),
        ],
    });
    let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("water pieces"),
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        mipmap_filter: wgpu::MipmapFilterMode::Linear,
        anisotropy_clamp: 4,
        ..Default::default()
    });
    let batches = views
        .iter()
        .zip(ranges)
        .map(|(view, instances)| DecalBatch {
            group: device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("water pieces"),
                layout: &layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: buffer.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Sampler(&sampler),
                    },
                ],
            }),
            instances,
        })
        .collect();
    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("water pieces"),
        bind_group_layouts: &[
            Some(frame_layout),
            Some(water_layout),
            // Not the mirror's: the pieces never read it, and its texture would take the
            // fragment stage past WebGPU's 16 sampled textures (D2).
            None,
            Some(&layout),
        ],
        immediate_size: 0,
    });
    let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("water pieces"),
        layout: Some(&pipeline_layout),
        vertex: wgpu::VertexState {
            module,
            entry_point: Some("vs_decal"),
            compilation_options: Default::default(),
            buffers: &[],
        },
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: Some(targets::scene_depth(false)),
        multisample: targets::scene_multisample(false),
        fragment: Some(wgpu::FragmentState {
            module,
            entry_point: Some("fs_decal"),
            compilation_options: Default::default(),
            targets: &targets::forward_targets(Some(blend), true),
        }),
        multiview_mask: None,
        cache: None,
    });
    Some(Decals { pipeline, batches })
}

/// A pipeline drawing into one single-sample target with no vertex buffers.
fn fullscreen_entry(
    device: &wgpu::Device,
    label: &str,
    modules: &[crate::shader::Module],
    source: &str,
    layout: &wgpu::BindGroupLayout,
    format: wgpu::TextureFormat,
    entry: &str,
) -> wgpu::RenderPipeline {
    pipeline(device, label, modules, source, layout, format, None, entry)
}

fn fullscreen_like(
    device: &wgpu::Device,
    label: &str,
    modules: &[crate::shader::Module],
    source: &str,
    layout: &wgpu::BindGroupLayout,
    format: wgpu::TextureFormat,
    blend: Option<wgpu::BlendState>,
) -> wgpu::RenderPipeline {
    pipeline(
        device, label, modules, source, layout, format, blend, "fs_main",
    )
}

#[allow(clippy::too_many_arguments)]
fn pipeline(
    device: &wgpu::Device,
    label: &str,
    modules: &[crate::shader::Module],
    source: &str,
    layout: &wgpu::BindGroupLayout,
    format: wgpu::TextureFormat,
    blend: Option<wgpu::BlendState>,
    entry: &str,
) -> wgpu::RenderPipeline {
    let module = crate::shader::module(device, label, modules, source);
    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some(label),
        bind_group_layouts: &[Some(layout)],
        immediate_size: 0,
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(&pipeline_layout),
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("vs_main"),
            compilation_options: Default::default(),
            buffers: &[],
        },
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some(entry),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend,
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        multiview_mask: None,
        cache: None,
    })
}

/// Unreal's Single Layer Water's pipeline, values and ripples (`water.wgsl fs_unreal`).
#[allow(clippy::too_many_arguments)]
fn unreal_gpu(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    features: GpuFeatures,
    pack: &canopy_assets::Pack,
    look: &super::UnrealWater,
    module: &wgpu::ShaderModule,
    frame_layout: &wgpu::BindGroupLayout,
    base_layout: &wgpu::BindGroupLayout,
    base: wgpu::BindGroup,
    bytes: &mut u64,
) -> Result<UnrealGpu> {
    let frag = wgpu::ShaderStages::FRAGMENT;
    let tex = |binding| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: frag,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    };
    let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("unreal water"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 3,
                visibility: frag,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            tex(4),
            wgpu::BindGroupLayoutEntry {
                binding: 5,
                visibility: frag,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
            tex(6),
            tex(7),
        ],
    });
    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("unreal water"),
        bind_group_layouts: &[Some(frame_layout), Some(base_layout), None, Some(&layout)],
        immediate_size: 0,
    });
    let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("unreal water"),
        layout: Some(&pipeline_layout),
        vertex: wgpu::VertexState {
            module,
            entry_point: Some("vs_main"),
            compilation_options: Default::default(),
            buffers: &[],
        },
        primitive: wgpu::PrimitiveState::default(),
        // Unreal's water is a surface of the scene: it takes and keeps the depth
        depth_stencil: Some(targets::scene_depth(true)),
        multisample: targets::scene_multisample(false),
        fragment: Some(wgpu::FragmentState {
            module,
            entry_point: Some("fs_unreal"),
            compilation_options: Default::default(),
            targets: &targets::forward_targets(None, true),
        }),
        multiview_mask: None,
        cache: None,
    });
    let t = pack
        .texture(&look.ripples)
        .with_context(|| look.ripples.clone())?;
    *bytes += t.meta.mips.iter().map(|m| u64::from(m.len)).sum::<u64>();
    let ripples = texture::upload(device, queue, features, &t).create_view(&Default::default());
    let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("unreal water ripples"),
        address_mode_u: wgpu::AddressMode::Repeat,
        address_mode_v: wgpu::AddressMode::Repeat,
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        mipmap_filter: wgpu::MipmapFilterMode::Linear,
        anisotropy_clamp: 8,
        ..Default::default()
    });
    let l = look;
    let values = UnrealWaterUniform {
        absorption: [
            l.absorption[0],
            l.absorption[1],
            l.absorption[2],
            l.anisotropy,
        ],
        scattering: [
            l.scattering[0],
            l.scattering[1],
            l.scattering[2],
            l.specular,
        ],
        refraction: [
            l.refraction_near,
            l.refraction_far,
            l.refraction_distance,
            0.0,
        ],
        surface: [l.roughness, l.fresnel_roughness, l.bend, l.ripple_speed],
        ripples: [
            l.ripple_near,
            l.ripple_far,
            l.ripple_far_start,
            l.ripple_far_length,
        ],
        strength: [
            l.ripple_strength,
            l.distant_strength[0],
            l.distant_strength[1],
            l.distant_power,
        ],
    };
    let uniform = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("unreal water"),
        contents: bytemuck::bytes_of(&values),
        usage: wgpu::BufferUsages::UNIFORM,
    });
    Ok(UnrealGpu {
        pipeline,
        base,
        layout,
        uniform,
        ripples,
        sampler,
        group: None,
    })
}
