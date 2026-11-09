//! The water's mirror (D126): each frame, after the effects, the finished scene is
//! copied at half size with its view depth in alpha, and filtered down into a chain of
//! smaller levels. The next frame's water finds where its reflected rays meet the walls
//! over it (`banks_seen`, `water.wgsl`), projects that point with the last frame's
//! camera, and reads the wall's real colour there: from a sharp level where the ray ran
//! short (rock at the waterline) to blurrier ones the farther it ran up the wall. Where
//! the point was hidden or off screen (the depth says something else was there) the
//! profile's bank colour stands in.

use crate::targets::{HDR_FORMAT, Targets};

/// Levels of the chain: half size down to a sixteenth of the scene.
pub const LEVELS: u32 = 4;

pub struct Mirror {
    build: wgpu::RenderPipeline,
    down: wgpu::RenderPipeline,
    build_layout: wgpu::BindGroupLayout,
    down_layout: wgpu::BindGroupLayout,
    /// The water's group 2: the whole chain.
    pub layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    bound: Option<Bound>,
}

/// What depends on the scene's targets.
struct Bound {
    levels: Vec<wgpu::TextureView>,
    build_group: wgpu::BindGroup,
    down_groups: Vec<wgpu::BindGroup>,
    group: wgpu::BindGroup,
    size: [u32; 2],
}

/// The water's group 2 layout: the mirror chain.
pub fn layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("water mirror"),
        entries: &[wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        }],
    })
}

impl Mirror {
    pub fn new(device: &wgpu::Device, targets: &Targets) -> Self {
        let texture = |binding, filterable| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let build_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("mirror build"),
            entries: &[texture(0, false), texture(1, false)],
        });
        let down_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("mirror down"),
            entries: &[
                texture(2, true),
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let module = crate::shader::module(
            device,
            "mirror",
            &[],
            include_str!("../../shaders/mirror.wgsl"),
        );
        let pipeline = |layout: &wgpu::BindGroupLayout, entry: &str| {
            let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("mirror"),
                bind_group_layouts: &[Some(layout)],
                immediate_size: 0,
            });
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("mirror"),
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
                        format: HDR_FORMAT,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let build = pipeline(&build_layout, "fs_build");
        let down = pipeline(&down_layout, "fs_down");
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("mirror"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let mut mirror = Self {
            build,
            down,
            build_layout,
            down_layout,
            layout: layout(device),
            sampler,
            bound: None,
        };
        mirror.bind(device, targets);
        mirror
    }

    /// Makes the chain for `targets` (after they were made anew).
    pub fn bind(&mut self, device: &wgpu::Device, targets: &Targets) {
        let size = [
            (targets.size[0] / 2).max(1 << LEVELS),
            (targets.size[1] / 2).max(1 << LEVELS),
        ];
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("water mirror"),
            size: wgpu::Extent3d {
                width: size[0],
                height: size[1],
                depth_or_array_layers: 1,
            },
            mip_level_count: LEVELS,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: HDR_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let levels: Vec<wgpu::TextureView> = (0..LEVELS)
            .map(|level| {
                texture.create_view(&wgpu::TextureViewDescriptor {
                    base_mip_level: level,
                    mip_level_count: Some(1),
                    ..Default::default()
                })
            })
            .collect();
        let build_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("mirror build"),
            layout: &self.build_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&targets.resolved),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&targets.linear_resolved),
                },
            ],
        });
        let down_groups = levels[..levels.len() - 1]
            .iter()
            .map(|larger| {
                device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("mirror down"),
                    layout: &self.down_layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: wgpu::BindingResource::TextureView(larger),
                        },
                        wgpu::BindGroupEntry {
                            binding: 3,
                            resource: wgpu::BindingResource::Sampler(&self.sampler),
                        },
                    ],
                })
            })
            .collect();
        let whole = texture.create_view(&Default::default());
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("water mirror"),
            layout: &self.layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&whole),
            }],
        });
        self.bound = Some(Bound {
            levels,
            build_group,
            down_groups,
            group,
            size,
        });
    }

    /// The water's group 2.
    pub fn group(&self) -> Option<&wgpu::BindGroup> {
        self.bound.as_ref().map(|b| &b.group)
    }

    /// Bytes of GPU memory (the chain).
    pub fn bytes(&self) -> u64 {
        self.bound.as_ref().map_or(0, |b| {
            (0..LEVELS)
                .map(|l| {
                    u64::from((b.size[0] >> l).max(1)) * u64::from((b.size[1] >> l).max(1)) * 8
                })
                .sum()
        })
    }

    /// Copies the finished scene into the chain and filters it down.
    pub fn encode(&self, encoder: &mut wgpu::CommandEncoder) -> u32 {
        let Some(bound) = &self.bound else {
            return 0;
        };
        let _span = tracing::trace_span!("water_mirror").entered();
        for (level, view) in bound.levels.iter().enumerate() {
            let mut rp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("water mirror"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            if level == 0 {
                rp.set_pipeline(&self.build);
                rp.set_bind_group(0, &bound.build_group, &[]);
            } else {
                rp.set_pipeline(&self.down);
                rp.set_bind_group(0, &bound.down_groups[level - 1], &[]);
            }
            rp.draw(0..3, 0..1);
        }
        LEVELS
    }
}
