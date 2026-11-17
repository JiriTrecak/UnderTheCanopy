//! The painted backdrop of the forest beyond the map (`shaders/backdrop.wgsl`): rings of
//! painted trunk cards standing around the map at growing distances, each one deeper in
//! the forest's shade, a canopy ceiling of painted leaf cut-outs overhead, and the sky
//! behind its gaps. Everything painted is flat colour: the atmosphere lights it, so it
//! follows the day, the night and any atmosphere's colours. Like the forest's limbs and
//! leaves it only shows as the camera looks towards the horizon (`view_fade`), so the RTS
//! view never draws it. Render only.

use crate::{device::GpuFeatures, targets, texture};
use anyhow::{Context, Result};
use bytemuck::{Pod, Zeroable};
use wgpu::util::DeviceExt;

/// Quads per side of the canopy and of the sky dome (around, up): the shader builds them
/// from the vertex index.
const CANOPY_QUADS: u32 = 48;
const SKY_QUADS: [u32; 2] = [48, 16];

/// One ring of painted trunks around the map: single trunk cards, each a variant of the
/// ring's painting (its variants side by side), at its own place, width and depth.
#[derive(Debug, Clone, PartialEq)]
pub struct BackdropRing {
    /// Pack texture: the trunks side by side, flat colour, transparent around them.
    pub texture: String,
    pub variants: u32,
    /// World units beyond the map's corners (the ring circles them; negative cuts through
    /// the frame's corners, never nearer than the map's sides).
    pub distance: f32,
    /// Trunks around the ring, their width (world units at the foot; the height follows
    /// the painting), how much widths vary (0–1) and how far trunks stray in and out.
    pub count: u32,
    pub width: f32,
    pub spread: f32,
    pub jitter: f32,
    /// Their foot above the ground.
    pub base: f32,
    /// How deep in the forest's shade the ring stands (0–1), and its brightness.
    pub depth: f32,
    pub light: f32,
    /// Picks this ring's layout.
    pub seed: u32,
}

/// Most canopy layers (the haze's light shafts look through each).
pub const CANOPY_LAYERS: usize = 4;

/// The canopy overhead: layers of one painting at different heights, scales and turns,
/// so the leaves read as volume.
#[derive(Debug, Clone, PartialEq)]
pub struct BackdropCanopy {
    /// Pack texture: leaf clumps seen from below, flat colour, transparent in the gaps.
    pub texture: String,
    /// Metres the layers bend down at their rim, beyond the map, and their brightness.
    pub droop: f32,
    pub light: f32,
    pub layers: Vec<CanopyLayer>,
    /// Its clearings through every layer: grid spacing, hole size (world units) and the
    /// share of cells with one (0: none).
    pub holes: [f32; 3],
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CanopyLayer {
    /// World units above the ground, and of one repeat of the painting.
    pub height: f32,
    pub scale: f32,
    /// The painting's turn (radians) and shift (in repeats), so layers never line up.
    pub turn: f32,
    pub offset: [f32; 2],
    /// How deep in shade its far rim lies (0–1).
    pub depth: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BackdropDesc {
    pub rings: Vec<BackdropRing>,
    pub canopy: Option<BackdropCanopy>,
    /// Linear albedo of the deep forest the rings sink into.
    pub shade: [f32; 3],
    /// Brightness of the sky in the canopy's gaps.
    pub sky: f32,
}

impl Default for BackdropDesc {
    fn default() -> Self {
        Self {
            rings: Vec::new(),
            canopy: None,
            shade: [0.02, 0.025, 0.015],
            sky: 1.0,
        }
    }
}

impl BackdropDesc {
    pub fn is_empty(&self) -> bool {
        self.rings.is_empty() && self.canopy.is_none()
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct LayerUniform {
    // centre x, z, radius (canopy: half extent), foot (canopy: height)
    place: [f32; 4],
    // ring: trunks, variants, width, depth; canopy: 0, 1 / scale, cos and sin of its turn
    shape: [f32; 4],
    // rgb deep shade albedo, light
    shade: [f32; 4],
    // ring: spread, jitter, seed, the height trunks reach at least; canopy: droop, depth,
    // offset x, z; sky: 0, brightness
    extra: [f32; 4],
    // canopy: its clearings' spacing, size, share; ring: the canopy's lowest layer, half
    // extent and droop (0 without a canopy)
    holes: [f32; 4],
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Sky,
    Ring,
    Ceiling,
}

/// The canopy as the haze's light shafts see it: its painting (alpha: leaves), its droop
/// and layer count, where it hangs (centre x, z, half extent, the map's half size), and
/// each layer's height, 1 / scale, cos and sin of its turn, and offset.
pub struct CanopySource {
    pub view: wgpu::TextureView,
    pub droop: f32,
    pub holes: [f32; 3],
    pub place: [f32; 4],
    pub layers: Vec<([f32; 4], [f32; 2])>,
}

struct Layer {
    group: wgpu::BindGroup,
    kind: Kind,
    vertices: u32,
}

/// The backdrop's GPU resources: one draw per layer.
pub struct BackdropGpu {
    layers: Vec<Layer>,
    canopy: Option<CanopySource>,
    pipelines: [wgpu::RenderPipeline; 3],
    pub bytes: u64,
}

impl BackdropGpu {
    /// `frame` is the forest's frame uniform (view fade, haze, daylight, sun).
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        features: GpuFeatures,
        pack: &canopy_assets::Pack,
        desc: &BackdropDesc,
        map_size: f32,
        frame: &wgpu::Buffer,
        frame_layout: &wgpu::BindGroupLayout,
    ) -> Result<Self> {
        let _span = tracing::info_span!("backdrop_upload").entered();
        let vf = wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT;
        let uniform = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: vf,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("backdrop"),
            entries: &[
                uniform(0),
                uniform(1),
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: vf,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: vf,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let sampler = |label, v| {
            device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some(label),
                address_mode_u: wgpu::AddressMode::Repeat,
                address_mode_v: v,
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                mipmap_filter: wgpu::MipmapFilterMode::Linear,
                anisotropy_clamp: 8,
                ..Default::default()
            })
        };
        let ring_sampler = sampler("backdrop ring", wgpu::AddressMode::ClampToEdge);
        let ceiling_sampler = sampler("backdrop ceiling", wgpu::AddressMode::Repeat);
        let module = crate::shader::module(
            device,
            "backdrop",
            crate::shader::LIT,
            include_str!("../shaders/backdrop.wgsl"),
        );
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("backdrop"),
            bind_group_layouts: &[Some(frame_layout), Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = |vertex: &str, fragment: &str, topology| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("backdrop"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some(vertex),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: wgpu::PrimitiveState {
                    topology,
                    cull_mode: None,
                    ..Default::default()
                },
                depth_stencil: Some(targets::scene_depth(true)),
                // Painted edges are soft: coverage from alpha, without sorting.
                multisample: targets::scene_multisample(true),
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(fragment),
                    compilation_options: Default::default(),
                    targets: &targets::forward_targets(None, true),
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let pipelines = [
            pipeline("vs_sky", "fs_sky", wgpu::PrimitiveTopology::TriangleList),
            pipeline("vs_ring", "fs_ring", wgpu::PrimitiveTopology::TriangleList),
            pipeline(
                "vs_ceiling",
                "fs_ceiling",
                wgpu::PrimitiveTopology::TriangleList,
            ),
        ];

        // The rings circle the map's corners; the ceiling reaches past the farthest ring.
        let centre = map_size * 0.5;
        let corner = centre * std::f32::consts::SQRT_2;
        // A ring never comes nearer than the map's sides.
        let radius = |distance: f32| (corner + distance).max(centre + 8.0);
        let white = texture::solid(
            device,
            queue,
            "backdrop sky",
            wgpu::TextureFormat::Rgba8UnormSrgb,
            [255; 4],
        )
        .create_view(&Default::default());
        let mut bytes = 0u64;
        let mut load = |name: &str| -> Result<wgpu::TextureView> {
            let t = pack
                .texture(name)
                .with_context(|| format!("backdrop: {name}"))?;
            bytes += t.meta.mips.iter().map(|m| u64::from(m.len)).sum::<u64>();
            Ok(texture::upload(device, queue, features, &t).create_view(&Default::default()))
        };
        let make = |view: &wgpu::TextureView,
                    uniform: LayerUniform,
                    sampler: &wgpu::Sampler|
         -> wgpu::BindGroup {
            let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("backdrop layer"),
                contents: bytemuck::bytes_of(&uniform),
                usage: wgpu::BufferUsages::UNIFORM,
            });
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("backdrop layer"),
                layout: &layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: frame.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: buffer.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::Sampler(sampler),
                    },
                ],
            })
        };
        let shade = |light| [desc.shade[0], desc.shade[1], desc.shade[2], light];
        let mut layers = vec![Layer {
            group: make(
                &white,
                LayerUniform {
                    place: [centre, centre, 0.0, 0.0],
                    shape: [0.0; 4],
                    shade: shade(1.0),
                    extra: [0.0, desc.sky, 0.0, 0.0],
                    holes: [0.0; 4],
                },
                &ring_sampler,
            ),
            kind: Kind::Sky,
            vertices: SKY_QUADS[0] * SKY_QUADS[1] * 6,
        }];
        let farthest = desc.rings.iter().map(|r| r.distance).fold(0.0, f32::max);
        // Far past the farthest ring, where its droop brings it down to the ground: a
        // closed dome, no edge against the sky.
        let extent = radius(farthest) + 1500.0;
        // Where the trunks rise into the canopy's shade: its lowest layer, its droop.
        let under = desc.canopy.as_ref().map_or([0.0; 4], |c| {
            let lowest = c.layers.iter().map(|l| l.height).fold(f32::MAX, f32::min);
            [lowest, extent, c.droop, 0.0]
        });
        // Every trunk rises far past the highest canopy layer, so no top shows through it.
        let reach = desc.canopy.as_ref().map_or(0.0, |c| {
            c.layers.iter().map(|l| l.height).fold(0.0, f32::max) + 300.0
        });
        for r in &desc.rings {
            let uniform = LayerUniform {
                place: [centre, centre, radius(r.distance), r.base],
                shape: [r.count as f32, r.variants.max(1) as f32, r.width, r.depth],
                shade: shade(r.light),
                extra: [r.spread, r.jitter, r.seed as f32, reach],
                holes: under,
            };
            layers.push(Layer {
                group: make(&load(&r.texture)?, uniform, &ring_sampler),
                kind: Kind::Ring,
                vertices: r.count * 6,
            });
        }
        let mut canopy = None;
        if let Some(c) = &desc.canopy {
            let view = load(&c.texture)?;
            let mut shafts = Vec::new();
            // Highest first: the nearer, lower layers cover it.
            let mut ordered: Vec<&CanopyLayer> = c.layers.iter().take(CANOPY_LAYERS).collect();
            ordered.sort_by(|a, b| b.height.total_cmp(&a.height));
            for l in ordered {
                let (sin, cos) = l.turn.sin_cos();
                let inv = 1.0 / l.scale.max(1.0);
                layers.push(Layer {
                    group: make(
                        &view,
                        LayerUniform {
                            place: [centre, centre, extent, l.height],
                            shape: [0.0, inv, cos, sin],
                            shade: shade(c.light),
                            extra: [c.droop, l.depth, l.offset[0], l.offset[1]],
                            holes: [c.holes[0], c.holes[1], c.holes[2], 0.0],
                        },
                        &ceiling_sampler,
                    ),
                    kind: Kind::Ceiling,
                    vertices: CANOPY_QUADS * CANOPY_QUADS * 6,
                });
                shafts.push(([l.height, inv, cos, sin], l.offset));
            }
            canopy = Some(CanopySource {
                view,
                droop: c.droop,
                holes: c.holes,
                place: [centre, centre, extent, centre],
                layers: shafts,
            });
        }
        Ok(Self {
            layers,
            canopy,
            pipelines,
            bytes,
        })
    }

    pub fn draw<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>) -> u32 {
        for layer in &self.layers {
            let pipeline = match layer.kind {
                Kind::Sky => 0,
                Kind::Ring => 1,
                Kind::Ceiling => 2,
            };
            pass.set_pipeline(&self.pipelines[pipeline]);
            pass.set_bind_group(1, &layer.group, &[]);
            pass.draw(0..layer.vertices, 0..1);
        }
        self.layers.len() as u32
    }

    /// The canopy for the haze's light shafts, when there is one.
    pub fn canopy(&self) -> Option<&CanopySource> {
        self.canopy.as_ref()
    }
}
