//! A map's weather (`shaders/motes.wgsl`): snow drifting down, rain streaking through the
//! view and fireflies wandering over the ground, as many and as coloured as the weather's
//! motes say (`canopy_content::look::WeatherFile`). They are generated on the GPU from the
//! instance index in fields that follow the camera and wrap around it, so they need no
//! buffers beyond one uniform. Render only.

use crate::{camera::CameraView, targets};
use bytemuck::{Pod, Zeroable};
use canopy_content::look::{Mote, MoteKind};
use glam::Vec3;
use wgpu::util::DeviceExt;

/// Half size of the weather's field round the camera's target (metres).
const FIELD: f32 = 110.0;
/// Height of the snow and rain above the camera's target (metres).
const WEATHER_HEIGHT: f32 = 60.0;
/// Fireflies: their field's share of the weather field (they gather round what the
/// camera looks at), how high over the ground they wander (metres) and how bright they
/// glow (into the HDR target, so bloom haloes them).
const FIREFLY_FIELD: f32 = 0.7;
const FIREFLY_HEIGHT: f32 = 4.0;
const FIREFLY_BRIGHTNESS: f32 = 6.0;

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct MotesUniform {
    // xyz: the fields' centre (below the camera's target); w: seconds
    centre: [f32; 4],
    right: [f32; 4],
    up: [f32; 4],
    // x snow, y rain, z the field's half size, w its height
    weather: [f32; 4],
    // rgb: the light falling on snow and rain (linear)
    weather_color: [f32; 4],
    // x firefly count, y the field's half size, z its height, w brightness
    fireflies: [f32; 4],
    // rgb: the snow's and the rain's tint, the fireflies' glow (linear)
    snow_color: [f32; 4],
    rain_color: [f32; 4],
    firefly_color: [f32; 4],
}

/// Each kind's count and colour (none: zero).
#[derive(Debug, Clone, Copy, Default)]
struct Kinds {
    snow: (u32, [f32; 3]),
    rain: (u32, [f32; 3]),
    fireflies: (u32, [f32; 3]),
}

impl Kinds {
    fn of(motes: &[Mote]) -> Self {
        let mut out = Self::default();
        for m in motes {
            let slot = match m.kind {
                MoteKind::Snow => &mut out.snow,
                MoteKind::Rain => &mut out.rain,
                MoteKind::Fireflies => &mut out.fireflies,
            };
            *slot = (m.count, m.color);
        }
        out
    }
}

fn rgb(c: [f32; 3]) -> [f32; 4] {
    [c[0], c[1], c[2], 0.0]
}

pub struct MotesGpu {
    config: Kinds,
    buffer: wgpu::Buffer,
    group: wgpu::BindGroup,
    snow: wgpu::RenderPipeline,
    rain: wgpu::RenderPipeline,
    fireflies: wgpu::RenderPipeline,
    pub bytes: u64,
}

impl MotesGpu {
    pub fn new(
        device: &wgpu::Device,
        motes: &[Mote],
        frame_layout: &wgpu::BindGroupLayout,
    ) -> Self {
        let _span = tracing::info_span!("motes_upload").entered();
        let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("motes"),
            contents: bytemuck::bytes_of(&MotesUniform::zeroed()),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("motes"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("motes"),
            layout: &layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: buffer.as_entire_binding(),
            }],
        });
        let module = crate::shader::module(
            device,
            "motes",
            crate::shader::LIT,
            include_str!("../shaders/motes.wgsl"),
        );
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("motes"),
            bind_group_layouts: &[Some(frame_layout), Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = |vs: &str, fs: &str, blend: wgpu::BlendState| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("motes"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some(vs),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: Some(targets::scene_depth(false)),
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets: &targets::forward_targets(Some(blend), false),
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let additive = wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent::OVER,
        };
        Self {
            config: Kinds::of(motes),
            buffer,
            group,
            snow: pipeline("vs_snow", "fs_weather", wgpu::BlendState::ALPHA_BLENDING),
            rain: pipeline("vs_rain", "fs_weather", wgpu::BlendState::ALPHA_BLENDING),
            fireflies: pipeline("vs_firefly", "fs_firefly", additive),
            bytes: std::mem::size_of::<MotesUniform>() as u64,
        }
    }

    /// This frame's fields around `camera`; `weather_light` is the linear colour of the
    /// light falling on snow and rain.
    pub fn prepare(
        &mut self,
        queue: &impl crate::upload::Writes,
        camera: &CameraView,
        seconds: f32,
        weather_light: Vec3,
    ) {
        let forward = (camera.target - camera.eye).normalize_or_zero();
        let right = forward.cross(Vec3::Y).normalize_or(Vec3::X);
        let up = right.cross(forward).normalize_or(Vec3::Y);
        let c = &self.config;
        let uniform = MotesUniform {
            centre: [
                camera.target.x,
                camera.target.y - 4.0,
                camera.target.z,
                seconds,
            ],
            right: [right.x, right.y, right.z, 0.0],
            up: [up.x, up.y, up.z, 0.0],
            weather: [c.snow.0 as f32, c.rain.0 as f32, FIELD, WEATHER_HEIGHT],
            weather_color: [weather_light.x, weather_light.y, weather_light.z, 0.0],
            fireflies: [
                c.fireflies.0 as f32,
                FIELD * FIREFLY_FIELD,
                FIREFLY_HEIGHT,
                FIREFLY_BRIGHTNESS,
            ],
            snow_color: rgb(c.snow.1),
            rain_color: rgb(c.rain.1),
            firefly_color: rgb(c.fireflies.1),
        };
        queue.write_buffer(&self.buffer, 0, bytemuck::bytes_of(&uniform));
    }

    /// The map's snow and rain (blended over the scene) and fireflies (additive); returns
    /// the draw count.
    pub fn draw_weather(&self, pass: &mut wgpu::RenderPass<'_>, frame: &wgpu::BindGroup) -> u32 {
        let mut draws = 0;
        for (count, pipeline) in [
            (self.config.snow.0, &self.snow),
            (self.config.rain.0, &self.rain),
            (self.config.fireflies.0, &self.fireflies),
        ] {
            if count == 0 {
                continue;
            }
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, frame, &[]);
            pass.set_bind_group(1, &self.group, &[]);
            pass.draw(0..6, 0..count);
            draws += 1;
        }
        draws
    }
}
