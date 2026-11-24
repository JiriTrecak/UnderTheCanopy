//! Post effects and the final pass (renderer §4.1, step 9): bloom down a mip chain, then
//! one pass that upscales the scene from the render scale, lays the fog of war over its
//! light, adds the bloom and tone maps and grades it; with the atmosphere's `finish`, FXAA
//! and a sharpen after it (`shaders/finish.wgsl`).
//!
//! Every effect reads the scene colour and linear depth of the forward pass. Which effects
//! run is the frame graph's decision (atmosphere × quality); bloom that does not run has no
//! target and its slots in the final pass bind a neutral 1×1 texture.

use crate::{
    camera::CameraView,
    environment::GRADE_SIZE,
    graph::FrameFeatures,
    quality::Quality,
    targets::{HDR_FORMAT, Targets},
};
use bytemuck::{Pod, Zeroable};
use canopy_content::look::Bloom;

const BLOOM_LEVELS: usize = 4;
/// The tone mapper's picture under the finishing passes: display colour with a luma in
/// alpha, 8 bits a channel as Unreal's.
const DISPLAY_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// What a frame's post effects take.
pub struct PostFrame<'a> {
    pub camera: &'a CameraView,
    pub seconds: f32,
    /// The scene's and the output's sizes, and whether the output encodes sRGB.
    pub scene: [u32; 2],
    pub output: [u32; 2],
    pub output_srgb: bool,
    pub bloom: &'a Bloom,
    pub vignette: f32,
    pub quality: &'a Quality,
    pub exposure: f32,
    /// The atmosphere's fog of war, when the viewer has one.
    pub fog_of_war: Option<canopy_content::look::FogOfWarLook>,
    pub finish: Option<canopy_content::look::FinishLook>,
    /// Cells per side of the fog of war.
    pub fog_side: u32,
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
    /// x: vignette, y: exposure, z: 1 when the output view encodes sRGB, w: sharpening.
    params: [f32; 4],
    /// x: bloom strength.
    effects: [f32; 4],
    /// The fog of war: its colour; w: metres between the rings of its edge's blur (0: none).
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
    bloom_layout: wgpu::BindGroupLayout,
    bloom_pipeline: wgpu::RenderPipeline,
    view_buffer: wgpu::Buffer,
    post_buffer: wgpu::Buffer,
    bloom_buffers: Vec<wgpu::Buffer>,
    linear_sampler: wgpu::Sampler,
    grade: wgpu::TextureView,
    /// The drifting noise at the edge of the fog of war (red and green); a flat half until
    /// one is set.
    fog_noise: wgpu::TextureView,
    /// The fog of war's edge blur, drawn once a frame (`encode_sight`): its picture, its
    /// pipeline and group, and the texels across it drawn.
    sight: wgpu::Texture,
    sight_buffer: wgpu::Buffer,
    sight_pipeline: wgpu::RenderPipeline,
    sight_group: wgpu::BindGroup,
    sight_side: std::cell::Cell<u32>,
    neutral: Neutral,
    features: FrameFeatures,
    bloom: Vec<Target>,
    composite_group: wgpu::BindGroup,
    bloom_groups: Vec<wgpu::BindGroup>,
    /// Bytes of the effect targets.
    pub bytes: u64,
}

/// The side of the blurred sight's picture (the fog of war's edge,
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
                (7, tex(true, D2)),
                (8, tex(true, D2)),
                (9, tex(true, D2)),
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
        let bloom_layout = layout("bloom", &[(2, uniform()), (3, tex(true, D2)), (4, SAMPLER)]);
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
        use crate::shader::{Module, POST};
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
        let bloom_pipeline = pipeline(
            "bloom",
            &[Module::View],
            include_str!("../shaders/bloom.wgsl"),
            "fs_main",
            &bloom_layout,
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
                "white",
                wgpu::TextureFormat::R8Unorm,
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
        };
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
        let effects = [&neutral.black, &neutral.black, &neutral.black, &fog_noise];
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
        Self {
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
            bloom_layout,
            bloom_pipeline,
            view_buffer,
            post_buffer,
            bloom_buffers: (0..BLOOM_LEVELS)
                .map(|_| buffer("bloom", std::mem::size_of::<BloomUniform>()))
                .collect(),
            linear_sampler,
            grade,
            fog_noise,
            sight,
            sight_buffer,
            sight_pipeline,
            sight_group,
            sight_side: std::cell::Cell::new(4),
            neutral,
            features: FrameFeatures::default(),
            bloom: Vec::new(),
            bloom_groups: Vec::new(),
            bytes: 0,
        }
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
        effects: [&wgpu::TextureView; 4],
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
                    resource: t(&targets.linear),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: t(&targets.color),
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
                    binding: 7,
                    resource: t(effects[0]),
                },
                wgpu::BindGroupEntry {
                    binding: 8,
                    resource: t(effects[1]),
                },
                wgpu::BindGroupEntry {
                    binding: 9,
                    resource: t(effects[2]),
                },
                wgpu::BindGroupEntry {
                    binding: 11,
                    resource: t(effects[3]),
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

    /// Replaces the noise at the edge of the fog of war: `size` RGBA8 texels,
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

    /// Whether the finishing passes run (FXAA, then the sharpen), at the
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
        output: [u32; 2],
    ) {
        self.features = features;
        self.bytes = 0;
        self.bloom = if features.bloom {
            (0..BLOOM_LEVELS)
                // half the scene's size and down by halves: every level a proper 2x step of
                // the one before, so small highlights neither flicker nor block (Unreal's chain)
                .map(|i| {
                    target(
                        device,
                        "bloom",
                        HDR_FORMAT,
                        targets.size.map(|v| (v >> (i + 1)).max(1)),
                    )
                })
                .collect()
        } else {
            Vec::new()
        };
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
                            resource: wgpu::BindingResource::TextureView(&targets.linear),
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
        self.bytes += self.bloom.iter().map(|t| px(t.size) * 8).sum::<u64>();

        let t = wgpu::BindingResource::TextureView;
        let view = self.view_buffer.as_entire_binding();
        let depth = || t(&targets.linear);
        self.bloom_groups = (0..self.bloom.len())
            .map(|i| {
                let source = if i == 0 {
                    &targets.color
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
        let n = &self.neutral;
        let effects = [
            self.bloom.get(1).map_or(&n.black, |b| &b.view),
            self.bloom.get(2).map_or(&n.black, |b| &b.view),
            self.bloom.get(3).map_or(&n.black, |b| &b.view),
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
    pub fn prepare(&self, queue: &impl crate::upload::Writes, frame: &PostFrame<'_>) {
        let &PostFrame {
            camera,
            seconds,
            scene,
            output,
            output_srgb,
            bloom,
            vignette,
            quality,
            exposure,
            fog_of_war,
            finish,
            fog_side,
        } = frame;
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
        let post = PostUniform {
            params: [
                vignette,
                exposure,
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
            effects: [if f.bloom { bloom.strength } else { 0.0 }, 0.0, 0.0, 0.0],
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
            let f = finish.unwrap_or(canopy_content::look::FinishLook {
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
        if f.bloom {
            let b = bloom;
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
                        if i == 0 { 1.0 } else { b.radius },
                        if i == 0 { 1.0 } else { 0.0 },
                    ],
                    texel: [1.0 / source[0] as f32, 1.0 / source[1] as f32, 0.0, 0.0],
                };
                queue.write_buffer(buffer, 0, bytemuck::bytes_of(&uniform));
            }
        }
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

    /// The fog of war's edge blur into its picture, before `encode_final` (when the
    /// atmosphere has a fog of war).
    pub fn encode_sight(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        frame: &wgpu::BindGroup,
        timestamps: Option<wgpu::RenderPassTimestampWrites<'_>>,
    ) {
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
            timestamp_writes: timestamps,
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
