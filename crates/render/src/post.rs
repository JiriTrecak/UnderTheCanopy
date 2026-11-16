//! Post effects and the final pass (renderer §4.1, step 9; old `AtmospherePass` and
//! `BeautyPass`): contact shading and bloom at a small effect resolution, volumetric
//! haze at the quality's resolution, then one pass that upscales the scene from the
//! render scale and composites everything before tone mapping and grading.
//!
//! Every effect reads the resolved scene colour and linear depth of the forward pass.
//! Which effects run is the frame graph's decision (biome × quality); a disabled effect
//! has no target and its slot in the final pass binds a neutral 1×1 texture.

use crate::{
    camera::CameraView,
    environment::{Atmosphere, Bloom, Contact, DEFAULT_SHAFT_TINT, GRADE_SIZE},
    graph::FrameFeatures,
    quality::{HazeQuality, Quality, effect_size},
    targets::{HDR_FORMAT, Targets},
};
use bytemuck::{Pod, Zeroable};
use glam::Vec3;

/// Size of the canopy openings texture (the canopy pattern's).
pub const OPENINGS_SIZE: u32 = 256;
/// Edge of the mist noise volume.
const NOISE_SIZE: u32 = 32;
const BLOOM_LEVELS: usize = 3;
const CONTACT_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::R8Unorm;
/// The tone mapper's picture under the finishing passes: display colour with a luma in
/// alpha, 8 bits a channel as Unreal's.
const DISPLAY_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// How a biome's post effects look.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PostLook {
    pub bloom: Bloom,
    pub contact: Contact,
    pub atmosphere: Atmosphere,
}

impl PostLook {
    /// The effects this look uses under `quality`.
    pub fn features(&self, quality: &Quality, water: bool) -> FrameFeatures {
        FrameFeatures {
            water,
            contact: quality.contact_shadows && self.contact.strength > 0.0,
            bloom: quality.bloom && self.bloom.strength > 0.0,
            haze: quality.haze != HazeQuality::Off
                && self.atmosphere.enabled
                && (self.atmosphere.density > 0.0 || self.atmosphere.shaft_density > 0.0),
            minimap: false,
            portrait: false,
        }
    }
}

/// The old mist noise: a 32³ repeating lattice of hashed values (R8).
pub fn noise_volume() -> Vec<u8> {
    let n = NOISE_SIZE as usize;
    let fract = |v: f64| v - v.floor();
    let mut out = Vec::with_capacity(n * n * n);
    for z in 0..n {
        for y in 0..n {
            for x in 0..n {
                let mut a = fract(x as f64 * 0.1031);
                let mut b = fract(y as f64 * 0.1031);
                let mut c = fract(z as f64 * 0.1031);
                let d = a * (b + 33.33) + b * (c + 33.33) + c * (a + 33.33);
                a += d;
                b += d;
                c += d;
                out.push((fract((a + b) * c) * 255.0).round() as u8);
            }
        }
    }
    out
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct ViewUniform {
    inv_view_proj: [[f32; 4]; 4],
    eye: [f32; 4],
    forward: [f32; 4],
    scene: [f32; 4],
    output: [f32; 4],
    projection: [f32; 4],
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct PostUniform {
    params: [f32; 4],
    effects: [f32; 4],
    sizes: [f32; 4],
    /// The Unreal model's fog of war: its colour; w: metres between the rings of its edge's
    /// blur (0: none).
    fog_of_war: [f32; 4],
    /// x: repeats of the edge's noise per metre; y, z: the strength's multiplier and sum.
    fog_noise: [f32; 4],
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct FinishUniform {
    /// The sharpen's intensity, clamp, relaxation and depth threshold.
    sharpen: [f32; 4],
    /// x: 1 when the output view encodes sRGB; y: 1 when the sharpen writes `sharpened`
    /// for the upscale; z: the upscale's unsharp mask.
    output: [f32; 4],
}

/// The finishing passes' pictures and bind groups (`shaders/finish.wgsl`).
struct Finish {
    display: Target,
    antialiased: Target,
    fxaa_group: wgpu::BindGroup,
    sharpen_group: wgpu::BindGroup,
    /// The sharpened picture and the upscale's group, when the scene renders below the
    /// output's size.
    upscale: Option<(Target, wgpu::BindGroup)>,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct BloomUniform {
    params: [f32; 4],
    texel: [f32; 4],
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct HazeUniform {
    fog: [f32; 4],
    sun: [f32; 4],
    shape: [f32; 4],
    noise: [f32; 4],
    wind: [f32; 4],
    /// x: sine of the shafts' own elevation, y: 1 when they have one (else the sun's).
    beam: [f32; 4],
}

struct Target {
    view: wgpu::TextureView,
    size: [u32; 2],
}

fn target(
    device: &wgpu::Device,
    label: &str,
    format: wgpu::TextureFormat,
    size: [u32; 2],
) -> Target {
    let view = device
        .create_texture(&wgpu::TextureDescriptor {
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
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        })
        .create_view(&Default::default());
    Target { view, size }
}

#[allow(clippy::too_many_arguments)]
fn texture_with(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    label: &str,
    format: wgpu::TextureFormat,
    size: [u32; 3],
    dimension: wgpu::TextureDimension,
    bytes: &[u8],
    texel: u32,
) -> wgpu::TextureView {
    let extent = wgpu::Extent3d {
        width: size[0],
        height: size[1],
        depth_or_array_layers: size[2],
    };
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: extent,
        mip_level_count: 1,
        sample_count: 1,
        dimension,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    queue.write_texture(
        texture.as_image_copy(),
        bytes,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(size[0] * texel),
            rows_per_image: Some(size[1]),
        },
        extent,
    );
    texture.create_view(&Default::default())
}

/// Splits one pass's timestamps over a sequence of `count` render passes: the start on
/// the first, the end on the last.
fn part_of<'a>(
    writes: &Option<wgpu::RenderPassTimestampWrites<'a>>,
    index: usize,
    count: usize,
) -> Option<wgpu::RenderPassTimestampWrites<'a>> {
    writes.as_ref().and_then(|w| {
        let first = index == 0;
        let last = index + 1 == count;
        (first || last).then_some(wgpu::RenderPassTimestampWrites {
            query_set: w.query_set,
            beginning_of_pass_write_index: if first {
                w.beginning_of_pass_write_index
            } else {
                None
            },
            end_of_pass_write_index: if last {
                w.end_of_pass_write_index
            } else {
                None
            },
        })
    })
}

fn draw_fullscreen(
    encoder: &mut wgpu::CommandEncoder,
    label: &str,
    view: &wgpu::TextureView,
    timestamps: Option<wgpu::RenderPassTimestampWrites<'_>>,
    pipeline: &wgpu::RenderPipeline,
    frame: &wgpu::BindGroup,
    group: &wgpu::BindGroup,
) {
    draw_fullscreen_then(
        encoder,
        label,
        view,
        timestamps,
        pipeline,
        frame,
        group,
        |_| 0,
    );
}

/// [`draw_fullscreen`], then `then`'s draws in the same pass (what the pass adds over the
/// full-screen draw without storing and loading the target in between). Returns `then`'s
/// draw calls.
#[allow(clippy::too_many_arguments)]
fn draw_fullscreen_then(
    encoder: &mut wgpu::CommandEncoder,
    label: &str,
    view: &wgpu::TextureView,
    timestamps: Option<wgpu::RenderPassTimestampWrites<'_>>,
    pipeline: &wgpu::RenderPipeline,
    frame: &wgpu::BindGroup,
    group: &wgpu::BindGroup,
    then: impl FnOnce(&mut wgpu::RenderPass<'_>) -> u32,
) -> u32 {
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
        timestamp_writes: timestamps,
        occlusion_query_set: None,
        multiview_mask: None,
    });
    rp.set_pipeline(pipeline);
    rp.set_bind_group(0, frame, &[]);
    rp.set_bind_group(1, group, &[]);
    rp.draw(0..3, 0..1);
    then(&mut rp)
}

/// Neutral stand-ins for effects that do not run.
struct Neutral {
    white: wgpu::TextureView,
    black: wgpu::TextureView,
    clear_air: wgpu::TextureView,
}

pub struct PostStack {
    composite_layout: wgpu::BindGroupLayout,
    composite_pipeline: wgpu::RenderPipeline,
    /// The composite into the finishing passes' 8-bit picture instead of the output.
    composite_display_pipeline: wgpu::RenderPipeline,
    finish_layout: wgpu::BindGroupLayout,
    fxaa_pipeline: wgpu::RenderPipeline,
    sharpen_pipeline: wgpu::RenderPipeline,
    sharpen_display_pipeline: wgpu::RenderPipeline,
    upscale_pipeline: wgpu::RenderPipeline,
    finish_buffer: wgpu::Buffer,
    /// Whether the look asks for the finishing passes (`set_finish`).
    finish_wanted: bool,
    finish: Option<Finish>,
    contact_layout: wgpu::BindGroupLayout,
    contact_pipeline: wgpu::RenderPipeline,
    bloom_layout: wgpu::BindGroupLayout,
    bloom_pipeline: wgpu::RenderPipeline,
    haze_layout: wgpu::BindGroupLayout,
    march_pipeline: wgpu::RenderPipeline,
    filter_pipeline: wgpu::RenderPipeline,
    view_buffer: wgpu::Buffer,
    post_buffer: wgpu::Buffer,
    contact_buffer: wgpu::Buffer,
    bloom_buffers: Vec<wgpu::Buffer>,
    haze_buffer: wgpu::Buffer,
    linear_sampler: wgpu::Sampler,
    grade: wgpu::TextureView,
    noise: wgpu::TextureView,
    /// The drifting noise at the edge of the Unreal model's fog of war (red and green); a
    /// flat half until one is set.
    fog_noise: wgpu::TextureView,
    /// The fog of war's edge blur, drawn once a frame (`encode_sight`): its picture, its
    /// pipeline and group, and the texels across it drawn.
    sight: wgpu::Texture,
    sight_buffer: wgpu::Buffer,
    sight_pipeline: wgpu::RenderPipeline,
    sight_group: wgpu::BindGroup,
    sight_side: std::cell::Cell<u32>,
    openings: wgpu::Texture,
    neutral: Neutral,
    features: FrameFeatures,
    contact: Option<Target>,
    bloom: Vec<Target>,
    haze: Option<(Target, Target)>,
    haze_steps: u32,
    composite_group: wgpu::BindGroup,
    contact_group: Option<wgpu::BindGroup>,
    bloom_groups: Vec<wgpu::BindGroup>,
    haze_groups: Option<(wgpu::BindGroup, wgpu::BindGroup)>,
    /// Bytes of the effect targets.
    pub bytes: u64,
}

/// The side of the blurred sight's picture (the Unreal model's fog of war edge,
/// `post.wgsl` `fs_sight`); up to it, a texel a fog texel, a multiple of 64 (rows of
/// whole 256 bytes, for the copy into its buffer).
pub const SIGHT_SIDE: u32 = 1024;
const SIGHT_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::R32Float;

fn layout_entries(extra: &[(u32, wgpu::BindingType)]) -> Vec<wgpu::BindGroupLayoutEntry> {
    let frag = wgpu::ShaderStages::FRAGMENT;
    let mut entries = vec![
        wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: frag,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        },
        wgpu::BindGroupLayoutEntry {
            binding: 1,
            visibility: frag,
            ty: tex(false, wgpu::TextureViewDimension::D2),
            count: None,
        },
    ];
    entries.extend(
        extra
            .iter()
            .map(|&(binding, ty)| wgpu::BindGroupLayoutEntry {
                binding,
                visibility: frag,
                ty,
                count: None,
            }),
    );
    entries
}

fn tex(filterable: bool, view_dimension: wgpu::TextureViewDimension) -> wgpu::BindingType {
    wgpu::BindingType::Texture {
        sample_type: wgpu::TextureSampleType::Float { filterable },
        view_dimension,
        multisampled: false,
    }
}

fn uniform() -> wgpu::BindingType {
    wgpu::BindingType::Buffer {
        ty: wgpu::BufferBindingType::Uniform,
        has_dynamic_offset: false,
        min_binding_size: None,
    }
}

const SAMPLER: wgpu::BindingType = wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering);
const D2: wgpu::TextureViewDimension = wgpu::TextureViewDimension::D2;

impl PostStack {
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        output_format: wgpu::TextureFormat,
        frame_layout: &wgpu::BindGroupLayout,
        targets: &Targets,
        grade: &[u8],
        openings_data: &[u8],
    ) -> Self {
        let layout = |label, extra: &[(u32, wgpu::BindingType)]| {
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some(label),
                entries: &layout_entries(extra),
            })
        };
        let composite_layout = layout(
            "post",
            &[
                (2, tex(true, D2)),
                (3, tex(true, wgpu::TextureViewDimension::D3)),
                (4, SAMPLER),
                (5, uniform()),
                (6, tex(false, D2)),
                (7, tex(true, D2)),
                (8, tex(true, D2)),
                (9, tex(true, D2)),
                (10, tex(false, D2)),
                (11, tex(true, D2)),
                (
                    12,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                ),
            ],
        );
        let sight_layout = layout("sight", &[(5, uniform())]);
        let finish_layout = layout(
            "finish",
            &[(2, tex(true, D2)), (3, SAMPLER), (4, uniform())],
        );
        let contact_layout = layout("contact", &[(2, uniform())]);
        let bloom_layout = layout("bloom", &[(2, uniform()), (3, tex(true, D2)), (4, SAMPLER)]);
        let haze_layout = layout(
            "haze",
            &[
                (2, uniform()),
                (3, tex(true, wgpu::TextureViewDimension::D3)),
                (4, tex(true, D2)),
                (5, tex(true, D2)),
                (6, SAMPLER),
            ],
        );
        let pipeline = |label: &str,
                        modules: &[crate::shader::Module],
                        source: &str,
                        entry: &str,
                        layout: &wgpu::BindGroupLayout,
                        format: wgpu::TextureFormat| {
            let module = crate::shader::module(device, label, modules, source);
            let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some(label),
                bind_group_layouts: &[Some(frame_layout), Some(layout)],
                immediate_size: 0,
            });
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vs_fullscreen"),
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
                    targets: &[Some(format.into())],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        use crate::shader::{HAZE, Module, POST};
        let composite_pipeline = pipeline(
            "post",
            POST,
            include_str!("../shaders/post.wgsl"),
            "fs_main",
            &composite_layout,
            output_format,
        );
        let composite_display_pipeline = pipeline(
            "post to display",
            POST,
            include_str!("../shaders/post.wgsl"),
            "fs_main",
            &composite_layout,
            DISPLAY_FORMAT,
        );
        let sight_pipeline = pipeline(
            "fog of war sight",
            POST,
            include_str!("../shaders/post.wgsl"),
            "fs_sight",
            &sight_layout,
            SIGHT_FORMAT,
        );
        let finish_source = include_str!("../shaders/finish.wgsl");
        let finish_modules = &[Module::Color, Module::View];
        let fxaa_pipeline = pipeline(
            "fxaa",
            finish_modules,
            finish_source,
            "fs_fxaa",
            &finish_layout,
            DISPLAY_FORMAT,
        );
        let sharpen_pipeline = pipeline(
            "sharpen",
            finish_modules,
            finish_source,
            "fs_sharpen",
            &finish_layout,
            output_format,
        );
        let sharpen_display_pipeline = pipeline(
            "sharpen to display",
            finish_modules,
            finish_source,
            "fs_sharpen",
            &finish_layout,
            DISPLAY_FORMAT,
        );
        let upscale_pipeline = pipeline(
            "finish upscale",
            finish_modules,
            finish_source,
            "fs_upscale",
            &finish_layout,
            output_format,
        );
        let contact_pipeline = pipeline(
            "contact",
            &[Module::View],
            include_str!("../shaders/contact.wgsl"),
            "fs_main",
            &contact_layout,
            CONTACT_FORMAT,
        );
        let bloom_pipeline = pipeline(
            "bloom",
            &[Module::View],
            include_str!("../shaders/bloom.wgsl"),
            "fs_main",
            &bloom_layout,
            HDR_FORMAT,
        );
        let haze_source = include_str!("../shaders/haze.wgsl");
        let march_pipeline = pipeline(
            "haze march",
            HAZE,
            haze_source,
            "fs_march",
            &haze_layout,
            HDR_FORMAT,
        );
        let filter_pipeline = pipeline(
            "haze filter",
            HAZE,
            haze_source,
            "fs_filter",
            &haze_layout,
            HDR_FORMAT,
        );
        let buffer = |label, size: usize| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: size as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let linear_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("post linear"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let d2 = wgpu::TextureDimension::D2;
        let neutral = Neutral {
            white: texture_with(
                device,
                queue,
                "no contact",
                CONTACT_FORMAT,
                [1, 1, 1],
                d2,
                &[255],
                1,
            ),
            black: texture_with(
                device,
                queue,
                "no bloom",
                HDR_FORMAT,
                [1, 1, 1],
                d2,
                &[0; 8],
                8,
            ),
            // Half-float (0, 0, 0, 1): nothing scattered, everything transmitted.
            clear_air: texture_with(
                device,
                queue,
                "no haze",
                HDR_FORMAT,
                [1, 1, 1],
                d2,
                &[0, 0, 0, 0, 0, 0, 0, 0x3c],
                8,
            ),
        };
        let noise = texture_with(
            device,
            queue,
            "mist noise",
            wgpu::TextureFormat::R8Unorm,
            [NOISE_SIZE; 3],
            wgpu::TextureDimension::D3,
            &noise_volume(),
            1,
        );
        let openings = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("canopy openings"),
            size: wgpu::Extent3d {
                width: OPENINGS_SIZE,
                height: OPENINGS_SIZE,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: d2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let grade = Self::grade_texture(device, queue, grade);
        let fog_noise = texture_with(
            device,
            queue,
            "fog of war noise",
            wgpu::TextureFormat::Rgba8Unorm,
            [1, 1, 1],
            d2,
            &[128, 128, 128, 255],
            4,
        );
        let view_buffer = buffer("post view", std::mem::size_of::<ViewUniform>());
        let post_buffer = buffer("post", std::mem::size_of::<PostUniform>());
        let sight = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("fog of war sight"),
            size: wgpu::Extent3d {
                width: SIGHT_SIDE,
                height: SIGHT_SIDE,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: d2,
            format: SIGHT_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let sight_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("fog of war sight"),
            size: u64::from(SIGHT_SIDE * SIGHT_SIDE * 4),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let sight_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("fog of war sight"),
            layout: &sight_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: view_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&neutral.white),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: post_buffer.as_entire_binding(),
                },
            ],
        });
        let effects = [
            &neutral.white,
            &neutral.black,
            &neutral.black,
            &neutral.black,
            &neutral.clear_air,
            &fog_noise,
        ];
        let composite_group = Self::composite_bind(
            device,
            &composite_layout,
            &view_buffer,
            &post_buffer,
            targets,
            &grade,
            &linear_sampler,
            effects,
            &sight_buffer,
        );
        let mut stack = Self {
            composite_group,
            composite_layout,
            composite_pipeline,
            composite_display_pipeline,
            finish_layout,
            fxaa_pipeline,
            sharpen_pipeline,
            sharpen_display_pipeline,
            upscale_pipeline,
            finish_buffer: buffer("finish", std::mem::size_of::<FinishUniform>()),
            finish_wanted: false,
            finish: None,
            contact_layout,
            contact_pipeline,
            bloom_layout,
            bloom_pipeline,
            haze_layout,
            march_pipeline,
            filter_pipeline,
            view_buffer,
            post_buffer,
            contact_buffer: buffer("contact", 16),
            bloom_buffers: (0..BLOOM_LEVELS)
                .map(|_| buffer("bloom", std::mem::size_of::<BloomUniform>()))
                .collect(),
            haze_buffer: buffer("haze", std::mem::size_of::<HazeUniform>()),
            linear_sampler,
            grade,
            noise,
            fog_noise,
            sight,
            sight_buffer,
            sight_pipeline,
            sight_group,
            sight_side: std::cell::Cell::new(4),
            openings,
            neutral,
            features: FrameFeatures::default(),
            contact: None,
            bloom: Vec::new(),
            haze: None,
            haze_steps: 0,
            contact_group: None,
            bloom_groups: Vec::new(),
            haze_groups: None,
            bytes: 0,
        };
        stack.set_openings(queue, openings_data);
        stack
    }

    #[allow(clippy::too_many_arguments)]
    fn composite_bind(
        device: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
        view: &wgpu::Buffer,
        post: &wgpu::Buffer,
        targets: &Targets,
        grade: &wgpu::TextureView,
        sampler: &wgpu::Sampler,
        effects: [&wgpu::TextureView; 6],
        sight: &wgpu::Buffer,
    ) -> wgpu::BindGroup {
        let t = wgpu::BindingResource::TextureView;
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("post"),
            layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: view.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: t(&targets.linear_resolved),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: t(&targets.resolved),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: t(grade),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::Sampler(sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: post.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 6,
                    resource: t(effects[0]),
                },
                wgpu::BindGroupEntry {
                    binding: 7,
                    resource: t(effects[1]),
                },
                wgpu::BindGroupEntry {
                    binding: 8,
                    resource: t(effects[2]),
                },
                wgpu::BindGroupEntry {
                    binding: 9,
                    resource: t(effects[3]),
                },
                wgpu::BindGroupEntry {
                    binding: 10,
                    resource: t(effects[4]),
                },
                wgpu::BindGroupEntry {
                    binding: 11,
                    resource: t(effects[5]),
                },
                wgpu::BindGroupEntry {
                    binding: 12,
                    resource: sight.as_entire_binding(),
                },
            ],
        })
    }

    fn grade_texture(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        volume: &[u8],
    ) -> wgpu::TextureView {
        texture_with(
            device,
            queue,
            "grade",
            wgpu::TextureFormat::Rgba8Unorm,
            [GRADE_SIZE; 3],
            wgpu::TextureDimension::D3,
            volume,
            4,
        )
    }

    /// Replaces the baked grade (call `configure` afterwards).
    pub fn set_grade(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, volume: &[u8]) {
        self.grade = Self::grade_texture(device, queue, volume);
    }

    /// Replaces the noise at the edge of the Unreal model's fog of war: `size` RGBA8 texels,
    /// red and green read (call `configure` afterwards).
    pub fn set_fog_noise(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        size: [u32; 2],
        rgba: &[u8],
    ) {
        self.fog_noise = texture_with(
            device,
            queue,
            "fog of war noise",
            wgpu::TextureFormat::Rgba8Unorm,
            [size[0], size[1], 1],
            wgpu::TextureDimension::D2,
            rgba,
            4,
        );
    }

    pub fn set_openings(&mut self, queue: &wgpu::Queue, openings: &[u8]) {
        queue.write_texture(
            self.openings.as_image_copy(),
            openings,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(OPENINGS_SIZE),
                rows_per_image: None,
            },
            wgpu::Extent3d {
                width: OPENINGS_SIZE,
                height: OPENINGS_SIZE,
                depth_or_array_layers: 1,
            },
        );
    }

    /// Whether the Unreal model's finishing passes run (FXAA, then the sharpen), at the
    /// scene's own size (call `configure` afterwards).
    pub fn set_finish(&mut self, on: bool) {
        self.finish_wanted = on;
    }

    /// (Re)creates the effect targets for the scene targets and the effects that run,
    /// and every bind group.
    pub fn configure(
        &mut self,
        device: &wgpu::Device,
        targets: &Targets,
        features: FrameFeatures,
        haze: HazeQuality,
        output: [u32; 2],
    ) {
        self.features = features;
        let small = effect_size(targets.size);
        self.bytes = 0;
        self.contact = features
            .contact
            .then(|| target(device, "contact", CONTACT_FORMAT, small));
        self.bloom = if features.bloom {
            (0..BLOOM_LEVELS)
                .map(|i| target(device, "bloom", HDR_FORMAT, small.map(|v| (v >> i).max(1))))
                .collect()
        } else {
            Vec::new()
        };
        self.haze = if features.haze {
            haze.size(targets.size).map(|size| {
                (
                    target(device, "haze", HDR_FORMAT, size),
                    target(device, "haze filtered", HDR_FORMAT, size),
                )
            })
        } else {
            None
        };
        self.haze_steps = haze.spec().map_or(0, |s| s.1);
        self.finish = self.finish_wanted.then(|| {
            let display = target(device, "display", DISPLAY_FORMAT, targets.size);
            let antialiased = target(device, "antialiased", DISPLAY_FORMAT, targets.size);
            let group = |label, picture: &wgpu::TextureView| {
                device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some(label),
                    layout: &self.finish_layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: self.view_buffer.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::TextureView(&targets.linear_resolved),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: wgpu::BindingResource::TextureView(picture),
                        },
                        wgpu::BindGroupEntry {
                            binding: 3,
                            resource: wgpu::BindingResource::Sampler(&self.linear_sampler),
                        },
                        wgpu::BindGroupEntry {
                            binding: 4,
                            resource: self.finish_buffer.as_entire_binding(),
                        },
                    ],
                })
            };
            let upscale = (output != targets.size).then(|| {
                let sharpened = target(device, "sharpened", DISPLAY_FORMAT, targets.size);
                let upscale_group = group("finish upscale", &sharpened.view);
                (sharpened, upscale_group)
            });
            Finish {
                fxaa_group: group("fxaa", &display.view),
                sharpen_group: group("sharpen", &antialiased.view),
                display,
                antialiased,
                upscale,
            }
        });
        let px = |s: [u32; 2]| u64::from(s[0]) * u64::from(s[1]);
        self.bytes += self.finish.as_ref().map_or(0, |f| {
            px(f.display.size) * if f.upscale.is_some() { 12 } else { 8 }
        });
        self.bytes += self.contact.as_ref().map_or(0, |t| px(t.size));
        self.bytes += self.bloom.iter().map(|t| px(t.size) * 8).sum::<u64>();
        self.bytes += self.haze.as_ref().map_or(0, |t| px(t.0.size) * 16);

        let t = wgpu::BindingResource::TextureView;
        let view = self.view_buffer.as_entire_binding();
        let depth = || t(&targets.linear_resolved);
        self.contact_group = self.contact.as_ref().map(|_| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("contact"),
                layout: &self.contact_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: view.clone(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: depth(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: self.contact_buffer.as_entire_binding(),
                    },
                ],
            })
        });
        self.bloom_groups = (0..self.bloom.len())
            .map(|i| {
                let source = if i == 0 {
                    &targets.resolved
                } else {
                    &self.bloom[i - 1].view
                };
                device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("bloom"),
                    layout: &self.bloom_layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: view.clone(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: depth(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: self.bloom_buffers[i].as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 3,
                            resource: t(source),
                        },
                        wgpu::BindGroupEntry {
                            binding: 4,
                            resource: wgpu::BindingResource::Sampler(&self.linear_sampler),
                        },
                    ],
                })
            })
            .collect();
        let openings = self.openings.create_view(&Default::default());
        self.haze_groups = self.haze.as_ref().map(|(raw, _)| {
            let group = |input: &wgpu::TextureView| {
                let t = wgpu::BindingResource::TextureView;
                device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("haze"),
                    layout: &self.haze_layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: view.clone(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: depth(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: self.haze_buffer.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 3,
                            resource: t(&self.noise),
                        },
                        wgpu::BindGroupEntry {
                            binding: 4,
                            resource: t(&openings),
                        },
                        wgpu::BindGroupEntry {
                            binding: 5,
                            resource: t(input),
                        },
                        wgpu::BindGroupEntry {
                            binding: 6,
                            resource: wgpu::BindingResource::Sampler(&self.linear_sampler),
                        },
                    ],
                })
            };
            (group(&self.neutral.clear_air), group(&raw.view))
        });
        let n = &self.neutral;
        let effects = [
            self.contact.as_ref().map_or(&n.white, |c| &c.view),
            self.bloom.first().map_or(&n.black, |b| &b.view),
            self.bloom.get(1).map_or(&n.black, |b| &b.view),
            self.bloom.get(2).map_or(&n.black, |b| &b.view),
            self.haze.as_ref().map_or(&n.clear_air, |h| &h.1.view),
            &self.fog_noise,
        ];
        self.composite_group = Self::composite_bind(
            device,
            &self.composite_layout,
            &self.view_buffer,
            &self.post_buffer,
            targets,
            &self.grade,
            &self.linear_sampler,
            effects,
            &self.sight_buffer,
        );
    }

    /// Writes this frame's values.
    #[allow(clippy::too_many_arguments)]
    pub fn prepare(
        &self,
        queue: &impl crate::upload::Writes,
        camera: &CameraView,
        seconds: f32,
        scene: [u32; 2],
        output: [u32; 2],
        output_srgb: bool,
        look: &PostLook,
        grade: (f32, f32),
        quality: &Quality,
        sun: (Vec3, f32),
        exposure: f32,
        fog_of_war: Option<crate::environment::FogOfWarLook>,
        finish: Option<crate::environment::FinishLook>,
        fog_side: u32,
    ) {
        // the blurred sight: a texel a fog texel, up to its picture's side
        self.sight_side
            .set(fog_side.max(1).next_multiple_of(64).min(SIGHT_SIDE));
        let size = |s: [u32; 2]| {
            let (w, h) = (s[0] as f32, s[1] as f32);
            [w, h, 1.0 / w, 1.0 / h]
        };
        let forward = (camera.target - camera.eye).normalize_or_zero();
        let view = ViewUniform {
            inv_view_proj: camera.view_projection.inverse().to_cols_array_2d(),
            eye: [camera.eye.x, camera.eye.y, camera.eye.z, seconds],
            forward: [forward.x, forward.y, forward.z, 0.0],
            scene: size(scene),
            output: size(output),
            projection: [camera.projection.y_axis.y, 0.0, 0.0, 0.0],
        };
        queue.write_buffer(&self.view_buffer, 0, bytemuck::bytes_of(&view));
        let f = self.features;
        let small = self.contact.as_ref().map_or([1, 1], |c| c.size);
        let haze_size = self.haze.as_ref().map_or([1, 1], |h| h.0.size);
        let post = PostUniform {
            params: [
                grade.0,
                grade.1,
                // (under the finishing passes the composite writes display colour as it is)
                if output_srgb && self.finish.is_none() {
                    1.0
                } else {
                    0.0
                },
                if scene == output {
                    0.0
                } else {
                    quality.sharpen.clamp(0.0, 1.0)
                },
            ],
            effects: [
                if f.contact {
                    look.contact.strength
                } else {
                    0.0
                },
                if f.bloom { look.bloom.strength } else { 0.0 },
                if self.haze.is_some() { 1.0 } else { 0.0 },
                // The Unreal model's exposure and filmic curve; 0 keeps the old tone path.
                exposure,
            ],
            sizes: [
                small[0] as f32,
                small[1] as f32,
                haze_size[0] as f32,
                haze_size[1] as f32,
            ],
            fog_of_war: fog_of_war.map_or([0.0; 4], |f| {
                [f.color[0], f.color[1], f.color[2], f.ring.max(0.0)]
            }),
            fog_noise: [
                fog_of_war.map_or(0.0, |f| 1.0 / f.noise_tile.max(1e-3)),
                fog_of_war.map_or(1.0, |f| f.strength_multiplier),
                fog_of_war.map_or(0.0, |f| f.strength_sum),
                self.sight_side.get() as f32,
            ],
        };
        queue.write_buffer(&self.post_buffer, 0, bytemuck::bytes_of(&post));
        if self.finish.is_some() {
            let f = finish.unwrap_or(crate::environment::FinishLook {
                sharpen_intensity: 0.0,
                sharpen_clamp: 0.0,
                sharpen_relaxation: 0.0,
                sharpen_depth_threshold: 0.0,
            });
            let uniform = FinishUniform {
                sharpen: [
                    f.sharpen_intensity,
                    f.sharpen_clamp,
                    f.sharpen_relaxation,
                    f.sharpen_depth_threshold,
                ],
                output: [
                    if output_srgb { 1.0 } else { 0.0 },
                    if scene == output { 0.0 } else { 1.0 },
                    if scene == output {
                        0.0
                    } else {
                        quality.sharpen.clamp(0.0, 1.0)
                    },
                    0.0,
                ],
            };
            queue.write_buffer(&self.finish_buffer, 0, bytemuck::bytes_of(&uniform));
        }
        if f.contact {
            let c = &look.contact;
            queue.write_buffer(
                &self.contact_buffer,
                0,
                bytemuck::cast_slice(&[c.radius, c.bias, 0.0, 0.0]),
            );
        }
        if f.bloom {
            let b = &look.bloom;
            for (i, buffer) in self.bloom_buffers.iter().enumerate() {
                let source = if i == 0 {
                    scene
                } else {
                    self.bloom[i - 1].size
                };
                let uniform = BloomUniform {
                    params: [
                        b.threshold,
                        b.knee,
                        if i == 0 { 1.0 } else { b.radius * 2.0 },
                        if i == 0 { 1.0 } else { 0.0 },
                    ],
                    texel: [1.0 / source[0] as f32, 1.0 / source[1] as f32, 0.0, 0.0],
                };
                queue.write_buffer(buffer, 0, bytemuck::bytes_of(&uniform));
            }
        }
        if let Some((raw, _)) = &self.haze {
            let a = &look.atmosphere;
            let (sun_color, intensity) = sun;
            let tint = a.sun_tint.unwrap_or(DEFAULT_SHAFT_TINT).linear();
            let shaft = sun_color.lerp(Vec3::ONE, 0.6 * (intensity / 8.0).min(1.0))
                * tint
                * intensity.min(2.5);
            let fog = a.color.linear();
            let uniform = HazeUniform {
                fog: [fog.x, fog.y, fog.z, a.density],
                sun: [shaft.x, shaft.y, shaft.z, a.shaft_density],
                shape: [
                    a.base_height,
                    a.height_falloff,
                    a.sun_strength,
                    self.haze_steps as f32,
                ],
                noise: [
                    a.noise_scale,
                    a.noise_strength,
                    a.drift_speed,
                    a.overhead_strength,
                ],
                wind: [
                    a.wind[0],
                    a.wind[1],
                    1.0 / raw.size[0] as f32,
                    1.0 / raw.size[1] as f32,
                ],
                beam: match a.shaft_elevation {
                    Some(e) => [e.to_radians().sin(), 1.0, 0.0, 0.0],
                    None => [0.0; 4],
                },
            };
            queue.write_buffer(&self.haze_buffer, 0, bytemuck::bytes_of(&uniform));
        }
    }

    pub fn encode_contact(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        frame: &wgpu::BindGroup,
        timestamps: Option<wgpu::RenderPassTimestampWrites<'_>>,
    ) -> u32 {
        let (Some(target), Some(group)) = (&self.contact, &self.contact_group) else {
            return 0;
        };
        draw_fullscreen(
            encoder,
            "contact",
            &target.view,
            timestamps,
            &self.contact_pipeline,
            frame,
            group,
        );
        1
    }

    pub fn encode_bloom(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        frame: &wgpu::BindGroup,
        timestamps: Option<wgpu::RenderPassTimestampWrites<'_>>,
    ) -> u32 {
        let n = self.bloom.len();
        for (i, (target, group)) in self.bloom.iter().zip(&self.bloom_groups).enumerate() {
            draw_fullscreen(
                encoder,
                "bloom",
                &target.view,
                part_of(&timestamps, i, n),
                &self.bloom_pipeline,
                frame,
                group,
            );
        }
        n as u32
    }

    pub fn encode_haze(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        frame: &wgpu::BindGroup,
        timestamps: Option<wgpu::RenderPassTimestampWrites<'_>>,
    ) -> u32 {
        let (Some((raw, filtered)), Some((march, filter))) = (&self.haze, &self.haze_groups) else {
            return 0;
        };
        draw_fullscreen(
            encoder,
            "haze march",
            &raw.view,
            part_of(&timestamps, 0, 2),
            &self.march_pipeline,
            frame,
            march,
        );
        draw_fullscreen(
            encoder,
            "haze filter",
            &filtered.view,
            part_of(&timestamps, 1, 2),
            &self.filter_pipeline,
            frame,
            filter,
        );
        2
    }

    /// The fog of war's edge blur into its picture, before `encode_final` (with the Unreal
    /// model's fog of war only).
    pub fn encode_sight(&self, encoder: &mut wgpu::CommandEncoder, frame: &wgpu::BindGroup) {
        let side = self.sight_side.get();
        let view = self
            .sight
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut rp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("fog of war sight"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::WHITE),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        rp.set_viewport(0.0, 0.0, side as f32, side as f32, 0.0, 1.0);
        rp.set_scissor_rect(0, 0, side, side);
        rp.set_pipeline(&self.sight_pipeline);
        rp.set_bind_group(0, frame, &[]);
        rp.set_bind_group(1, &self.sight_group, &[]);
        rp.draw(0..3, 0..1);
        drop(rp);
        // rows of `side` texels, as the composite reads them
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &self.sight,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &self.sight_buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(side * 4),
                    rows_per_image: Some(side),
                },
            },
            wgpu::Extent3d {
                width: side,
                height: side,
                depth_or_array_layers: 1,
            },
        );
    }

    /// The final pass into `output`, then `then`'s draws over it in the same pass.
    pub fn encode_final(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        frame: &wgpu::BindGroup,
        output: &wgpu::TextureView,
        timestamps: Option<wgpu::RenderPassTimestampWrites<'_>>,
        then: impl FnOnce(&mut wgpu::RenderPass<'_>) -> u32,
    ) -> u32 {
        let Some(finish) = &self.finish else {
            return 1 + draw_fullscreen_then(
                encoder,
                "post",
                output,
                timestamps,
                &self.composite_pipeline,
                frame,
                &self.composite_group,
                then,
            );
        };
        // The tone mapper's picture, Unreal's FXAA over it, then the sharpen into the output.
        draw_fullscreen(
            encoder,
            "post",
            &finish.display.view,
            part_of(&timestamps, 0, 3),
            &self.composite_display_pipeline,
            frame,
            &self.composite_group,
        );
        draw_fullscreen(
            encoder,
            "fxaa",
            &finish.antialiased.view,
            part_of(&timestamps, 1, 3),
            &self.fxaa_pipeline,
            frame,
            &finish.fxaa_group,
        );
        let Some((sharpened, upscale_group)) = &finish.upscale else {
            return 3 + draw_fullscreen_then(
                encoder,
                "sharpen",
                output,
                part_of(&timestamps, 2, 3),
                &self.sharpen_pipeline,
                frame,
                &finish.sharpen_group,
                then,
            );
        };
        // Below the output's size: sharpened at the scene's size, then up to the output.
        draw_fullscreen(
            encoder,
            "sharpen",
            &sharpened.view,
            part_of(&timestamps, 2, 4),
            &self.sharpen_display_pipeline,
            frame,
            &finish.sharpen_group,
        );
        4 + draw_fullscreen_then(
            encoder,
            "upscale",
            output,
            part_of(&timestamps, 3, 4),
            &self.upscale_pipeline,
            frame,
            upscale_group,
            then,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mist_noise_is_the_old_lattice() {
        let noise = noise_volume();
        assert_eq!(noise.len(), 32 * 32 * 32);
        // (0, 0, 0): a = b = c = 0 → d = 0 → fract(0) = 0.
        assert_eq!(noise[0], 0);
        // Spread over the whole range.
        let mean = noise.iter().map(|&v| f64::from(v)).sum::<f64>() / noise.len() as f64;
        assert!((100.0..155.0).contains(&mean), "{mean}");
    }
}
