//! Ground details (D133): flat cut-outs pressed onto the ground, a map's stones, pebbles,
//! stains, cracks and fallen leaves. Each is a piece of a set's atlas
//! ([`crate::environment::DetailSet`]): colour with coverage, and a relief (a normal and a
//! height) the sun shades it by and it casts a small contact shadow from. The scene
//! (`canopy_scene::details`) lays every detail on the ground as triangles that follow it,
//! in drawing order, cut into runs by layer and place; the renderer draws the runs in
//! view, blended over the ground. Render only.

use crate::dressing::box_visible;
use crate::{device::GpuFeatures, targets, texture};
use anyhow::{Context, Result};
use bytemuck::{Pod, Zeroable};
use canopy_assets::Pack;
use glam::{Vec3, Vec4};
use std::ops::Range;
use wgpu::util::DeviceExt;

/// One vertex of a detail lying on the ground.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
pub struct DetailVertex {
    pub position: [f32; 3],
    /// Where in its piece, 0 to 1 across and down the image.
    pub local: [f32; 2],
    /// The ground's unit normal there, its x and z.
    pub slope: [f32; 2],
    /// Its detail's [`DetailRecord`].
    pub record: u32,
}

/// What every vertex of one detail shares.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
pub struct DetailRecord {
    /// Its piece in the atlas: the corner and the size, in texture coordinates.
    pub rect: [f32; 4],
    /// The way the image's right points on the ground (x, z; unit).
    pub tangent: [f32; 2],
    /// Its size on the ground, metres across and down the image.
    pub extent: [f32; 2],
    /// The height of the relief's white, metres (0: flat, no shadow).
    pub relief: f32,
    pub pad: [f32; 3],
}

/// The details of one set: triangles over `vertices` in drawing order.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DetailBatch {
    /// Pack texture entries: the colour atlas (sRGB, coverage in alpha) and
    /// the relief (linear: the normal's x and y in red and green, the height in blue).
    pub albedo: String,
    pub relief: Option<String>,
    pub vertices: Vec<DetailVertex>,
    pub indices: Vec<u32>,
    pub records: Vec<DetailRecord>,
    /// The index list in runs of one layer and place, in order, with their bounds.
    pub runs: Vec<DetailRun>,
}

/// Consecutive triangles of a batch: their bounds and indices.
#[derive(Debug, Clone, PartialEq)]
pub struct DetailRun {
    pub lo: Vec3,
    pub hi: Vec3,
    pub indices: Range<u32>,
}

/// A world's ground details, one batch per set in drawing order.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DetailsDesc {
    pub batches: Vec<DetailBatch>,
}

impl DetailsDesc {
    pub fn is_empty(&self) -> bool {
        self.batches.iter().all(|b| b.indices.is_empty())
    }
}

/// A set's two textures, kept while its details change.
struct Atlas {
    albedo: String,
    relief: Option<String>,
    views: [wgpu::TextureView; 2],
    bytes: u64,
}

struct GpuBatch {
    atlas: Atlas,
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    group: wgpu::BindGroup,
    runs: Vec<DetailRun>,
    /// The index ranges the frame draws (runs in view, neighbours joined).
    drawn: Vec<Range<u32>>,
    bytes: u64,
}

pub struct DetailsGpu {
    batches: Vec<GpuBatch>,
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    /// Triangles the latest frame draws.
    pub triangles: u64,
    pub bytes: u64,
}

fn layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    let texture = |binding| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    };
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("details"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            texture(1),
            texture(2),
            wgpu::BindGroupLayoutEntry {
                binding: 3,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
        ],
    })
}

fn pipeline(
    device: &wgpu::Device,
    frame_layout: &wgpu::BindGroupLayout,
    layout: &wgpu::BindGroupLayout,
) -> wgpu::RenderPipeline {
    let module = crate::shader::module(
        device,
        "details",
        crate::shader::LIT,
        include_str!("../shaders/details.wgsl"),
    );
    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("details"),
        bind_group_layouts: &[Some(frame_layout), Some(layout)],
        immediate_size: 0,
    });
    let attributes =
        wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x2, 2 => Float32x2, 3 => Uint32];
    // Premultiplied over the ground; nearer than it by a bias, and writing no depth, so
    // details never fight the ground or each other.
    let blend = wgpu::BlendState {
        color: wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
            operation: wgpu::BlendOperation::Add,
        },
        alpha: wgpu::BlendComponent::OVER,
    };
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("details"),
        layout: Some(&pipeline_layout),
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("vs_main"),
            compilation_options: Default::default(),
            buffers: &[Some(wgpu::VertexBufferLayout {
                array_stride: std::mem::size_of::<DetailVertex>() as u64,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &attributes,
            })],
        },
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: Some(wgpu::DepthStencilState {
            bias: wgpu::DepthBiasState {
                constant: 4,
                slope_scale: 1.0,
                clamp: 0.0,
            },
            ..targets::scene_depth(false)
        }),
        multisample: targets::scene_multisample(false),
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some("fs_main"),
            compilation_options: Default::default(),
            targets: &targets::forward_targets(Some(blend), false),
        }),
        multiview_mask: None,
        cache: None,
    })
}

/// A relief that is flat everywhere, for sets without one.
fn flat_relief(device: &wgpu::Device, queue: &wgpu::Queue) -> wgpu::TextureView {
    device
        .create_texture_with_data(
            queue,
            &wgpu::TextureDescriptor {
                label: Some("flat relief"),
                size: wgpu::Extent3d {
                    width: 1,
                    height: 1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            &[128, 128, 0, 255],
        )
        .create_view(&Default::default())
}

fn atlas(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    features: GpuFeatures,
    pack: &Pack,
    batch: &DetailBatch,
) -> Result<Atlas> {
    let mut bytes = 0;
    let mut load = |name: &str| -> Result<wgpu::TextureView> {
        let tex = pack.texture(name).with_context(|| name.to_owned())?;
        bytes += tex.meta.mips.iter().map(|m| u64::from(m.len)).sum::<u64>();
        Ok(texture::upload(device, queue, features, &tex).create_view(&Default::default()))
    };
    let albedo = load(&batch.albedo)?;
    let relief = match &batch.relief {
        Some(name) => load(name)?,
        None => flat_relief(device, queue),
    };
    Ok(Atlas {
        albedo: batch.albedo.clone(),
        relief: batch.relief.clone(),
        views: [albedo, relief],
        bytes,
    })
}

impl DetailsGpu {
    /// Uploads `desc`; none when it draws nothing.
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        features: GpuFeatures,
        pack: &Pack,
        desc: &DetailsDesc,
        frame_layout: &wgpu::BindGroupLayout,
        kept: &crate::kept::Kept,
    ) -> Result<Option<Self>> {
        if desc.is_empty() {
            return Ok(None);
        }
        let layout = layout(device);
        let pipeline = kept.get("details", || pipeline(device, frame_layout, &layout));
        // Mips past the fourth would mix a piece with its neighbours in the atlas.
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("details"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            lod_max_clamp: 4.0,
            anisotropy_clamp: 4,
            ..Default::default()
        });
        let mut gpu = Self {
            batches: Vec::new(),
            pipeline,
            layout,
            sampler,
            triangles: 0,
            bytes: 0,
        };
        gpu.replace(device, queue, features, pack, desc)?;
        Ok(Some(gpu))
    }

    /// Draws `desc` instead, keeping the pipeline and the textures of the sets it still
    /// names: a brush stroke in the editor lays its details again every step.
    pub fn replace(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        features: GpuFeatures,
        pack: &Pack,
        desc: &DetailsDesc,
    ) -> Result<()> {
        let _span = tracing::info_span!("details_upload").entered();
        let mut old: Vec<Atlas> = self.batches.drain(..).map(|b| b.atlas).collect();
        for batch in desc.batches.iter().filter(|b| !b.indices.is_empty()) {
            let kept = old
                .iter()
                .position(|a| a.albedo == batch.albedo && a.relief == batch.relief);
            let atlas = match kept {
                Some(i) => old.swap_remove(i),
                None => atlas(device, queue, features, pack, batch)?,
            };
            let buffer = |contents: &[u8], usage| {
                device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("details"),
                    contents,
                    usage,
                })
            };
            let vertices = buffer(
                bytemuck::cast_slice(&batch.vertices),
                wgpu::BufferUsages::VERTEX,
            );
            let indices = buffer(
                bytemuck::cast_slice(&batch.indices),
                wgpu::BufferUsages::INDEX,
            );
            let records = buffer(
                bytemuck::cast_slice(&batch.records),
                wgpu::BufferUsages::STORAGE,
            );
            let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("details"),
                layout: &self.layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: records.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&atlas.views[0]),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(&atlas.views[1]),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::Sampler(&self.sampler),
                    },
                ],
            });
            self.batches.push(GpuBatch {
                bytes: atlas.bytes + vertices.size() + indices.size() + records.size(),
                atlas,
                vertices,
                indices,
                group,
                runs: batch.runs.clone(),
                drawn: Vec::new(),
            });
        }
        self.bytes = self.batches.iter().map(|b| b.bytes).sum();
        Ok(())
    }

    /// Chooses the runs the frame draws: those in the camera's view (`view`, its frustum
    /// planes), in order.
    pub fn prepare(&mut self, view: &[Vec4; 6]) {
        let _span = tracing::trace_span!("details_prepare").entered();
        self.triangles = 0;
        for batch in &mut self.batches {
            batch.drawn.clear();
            for run in batch.runs.iter().filter(|r| box_visible(view, r.lo, r.hi)) {
                match batch.drawn.last_mut() {
                    Some(last) if last.end == run.indices.start => last.end = run.indices.end,
                    _ => batch.drawn.push(run.indices.clone()),
                }
            }
            self.triangles += batch
                .drawn
                .iter()
                .map(|r| u64::from(r.len() as u32 / 3))
                .sum::<u64>();
        }
    }

    /// The details in view ([`Self::prepare`]), blended over the opaque ground; the draw
    /// count.
    pub fn draw<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>, frame: &'a wgpu::BindGroup) -> u32 {
        let mut draws = 0;
        for batch in self.batches.iter().filter(|b| !b.drawn.is_empty()) {
            if draws == 0 {
                pass.set_pipeline(&self.pipeline);
                pass.set_bind_group(0, frame, &[]);
            }
            pass.set_bind_group(1, &batch.group, &[]);
            pass.set_vertex_buffer(0, batch.vertices.slice(..));
            pass.set_index_buffer(batch.indices.slice(..), wgpu::IndexFormat::Uint32);
            for range in &batch.drawn {
                pass.draw_indexed(range.clone(), 0, 0..1);
                draws += 1;
            }
        }
        draws
    }
}
