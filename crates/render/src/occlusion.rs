//! Unreal's screen-space ambient occlusion under the Unreal lighting model
//! (`shaders/occlusion.wgsl`): a prepass of what the forward pass will shade (its shading
//! normal and view depth), their three occlusion levels as compute passes, and the result
//! written a pixel a word into the frame's volume buffer ([`crate::shade::ShadeGpu`]), where
//! `screen_occlusion` (frame.wgsl) reads it while surfaces are lit.

use crate::camera::CameraView;

/// The prepass's normal: 10 bits a component, as Unreal's normal buffer.
pub const NORMAL_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgb10a2Unorm;
/// The prepass's view depth, in world units.
pub const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::R32Float;
const ZBUFFER_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
/// What the prepass's depth is cleared to: nothing there.
const NOTHING: f32 = 1.0e6;
/// Unreal's centimetres to a world unit (a metre).
const CENTIMETRES: f32 = 100.0;

/// Unreal's ambient occlusion settings (its post-process volume's), as the occlusion passes
/// take them. Its quality picks the levels and the sample set: above 70 three levels (quarter,
/// half, the picture's own), else two; above 75 six directions at the picture's own level,
/// else three (the lower levels always take six).
#[derive(Debug, Clone, Copy, PartialEq, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Settings {
    pub intensity: f32,
    /// Its radius, in the 400ths of the depth Unreal counts it in.
    pub radius: f32,
    pub power: f32,
    pub bias: f32,
    /// Centimetres.
    pub fade_distance: f32,
    pub fade_radius: f32,
    pub mip_blend: f32,
    pub mip_scale: f32,
    pub mip_threshold: f32,
    /// Unreal's quality, 0 to 100, already capped by the player's setting.
    #[serde(default = "full_quality")]
    pub quality: f32,
}

fn full_quality() -> f32 {
    100.0
}

/// The colour targets of the prepass's pipelines.
pub fn targets() -> [Option<wgpu::ColorTargetState>; 2] {
    [NORMAL_FORMAT, DEPTH_FORMAT].map(|format| {
        Some(wgpu::ColorTargetState {
            format,
            blend: None,
            write_mask: wgpu::ColorWrites::ALL,
        })
    })
}

/// The depth state of the prepass's pipelines (reverse z, as the scene's).
pub fn depth_state() -> wgpu::DepthStencilState {
    wgpu::DepthStencilState {
        format: ZBUFFER_FORMAT,
        depth_write_enabled: Some(true),
        depth_compare: Some(wgpu::CompareFunction::Greater),
        stencil: wgpu::StencilState::default(),
        bias: wgpu::DepthBiasState::default(),
    }
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Params {
    right: [f32; 4],
    up: [f32; 4],
    forward: [f32; 4],
    view: [f32; 4],
    look: [f32; 4],
    radius: [f32; 4],
    fade: [f32; 4],
    place: [u32; 4],
}

/// The occlusion's textures, pipelines and bind groups for one scene size.
pub struct OcclusionGpu {
    pub size: [u32; 2],
    normal: wgpu::TextureView,
    depth: wgpu::TextureView,
    zbuffer: wgpu::TextureView,
    params: wgpu::Buffer,
    /// Each step: its pipeline, bind group and the texels it covers.
    steps: Vec<(wgpu::ComputePipeline, wgpu::BindGroup, [u32; 2])>,
    /// Whether the quarter level is built (Unreal's quality above 70).
    pub three_levels: bool,
}

enum Slot<'a> {
    Uniform(&'a wgpu::Buffer),
    Read(&'a wgpu::TextureView),
    Write(&'a wgpu::TextureView, wgpu::TextureFormat),
    Result(&'a wgpu::Buffer),
}

impl OcclusionGpu {
    /// `result`: the buffer the last step writes into (the frame's volume buffer).
    pub fn new(
        device: &wgpu::Device,
        size: [u32; 2],
        result: &wgpu::Buffer,
        three_levels: bool,
    ) -> Self {
        let half = [size[0].div_ceil(2), size[1].div_ceil(2)];
        let quarter = [half[0].div_ceil(2), half[1].div_ceil(2)];
        let texture = |label, [width, height]: [u32; 2], format, usage| {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d {
                        width,
                        height,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage,
                    view_formats: &[],
                })
                .create_view(&Default::default())
        };
        let drawn = wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING;
        let computed = wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING;
        let r32 = wgpu::TextureFormat::R32Float;
        let half_float = wgpu::TextureFormat::Rgba16Float;
        let normal = texture("occlusion normal", size, NORMAL_FORMAT, drawn);
        let depth = texture("occlusion depth", size, DEPTH_FORMAT, drawn);
        let zbuffer = texture(
            "occlusion z",
            size,
            ZBUFFER_FORMAT,
            wgpu::TextureUsages::RENDER_ATTACHMENT,
        );
        let farthest = texture("occlusion farthest", half, r32, computed);
        let setup_half = texture("occlusion setup half", half, half_float, computed);
        let setup_quarter = texture("occlusion setup quarter", quarter, half_float, computed);
        let open_quarter = texture("occlusion quarter", quarter, r32, computed);
        let open_half = texture("occlusion half", half, r32, computed);
        let params = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("occlusion"),
            size: size_of::<Params>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let module = crate::shader::module(
            device,
            "occlusion",
            &[],
            include_str!("../shaders/occlusion.wgsl"),
        );
        let step = |entry: &str, slots: &[(u32, Slot<'_>)], texels: [u32; 2]| {
            let layout_entries: Vec<wgpu::BindGroupLayoutEntry> = slots
                .iter()
                .map(|(binding, slot)| wgpu::BindGroupLayoutEntry {
                    binding: *binding,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: match slot {
                        Slot::Uniform(_) => wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        Slot::Read(_) => wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: false },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        Slot::Write(_, format) => wgpu::BindingType::StorageTexture {
                            access: wgpu::StorageTextureAccess::WriteOnly,
                            format: *format,
                            view_dimension: wgpu::TextureViewDimension::D2,
                        },
                        Slot::Result(_) => wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Storage { read_only: false },
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                    },
                    count: None,
                })
                .collect();
            let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some(entry),
                entries: &layout_entries,
            });
            let entries: Vec<wgpu::BindGroupEntry<'_>> = slots
                .iter()
                .map(|(binding, slot)| wgpu::BindGroupEntry {
                    binding: *binding,
                    resource: match slot {
                        Slot::Uniform(buffer) | Slot::Result(buffer) => buffer.as_entire_binding(),
                        Slot::Read(view) | Slot::Write(view, _) => {
                            wgpu::BindingResource::TextureView(view)
                        }
                    },
                })
                .collect();
            let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(entry),
                layout: &layout,
                entries: &entries,
            });
            let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some(entry),
                bind_group_layouts: &[Some(&layout)],
                immediate_size: 0,
            });
            let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(entry),
                layout: Some(&pipeline_layout),
                module: &module,
                entry_point: Some(entry),
                compilation_options: Default::default(),
                cache: None,
            });
            (pipeline, group, texels)
        };
        use Slot::{Read, Result, Uniform, Write};
        let mut steps = vec![step(
            "cs_setup_half",
            &[
                (0, Uniform(&params)),
                (1, Read(&normal)),
                (2, Read(&depth)),
                (4, Write(&farthest, r32)),
                (6, Write(&setup_half, half_float)),
            ],
            half,
        )];
        if three_levels {
            steps.push(step(
                "cs_setup_quarter",
                &[
                    (0, Uniform(&params)),
                    (5, Read(&setup_half)),
                    (8, Write(&setup_quarter, half_float)),
                ],
                quarter,
            ));
            steps.push(step(
                "cs_quarter",
                &[
                    (0, Uniform(&params)),
                    (3, Read(&farthest)),
                    (7, Read(&setup_quarter)),
                    (10, Write(&open_quarter, r32)),
                ],
                quarter,
            ));
            steps.push(step(
                "cs_half",
                &[
                    (0, Uniform(&params)),
                    (3, Read(&farthest)),
                    (5, Read(&setup_half)),
                    (7, Read(&setup_quarter)),
                    (9, Read(&open_quarter)),
                    (12, Write(&open_half, r32)),
                ],
                half,
            ));
        } else {
            steps.push(step(
                "cs_half_alone",
                &[
                    (0, Uniform(&params)),
                    (3, Read(&farthest)),
                    (5, Read(&setup_half)),
                    (12, Write(&open_half, r32)),
                ],
                half,
            ));
        }
        steps.push(step(
            "cs_full",
            &[
                (0, Uniform(&params)),
                (1, Read(&normal)),
                (2, Read(&depth)),
                (3, Read(&farthest)),
                (5, Read(&setup_half)),
                (11, Read(&open_half)),
                (13, Result(result)),
            ],
            size,
        ));
        Self {
            size,
            normal,
            depth,
            zbuffer,
            params,
            steps,
            three_levels,
        }
    }

    /// The prepass: record what the forward pass will shade into it (`fs_occlusion`
    /// fragments: the shading normal and the view depth).
    /// `scene_depth`: the scene's own depth (one sample a pixel) to draw into and keep, so
    /// the forward pass shades only what the prepass left visible, as Unreal's prepass
    /// serves its base pass; none: a depth of its own.
    pub fn prepass<'a>(
        &'a self,
        encoder: &'a mut wgpu::CommandEncoder,
        scene_depth: Option<&'a wgpu::TextureView>,
    ) -> wgpu::RenderPass<'a> {
        let cleared = |r: f64, g: f64, b: f64| wgpu::Operations {
            load: wgpu::LoadOp::Clear(wgpu::Color { r, g, b, a: 1.0 }),
            store: wgpu::StoreOp::Store,
        };
        encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("occlusion prepass"),
            color_attachments: &[
                Some(wgpu::RenderPassColorAttachment {
                    view: &self.normal,
                    depth_slice: None,
                    resolve_target: None,
                    ops: cleared(0.5, 1.0, 0.5),
                }),
                Some(wgpu::RenderPassColorAttachment {
                    view: &self.depth,
                    depth_slice: None,
                    resolve_target: None,
                    ops: cleared(f64::from(NOTHING), 0.0, 0.0),
                }),
            ],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: scene_depth.unwrap_or(&self.zbuffer),
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(0.0),
                    store: if scene_depth.is_some() {
                        wgpu::StoreOp::Store
                    } else {
                        wgpu::StoreOp::Discard
                    },
                }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        })
    }

    /// The occlusion steps after the prepass. `first`: where the result starts in the result
    /// buffer, in words.
    pub fn compute(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        queue: &wgpu::Queue,
        camera: &CameraView,
        settings: &Settings,
        first: u32,
    ) {
        // Unreal's GetSSAOShaderParameters: the radius is in 400ths of the depth, grows with
        // each level by the mip scale and is quartered for the levels' sum.
        let radius =
            |scale: f32| settings.radius / 400.0 * settings.mip_scale.powf(scale.log2()) / 4.0;
        let fade_radius = settings.fade_radius.max(1.0);
        let view = camera.view;
        let row = |i: usize, sign: f32| {
            let r = view.row(i);
            [r.x * sign, r.y * sign, r.z * sign, 0.0]
        };
        let tan_half_x = (camera.fov_y * 0.5).tan() * camera.aspect;
        let params = Params {
            right: row(0, 1.0),
            up: row(1, 1.0),
            // the view looks along −z
            forward: row(2, -1.0),
            view: [
                1.0 / tan_half_x,
                camera.aspect,
                CENTIMETRES,
                settings.mip_threshold,
            ],
            look: [
                settings.power,
                settings.bias / 1000.0,
                settings.intensity,
                settings.mip_blend,
            ],
            radius: [radius(1.0), radius(2.0), radius(4.0), 1.0 / fade_radius],
            fade: [
                -(settings.fade_distance - fade_radius) / fade_radius,
                NOTHING * CENTIMETRES * 0.5,
                0.0,
                0.0,
            ],
            place: [
                first,
                self.size[0],
                if settings.quality > 75.0 { 6 } else { 3 },
                0,
            ],
        };
        queue.write_buffer(&self.params, 0, bytemuck::bytes_of(&params));
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("occlusion"),
            timestamp_writes: None,
        });
        for (pipeline, group, texels) in &self.steps {
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, group, &[]);
            pass.dispatch_workgroups(texels[0].div_ceil(8), texels[1].div_ceil(8), 1);
        }
    }
}
