//! Water on the GPU: the surface (chunked index lists over the terrain's vertex grid,
//! vertex-pulled from a level texture) and Unreal's Single Layer Water over it
//! (`water.wgsl`), which reads the scene and its depth as the opaque pass left them.

use super::{UnrealWater, WaterDesc, WaterMesh, vertex_levels};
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

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct WaterInfo {
    grid: [f32; 4],
}

/// The material's values as `water.wgsl`'s `WaterLook` reads them.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct LookUniform {
    absorption: [f32; 4],
    scattering: [f32; 4],
    refraction: [f32; 4],
    surface: [f32; 4],
    ripples: [f32; 4],
    strength: [f32; 4],
    glow: [f32; 4],
}

impl LookUniform {
    fn of(l: &UnrealWater) -> Self {
        Self {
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
            glow: l.glow,
        }
    }
}

/// Counts of the last prepared frame.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WaterStats {
    pub cells: u32,
    pub draws: u32,
}

pub struct WaterGpu {
    mesh: WaterMesh,
    origin: f32,
    index_buffer: wgpu::Buffer,
    pipeline: wgpu::RenderPipeline,
    /// Group 1: the levels, the grid and a clamping sampler.
    group: wgpu::BindGroup,
    /// Group 2: the material, its ripples and what lies behind the water.
    look_layout: wgpu::BindGroupLayout,
    look: wgpu::Buffer,
    ripples: wgpu::TextureView,
    repeat: wgpu::Sampler,
    behind: Option<wgpu::BindGroup>,
    draws: Vec<(u32, u32)>,
    /// Bytes of GPU memory.
    pub bytes: u64,
    pub stats: WaterStats,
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

fn tex(sample_type: wgpu::TextureSampleType) -> wgpu::BindingType {
    wgpu::BindingType::Texture {
        sample_type,
        view_dimension: wgpu::TextureViewDimension::D2,
        multisampled: false,
    }
}

const FILTERABLE: wgpu::TextureSampleType = wgpu::TextureSampleType::Float { filterable: true };

fn uniform() -> wgpu::BindingType {
    wgpu::BindingType::Buffer {
        ty: wgpu::BufferBindingType::Uniform,
        has_dynamic_offset: false,
        min_binding_size: None,
    }
}

const SAMPLER: wgpu::BindingType = wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering);

impl WaterGpu {
    /// Uploads the water of `terrain`; `None` when nothing is wet. Its ripple texture must
    /// be in the pack.
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        features: GpuFeatures,
        pack: &canopy_assets::Pack,
        terrain: &TerrainDesc,
        water: &WaterDesc,
        frame_layout: &wgpu::BindGroupLayout,
    ) -> Result<Option<Self>> {
        let _span = tracing::info_span!("water_upload").entered();
        // The surface lies on the water's plane, reaching in under banks and walls, never
        // down to a dry vertex's own water height.
        let levels = vertex_levels(terrain);
        let mesh = WaterMesh::build_on(terrain, &levels);
        if mesh.indices.is_empty() {
            return Ok(None);
        }
        let n = terrain.vertices();
        let span = terrain.span;
        let level_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("water levels"),
            size: wgpu::Extent3d {
                width: n,
                height: n,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R32Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            level_texture.as_image_copy(),
            bytemuck::cast_slice(&levels),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(n * 4),
                rows_per_image: None,
            },
            wgpu::Extent3d {
                width: n,
                height: n,
                depth_or_array_layers: 1,
            },
        );
        // The flow per cell (rivers, D191), or one still texel.
        let flowing = water.flow.len() == (span * span * 4) as usize;
        let (flow_side, flow_bytes) = if flowing {
            (span, water.flow.clone())
        } else {
            (1, vec![128, 128, 0, 0])
        };
        let flow_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("water flow"),
            size: wgpu::Extent3d {
                width: flow_side,
                height: flow_side,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            flow_texture.as_image_copy(),
            &flow_bytes,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(flow_side * 4),
                rows_per_image: None,
            },
            wgpu::Extent3d {
                width: flow_side,
                height: flow_side,
                depth_or_array_layers: 1,
            },
        );
        let info = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("water info"),
            contents: bytemuck::bytes_of(&WaterInfo {
                grid: [
                    terrain.origin,
                    span as f32,
                    (span + 1) as f32,
                    if flowing { 1.0 } else { 0.0 },
                ],
            }),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let index_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("water indices"),
            contents: bytemuck::cast_slice(&mesh.indices),
            usage: wgpu::BufferUsages::INDEX,
        });
        let mut bytes = u64::from(n * n) * 4
            + mesh.indices.len() as u64 * 4
            + u64::from(flow_side * flow_side) * 4;
        let clamp_linear = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("water clamp"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        let frag = wgpu::ShaderStages::FRAGMENT;
        let vf = wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT;
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("water"),
            entries: &[
                entry(
                    0,
                    vf,
                    tex(wgpu::TextureSampleType::Float { filterable: false }),
                ),
                entry(1, vf, uniform()),
                entry(2, frag, SAMPLER),
                entry(3, frag, tex(FILTERABLE)),
            ],
        });
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("water"),
            layout: &layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(
                        &level_texture.create_view(&Default::default()),
                    ),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: info.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&clamp_linear),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(
                        &flow_texture.create_view(&Default::default()),
                    ),
                },
            ],
        });
        let look_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("water look"),
            entries: &[
                entry(0, frag, uniform()),
                entry(1, frag, tex(FILTERABLE)),
                entry(2, frag, SAMPLER),
                entry(3, frag, tex(FILTERABLE)),
                entry(4, frag, tex(FILTERABLE)),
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
            bind_group_layouts: &[Some(frame_layout), Some(&layout), Some(&look_layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("water"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState::default(),
            // The water is a surface of the scene: it takes and keeps the depth.
            depth_stencil: Some(targets::scene_depth(true)),
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &targets::forward_targets(None, true),
            }),
            multiview_mask: None,
            cache: None,
        });
        let look = &water.unreal;
        let t = pack
            .texture(&look.ripples)
            .with_context(|| look.ripples.clone())?;
        bytes += t.meta.mips.iter().map(|m| u64::from(m.len)).sum::<u64>();
        let ripples = texture::upload(device, queue, features, &t).create_view(&Default::default());
        let repeat = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("water ripples"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            anisotropy_clamp: 8,
            ..Default::default()
        });
        let look = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("water look"),
            contents: bytemuck::bytes_of(&LookUniform::of(look)),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        tracing::info!(cells = mesh.cells(), "water");
        Ok(Some(Self {
            draws: Vec::with_capacity(mesh.ranges.len()),
            origin: terrain.origin,
            mesh,
            index_buffer,
            pipeline,
            group,
            look_layout,
            look,
            ripples,
            repeat,
            behind: None,
            bytes,
            stats: WaterStats::default(),
        }))
    }

    /// Culls chunks for `camera`.
    pub fn prepare(&mut self, camera: &CameraView) -> WaterStats {
        let _span = tracing::trace_span!("water_prepare").entered();
        let planes = camera.frustum();
        let (chunks, origin) = (self.mesh.chunks as usize, self.origin);
        let size = CHUNK as f32;
        let levels = &self.mesh.levels;
        self.mesh.draw_ranges(
            |c| {
                let (cx, cz) = ((c % chunks) as f32, (c / chunks) as f32);
                let [low, high] = levels[c];
                box_visible(
                    &planes,
                    Vec3::new(origin + cx * size, low - 0.1, origin + cz * size),
                    Vec3::new(
                        origin + (cx + 1.0) * size,
                        high + 0.1,
                        origin + (cz + 1.0) * size,
                    ),
                )
            },
            &mut self.draws,
        );
        self.stats = WaterStats {
            cells: self.draws.iter().map(|d| d.1 / 6).sum(),
            draws: self.draws.len() as u32,
        };
        self.stats
    }

    /// Triangles of the latest prepared frame.
    pub fn triangles(&self) -> u64 {
        self.draws
            .iter()
            .map(|&(_, n)| u64::from(n / 3))
            .sum::<u64>()
    }

    /// What lies behind the water: the scene and its linear depth as the opaque pass left
    /// them (call when they are made).
    pub fn set_behind(
        &mut self,
        device: &wgpu::Device,
        scene: &wgpu::TextureView,
        depth: &wgpu::TextureView,
    ) {
        let t = wgpu::BindingResource::TextureView;
        self.behind = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("water look"),
            layout: &self.look_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: self.look.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: t(&self.ripples),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&self.repeat),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: t(scene),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: t(depth),
                },
            ],
        }));
    }

    /// The water over the scene the opaque pass left (with its depth): it writes its own
    /// colour and depth.
    pub fn draw<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>, frame: &'a wgpu::BindGroup) -> u32 {
        let (Some(behind), false) = (&self.behind, self.draws.is_empty()) else {
            return 0;
        };
        pass.set_bind_group(0, frame, &[]);
        pass.set_bind_group(1, &self.group, &[]);
        pass.set_bind_group(2, behind, &[]);
        pass.set_index_buffer(self.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
        pass.set_pipeline(&self.pipeline);
        for &(start, count) in &self.draws {
            pass.draw_indexed(start..start + count, 0, 0..1);
        }
        self.draws.len() as u32
    }
}
