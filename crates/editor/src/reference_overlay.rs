//! A reference picture laid over a map viewport's picture (docs/editor.md, the block
//! editor's reference overlay): the stage draws the scene, then this pass blends the
//! picture over it in place, in display values, as normal blend, difference or the
//! picture's outlines. The viewport is letterboxed to the picture's aspect, so the picture
//! covers exactly the rendered area.

use std::sync::Arc;

/// How the picture is laid over the scene.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Blend {
    /// The picture over the scene at the opacity.
    #[default]
    Normal,
    /// |scene − picture|: black where they agree.
    Difference,
    /// The picture's edges alone, drawn over the scene.
    Outlines,
}

impl Blend {
    pub const ALL: [Blend; 3] = [Blend::Normal, Blend::Difference, Blend::Outlines];

    pub fn name(self) -> &'static str {
        match self {
            Blend::Normal => "Normal",
            Blend::Difference => "Difference",
            Blend::Outlines => "Outlines",
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Blend::Normal => "normal",
            Blend::Difference => "difference",
            Blend::Outlines => "outlines",
        }
    }

    pub fn parse(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|b| b.id() == id)
    }

    fn code(self) -> u32 {
        match self {
            Blend::Normal => 0,
            Blend::Difference => 1,
            Blend::Outlines => 2,
        }
    }
}

/// A decoded picture: RGBA8 display values, and a key that changes with its contents.
#[derive(Debug)]
pub struct Picture {
    pub key: u64,
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

/// The longest side a picture keeps (larger ones are scaled down when loaded).
const LONGEST: u32 = 2560;

impl Picture {
    /// Reads a PNG, JPEG or WebP file.
    pub fn load(path: &std::path::Path, key: u64) -> Result<Self, String> {
        let image = image::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let image = if image.width().max(image.height()) > LONGEST {
            image.resize(LONGEST, LONGEST, image::imageops::FilterType::Triangle)
        } else {
            image
        };
        let rgba = image.to_rgba8();
        Ok(Self {
            key,
            width: rgba.width(),
            height: rgba.height(),
            pixels: rgba.into_raw(),
        })
    }

    pub fn aspect(&self) -> f32 {
        self.width as f32 / self.height.max(1) as f32
    }
}

/// What a scene shot lays over its picture.
#[derive(Debug, Clone)]
pub struct Overlay {
    pub picture: Arc<Picture>,
    pub opacity: f32,
    pub blend: Blend,
}

/// The pass's GPU state: the pipeline, the picture's texture, a copy of the scene.
pub struct Composite {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    params: wgpu::Buffer,
    picture: Option<(u64, wgpu::TextureView)>,
    scene: Option<([u32; 2], wgpu::Texture, wgpu::TextureView)>,
    group: Option<wgpu::BindGroup>,
}

const SHADER: &str = r#"
struct Params {
    opacity: f32,
    mode: u32,
    texel: vec2<f32>,
};

@group(0) @binding(0) var<uniform> params: Params;
@group(0) @binding(1) var scene: texture_2d<f32>;
@group(0) @binding(2) var picture: texture_2d<f32>;
@group(0) @binding(3) var picture_sampler: sampler;

struct Out {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> Out {
    let p = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    var out: Out;
    out.position = vec4<f32>(p * 2.0 - 1.0, 0.0, 1.0);
    out.uv = vec2<f32>(p.x, 1.0 - p.y);
    return out;
}

fn luma(uv: vec2<f32>) -> f32 {
    let c = textureSampleLevel(picture, picture_sampler, uv, 0.0).rgb;
    return dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
}

@fragment
fn fs_main(in: Out) -> @location(0) vec4<f32> {
    let s = textureLoad(scene, vec2<i32>(in.position.xy), 0).rgb;
    let r = textureSampleLevel(picture, picture_sampler, in.uv, 0.0).rgb;
    var c = s;
    if params.mode == 0u {
        c = mix(s, r, params.opacity);
    } else if params.mode == 1u {
        c = mix(s, abs(s - r), params.opacity);
    } else {
        // Sobel on the picture's luminance, a pixel of the view apart.
        let t = params.texel;
        let tl = luma(in.uv + vec2<f32>(-t.x, -t.y));
        let tc = luma(in.uv + vec2<f32>(0.0, -t.y));
        let tr = luma(in.uv + vec2<f32>(t.x, -t.y));
        let ml = luma(in.uv + vec2<f32>(-t.x, 0.0));
        let mr = luma(in.uv + vec2<f32>(t.x, 0.0));
        let bl = luma(in.uv + vec2<f32>(-t.x, t.y));
        let bc = luma(in.uv + vec2<f32>(0.0, t.y));
        let br = luma(in.uv + vec2<f32>(t.x, t.y));
        let gx = (tr + 2.0 * mr + br) - (tl + 2.0 * ml + bl);
        let gy = (bl + 2.0 * bc + br) - (tl + 2.0 * tc + tr);
        let edge = smoothstep(0.12, 0.45, length(vec2<f32>(gx, gy)));
        c = mix(s, vec3<f32>(1.0, 0.2, 0.85), edge * params.opacity);
    }
    return vec4<f32>(c, 1.0);
}
"#;

impl Composite {
    /// The pass for targets of `format` (the stage's plain view of its picture).
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("reference overlay"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let frag = wgpu::ShaderStages::FRAGMENT;
        let texture = |binding, filterable| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: frag,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("reference overlay"),
            entries: &[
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
                texture(1, false),
                texture(2, true),
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: frag,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("reference overlay"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("reference overlay"),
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
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(format.into())],
            }),
            multiview_mask: None,
            cache: None,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("reference overlay"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let params = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("reference overlay"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self {
            pipeline,
            layout,
            sampler,
            params,
            picture: None,
            scene: None,
            group: None,
        }
    }

    /// Lays `overlay` over `target` (`size`, drawn through `shown`, a plain view whose
    /// format the pass was made for).
    pub fn apply(
        &mut self,
        gpu: &canopy_render::Gpu,
        target: &wgpu::Texture,
        shown: &wgpu::TextureView,
        size: [u32; 2],
        overlay: &Overlay,
    ) {
        let _span = tracing::info_span!("reference_overlay").entered();
        let device = &gpu.device;
        let picture = &overlay.picture;
        if self.picture.as_ref().map(|p| p.0) != Some(picture.key) {
            let extent = wgpu::Extent3d {
                width: picture.width.max(1),
                height: picture.height.max(1),
                depth_or_array_layers: 1,
            };
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("reference picture"),
                size: extent,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            gpu.queue.write_texture(
                texture.as_image_copy(),
                &picture.pixels,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(picture.width * 4),
                    rows_per_image: Some(picture.height),
                },
                extent,
            );
            self.picture = Some((picture.key, texture.create_view(&Default::default())));
            self.group = None;
        }
        if self.scene.as_ref().map(|s| s.0) != Some(size) {
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("reference scene copy"),
                size: wgpu::Extent3d {
                    width: size[0],
                    height: size[1],
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: target.format(),
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[target.format().remove_srgb_suffix()],
            });
            let view = texture.create_view(&wgpu::TextureViewDescriptor {
                format: Some(target.format().remove_srgb_suffix()),
                ..Default::default()
            });
            self.scene = Some((size, texture, view));
            self.group = None;
        }
        let (Some((_, picture_view)), Some((_, scene, scene_view))) = (&self.picture, &self.scene)
        else {
            return;
        };
        if self.group.is_none() {
            self.group = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("reference overlay"),
                layout: &self.layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: self.params.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(scene_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(picture_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::Sampler(&self.sampler),
                    },
                ],
            }));
        }
        let Some(group) = &self.group else { return };
        let mut params = [0u8; 16];
        params[0..4].copy_from_slice(&overlay.opacity.clamp(0.0, 1.0).to_le_bytes());
        params[4..8].copy_from_slice(&overlay.blend.code().to_le_bytes());
        params[8..12].copy_from_slice(&(1.0 / size[0].max(1) as f32).to_le_bytes());
        params[12..16].copy_from_slice(&(1.0 / size[1].max(1) as f32).to_le_bytes());
        gpu.queue.write_buffer(&self.params, 0, &params);
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("reference overlay"),
        });
        encoder.copy_texture_to_texture(
            target.as_image_copy(),
            scene.as_image_copy(),
            wgpu::Extent3d {
                width: size[0],
                height: size[1],
                depth_or_array_layers: 1,
            },
        );
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("reference overlay"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: shown,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, group, &[]);
            pass.draw(0..3, 0..1);
        }
        gpu.queue.submit([encoder.finish()]);
    }
}
