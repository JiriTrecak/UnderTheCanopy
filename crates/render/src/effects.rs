//! Effects on the GPU (renderer §4.8): the effect graphs' particles (D113,
//! [`crate::graph_fx`]), their textures, and the effect lights the caller passes with
//! them. Effect models are live models ([`crate::actors::ActorInstance::tint`]); sounds
//! belong to `canopy-audio`.
//!
//! Effects draw in their own pass after the forward pass, into the resolved scene colour
//! without a depth attachment: every fragment reads the scene's linear depth instead, so
//! sprites hide behind surfaces and fade softly where they meet them (soft particles).
//! Every part blends premultiplied (`one, one − src alpha`) with its own additivity: 1
//! adds light, 0 covers what is behind, anything between does both.

use crate::{device::GpuFeatures, frame::PointLight, texture};
use anyhow::Context;
use bytemuck::{Pod, Zeroable};

/// Effect lights at once (old `EffectLights`: a fixed pool of 4; 8 since buildings light
/// their work, D65).
pub const MAX_EFFECT_LIGHTS: usize = 8;

/// Everything the effects draw in one frame.
#[derive(Debug, Clone, Default)]
pub struct EffectFrame {
    /// At most [`MAX_EFFECT_LIGHTS`] are used.
    pub lights: Vec<PointLight>,
    /// Effect graph layers to simulate and draw (D113).
    pub graph: crate::graph_fx::GraphFrame,
}

impl EffectFrame {
    pub fn clear(&mut self) {
        self.lights.clear();
        self.graph.clear();
    }

    pub fn is_empty(&self) -> bool {
        self.graph.draws.is_empty()
    }
}

/// Counts of the latest frame.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct EffectStats {
    /// Simulation steps run (one per layer instance and fixed step).
    pub steps: u32,
    /// Particle slots the draws cover (drawn or hidden).
    pub particles: u32,
    pub lights: u32,
    pub draws: u32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct ViewUniform {
    right: [f32; 4],
    up: [f32; 4],
}

pub struct EffectsGpu {
    depth_layout: wgpu::BindGroupLayout,
    /// One bind group per texture slot (white where none is loaded), copied from
    /// `loader`'s slots.
    textures: Vec<wgpu::BindGroup>,
    /// The slots' revision `textures` copies.
    revision: Option<u64>,
    loader: EffectTextureLoader,
    white: wgpu::BindGroup,
    view: wgpu::Buffer,
    /// The scene's linear depth ([`EffectsGpu::bind_depth`]): with the water's surface,
    /// and as it stood under the water.
    depth: Option<[wgpu::BindGroup; 2]>,
    pub stats: EffectStats,
    /// Bytes of texture memory.
    pub bytes: u64,
    /// Effect graph particles (D113).
    pub graphs: crate::graph_fx::GraphFx,
}

impl EffectsGpu {
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        features: GpuFeatures,
        frame_layout: &wgpu::BindGroupLayout,
    ) -> Self {
        let frag = wgpu::ShaderStages::FRAGMENT;
        let texture_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("effect texture"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: frag,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: frag,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let scene_texture = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: frag,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: false },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        // The scene's linear depth, and a copy of its colour (what distortion bends).
        let depth_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("effect depth"),
            entries: &[scene_texture(0), scene_texture(1)],
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("effects"),
            // Ribbons tile their texture down their length; sprites fall to black at
            // their edges, so wrapping never shows.
            address_mode_u: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        let white_view = texture::solid(
            device,
            queue,
            "effect white",
            wgpu::TextureFormat::Rgba8Unorm,
            [255; 4],
        )
        .create_view(&Default::default());
        let white = texture_group(device, &texture_layout, &white_view, &sampler);
        let view = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("effect view"),
            size: std::mem::size_of::<ViewUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let graphs = crate::graph_fx::GraphFx::new(
            device,
            frame_layout,
            &texture_layout,
            &depth_layout,
            &view,
        );
        Self {
            depth_layout,
            loader: EffectTextureLoader {
                device: device.clone(),
                queue: queue.clone(),
                features,
                layout: texture_layout,
                sampler,
                white: white.clone(),
                slots: Default::default(),
            },
            textures: Vec::new(),
            revision: None,
            white,
            view,
            depth: None,
            stats: EffectStats::default(),
            bytes: 0,
            graphs,
        }
    }

    /// Binds the scene's resolved linear depth (`targets::Targets::linear`), the same
    /// depth as it stood before the water drew (`Targets::linear_copy`), and the copy of
    /// its colour distortion reads (`Targets::scene_copy`); again whenever the targets
    /// are remade.
    pub fn bind_depth(
        &mut self,
        device: &wgpu::Device,
        linear_depth: &wgpu::TextureView,
        under_water: &wgpu::TextureView,
        scene_copy: &wgpu::TextureView,
    ) {
        let group = |depth: &wgpu::TextureView| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("effect depth"),
                layout: &self.depth_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(depth),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(scene_copy),
                    },
                ],
            })
        };
        self.depth = Some([group(linear_depth), group(under_water)]);
    }

    /// Loads the effect textures by pack entry name; draws refer to them by position.
    /// A texture the pack lacks draws white (warned).
    pub fn load_textures(&mut self, pack: &canopy_assets::Pack, names: &[String]) {
        self.loader.load(pack, names, None);
        self.sync_textures();
    }

    /// Loads the textures of `names` that `wanted` marks and are not loaded yet; the
    /// others draw white until they are.
    pub fn load_textures_of(
        &mut self,
        pack: &canopy_assets::Pack,
        names: &[String],
        wanted: &[bool],
    ) {
        self.loader.load(pack, names, Some(wanted));
        self.sync_textures();
    }

    /// What loads effect textures on other threads (a match's loader).
    pub fn texture_loader(&self) -> EffectTextureLoader {
        self.loader.clone()
    }

    /// Takes the textures loaders loaded since the last call.
    pub fn sync_textures(&mut self) {
        let slots = self.loader.slots.lock().unwrap_or_else(|e| e.into_inner());
        if self.revision == Some(slots.revision) {
            return;
        }
        self.revision = Some(slots.revision);
        self.textures = slots
            .groups
            .iter()
            .map(|g| g.clone().unwrap_or_else(|| self.white.clone()))
            .collect();
        self.bytes = slots.bytes;
    }

    /// Uploads a frame's graph steps and draws and the camera the sprites face.
    pub fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &impl crate::upload::Writes,
        frame: &EffectFrame,
        camera: &crate::CameraView,
    ) {
        let inverse = camera.view.inverse();
        let view = ViewUniform {
            right: inverse.x_axis.to_array(),
            up: inverse.y_axis.to_array(),
        };
        queue.write_buffer(&self.view, 0, bytemuck::bytes_of(&view));
        self.graphs.prepare(device, queue, &frame.graph);
        self.stats = EffectStats {
            steps: frame.graph.steps.len() as u32,
            particles: frame.graph.draws.iter().map(|d| d.particles).sum(),
            lights: frame.lights.len().min(MAX_EFFECT_LIGHTS) as u32,
            draws: frame.graph.draws.len() as u32,
        };
    }

    /// Whether the latest prepared frame draws anything (the effects pass is skipped
    /// otherwise).
    pub fn has_draws(&self) -> bool {
        self.graphs.has_draws()
    }

    /// Draws the effects (in their own pass over the resolved scene colour, after the
    /// forward pass). With `water` drawn this frame, effects meet the scene under its
    /// surface: the water is clear, and a spell on a river's bed shows through it
    /// instead of fading out against the surface above it.
    pub fn draw(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        frame: &wgpu::BindGroup,
        water: bool,
    ) -> u32 {
        let Some(depth) = &self.depth else { return 0 };
        if !self.has_draws() {
            return 0;
        }
        pass.set_bind_group(0, frame, &[]);
        pass.set_bind_group(3, &depth[usize::from(water)], &[]);
        let textures = |t: Option<u32>| {
            t.and_then(|t| self.textures.get(t as usize))
                .unwrap_or(&self.white)
        };
        // What bends the scene reads a copy of it taken before any effect drew.
        self.graphs.draw(pass, true, textures) + self.graphs.draw(pass, false, textures)
    }
}

/// The effect textures by slot ([`EffectTextureLoader`]).
#[derive(Default)]
struct TextureSlots {
    /// The pack (its inputs digest) and names the slots hold.
    key: Option<([u8; 32], Vec<String>)>,
    /// Each slot's bind group once loaded (white when the pack lacks it).
    groups: Vec<Option<wgpu::BindGroup>>,
    bytes: u64,
    /// Bumped by every change.
    revision: u64,
}

/// Loads effect textures into the slots draws refer to, on any thread: a match's loader
/// uploads the textures its effects sample while the loading screen shows, and the
/// renderer takes them ([`EffectsGpu::sync_textures`]).
#[derive(Clone)]
pub struct EffectTextureLoader {
    device: wgpu::Device,
    queue: wgpu::Queue,
    features: GpuFeatures,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    white: wgpu::BindGroup,
    slots: std::sync::Arc<std::sync::Mutex<TextureSlots>>,
}

impl EffectTextureLoader {
    /// Loads the textures of `names` (in slot order) that `wanted` marks (every one when
    /// `None`) and are not loaded yet. Other names than the slots hold (another pack or
    /// table) start the slots afresh. Returns how many it uploaded.
    pub fn load(
        &self,
        pack: &canopy_assets::Pack,
        names: &[String],
        wanted: Option<&[bool]>,
    ) -> usize {
        let mut slots = self.slots.lock().unwrap_or_else(|e| e.into_inner());
        let key = (pack.header().inputs_digest, names.to_vec());
        if slots.key.as_ref() != Some(&key) {
            slots.key = Some(key);
            slots.groups = vec![None; names.len()];
            slots.bytes = 0;
            slots.revision += 1;
        }
        let todo: Vec<usize> = (0..names.len())
            .filter(|&i| slots.groups[i].is_none())
            .filter(|&i| wanted.is_none_or(|w| w.get(i).copied().unwrap_or(false)))
            .collect();
        if todo.is_empty() {
            return 0;
        }
        let _span = tracing::info_span!("effect_textures", count = todo.len()).entered();
        let list: Vec<&str> = todo.iter().map(|&i| names[i].as_str()).collect();
        let uploads = texture::upload_all(&self.device, &self.queue, self.features, pack, &list);
        for (&i, loaded) in todo.iter().zip(uploads) {
            let group = match loaded.with_context(|| names[i].clone()) {
                Ok((texture, bytes)) => {
                    slots.bytes += bytes;
                    let view = texture.create_view(&Default::default());
                    texture_group(&self.device, &self.layout, &view, &self.sampler)
                }
                Err(error) => {
                    tracing::warn!("effect texture not shown: {error:#}");
                    self.white.clone()
                }
            };
            slots.groups[i] = Some(group);
        }
        slots.revision += 1;
        todo.len()
    }
}

fn texture_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    view: &wgpu::TextureView,
    sampler: &wgpu::Sampler,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("effect texture"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
        ],
    })
}
