//! Materials shared by every model pass (statics and actors): the group-1 layout, one
//! uniform and bind group per cooked material, the texture cache and the pipeline variant
//! a material needs. The WGSL side is `shaders/lib/material.wgsl`.

use crate::{device::GpuFeatures, statics::Glow, texture};
use anyhow::{Context, Result};
use bytemuck::{Pod, Zeroable};
use canopy_assets::{AlphaMode, Material, Pack, VertexColor};
use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
};
use wgpu::util::DeviceExt;

/// How a material uses its vertex colours (`flags[0]`).
pub(crate) const VERTEX_TINT: u32 = 1;
pub(crate) const VERTEX_OCCLUSION: u32 = 2;

pub(crate) const FLAG_TEAM: u32 = 1;
pub(crate) const FLAG_TEAM_MASK: u32 = 2;
pub(crate) const FLAG_FOLIAGE: u32 = 4;
pub(crate) const FLAG_DOUBLE_SIDED: u32 = 8;
pub(crate) const FLAG_NORMAL_MAP: u32 = 16;
pub(crate) const FLAG_OCCLUSION_MAP: u32 = 32;
pub(crate) const FLAG_PAINTED: u32 = 64;
pub(crate) const FLAG_ALPHA_MASK: u32 = 128;
pub(crate) const FLAG_ALPHA_BLEND: u32 = 256;
/// Emission alive only while the instance works (`ActiveGlow`, D65).
pub(crate) const FLAG_ACTIVE: u32 = 512;
/// Unlit, added to the scene (D118).
pub(crate) const FLAG_ADDITIVE: u32 = 1024;
/// Unlit, multiplies the scene (D118).
pub(crate) const FLAG_MODULATE: u32 = 2048;
/// Layered rock (`Material::rock`).
pub(crate) const FLAG_ROCK: u32 = 4096;

/// Mirrors `Material` in `shaders/lib/material.wgsl`.
#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct MaterialUniform {
    base_color: [f32; 4],
    emissive: [f32; 4],
    params: [f32; 4],
    light: [f32; 4],
    team_default: [f32; 4],
    flags: [u32; 4],
    glow: [f32; 4],
    glow_terms: [[f32; 4]; 3],
    glow_to: [f32; 4],
    motion: [f32; 4],
    pulse: [f32; 4],
    curve: [[f32; 4]; 2],
    // rgb: the light a leaf lets through, a: how far it follows the base colour
    subsurface: [f32; 4],
    // x: the specular level (1: a dielectric's 4 %), y: 1 with a dithered opacity mask
    shading: [f32; 4],
    // layered rock's rows
    rock: [[f32; 4]; 8],
}

/// The pipeline a material draws with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Variant {
    Opaque {
        double_sided: bool,
    },
    Mask {
        double_sided: bool,
    },
    Blend {
        double_sided: bool,
    },
    /// Added to the scene: order-independent (D118).
    Additive {
        double_sided: bool,
    },
    /// Multiplies the scene: order-independent (D118).
    Modulate {
        double_sided: bool,
    },
    /// A water drop (D227): drawn after the water over the scene the opaque pass left, which
    /// it refracts; its own pipeline (`fs_drop`, the statics' fourth group).
    Drop,
}

impl Variant {
    /// Every variant but [`Self::Drop`], which only statics draw, with a pipeline of its own.
    pub const ALL: [Self; 10] = [
        Self::Opaque {
            double_sided: false,
        },
        Self::Opaque { double_sided: true },
        Self::Mask {
            double_sided: false,
        },
        Self::Mask { double_sided: true },
        Self::Blend {
            double_sided: false,
        },
        Self::Blend { double_sided: true },
        Self::Additive {
            double_sided: false,
        },
        Self::Additive { double_sided: true },
        Self::Modulate {
            double_sided: false,
        },
        Self::Modulate { double_sided: true },
    ];

    pub fn of(material: &Material) -> Self {
        let double_sided = material.double_sided;
        match material.alpha {
            AlphaMode::Opaque => Self::Opaque { double_sided },
            AlphaMode::Mask => Self::Mask { double_sided },
            AlphaMode::Blend => Self::Blend { double_sided },
            AlphaMode::Additive => Self::Additive { double_sided },
            AlphaMode::Modulate => Self::Modulate { double_sided },
            AlphaMode::Drop => Self::Drop,
        }
    }

    /// Drawn over the opaque scene without writing depth.
    pub fn is_blend(self) -> bool {
        !matches!(self, Self::Opaque { .. } | Self::Mask { .. })
    }

    /// Blended, and the same whichever order its surfaces draw in: needs no sorting.
    pub fn is_order_free(self) -> bool {
        matches!(self, Self::Additive { .. } | Self::Modulate { .. })
    }

    fn double_sided(self) -> bool {
        match self {
            Self::Opaque { double_sided }
            | Self::Mask { double_sided }
            | Self::Blend { double_sided }
            | Self::Additive { double_sided }
            | Self::Modulate { double_sided } => double_sided,
            Self::Drop => false,
        }
    }

    /// The blended variant with the same faces (fading instances); additive and modulated
    /// materials already blend.
    pub fn blended(self) -> Self {
        match self {
            Self::Additive { .. } | Self::Modulate { .. } | Self::Drop => self,
            other => Self::Blend {
                double_sided: other.double_sided(),
            },
        }
    }

    /// Back-face culling and blending of the variant (masked ones are alpha-tested in the
    /// shader against the material's cutoff).
    pub fn states(self) -> (Option<wgpu::Face>, Option<wgpu::BlendState>) {
        // The scene's alpha channel is left as it is by surfaces that add or multiply.
        let keep_alpha = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::Zero,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Add,
        };
        let cull = (!self.double_sided()).then_some(wgpu::Face::Back);
        match self {
            Self::Opaque { .. } | Self::Mask { .. } | Self::Drop => (cull, None),
            Self::Blend { .. } => (cull, Some(wgpu::BlendState::ALPHA_BLENDING)),
            // The shader outputs colour × alpha (material.wgsl `blend_output`).
            Self::Additive { .. } => (
                cull,
                Some(wgpu::BlendState {
                    color: wgpu::BlendComponent {
                        src_factor: wgpu::BlendFactor::One,
                        dst_factor: wgpu::BlendFactor::One,
                        operation: wgpu::BlendOperation::Add,
                    },
                    alpha: keep_alpha,
                }),
            ),
            // The shader outputs its colour faded to white by alpha.
            Self::Modulate { .. } => (
                cull,
                Some(wgpu::BlendState {
                    color: wgpu::BlendComponent {
                        src_factor: wgpu::BlendFactor::Dst,
                        dst_factor: wgpu::BlendFactor::Zero,
                        operation: wgpu::BlendOperation::Add,
                    },
                    alpha: keep_alpha,
                }),
            ),
        }
    }
}

/// A material on the GPU.
pub struct GpuMaterial {
    pub bind_group: wgpu::BindGroup,
    pub variant: Variant,
    pub casts_shadow: bool,
    /// Layered rock: drawn with the rock program.
    pub rock: bool,
}

/// A world's model textures, each resident once: keyed by the pack blob it is read from,
/// so every entry, material and model that shares a blob (the cooker stores identical
/// textures once, whatever asset they came from) binds one GPU texture. A world's statics
/// and live models share one table; they upload on two threads at once.
#[derive(Default)]
pub struct TextureTable {
    views: Mutex<HashMap<(u64, u64), wgpu::TextureView>>,
    bytes: AtomicU64,
}

impl TextureTable {
    /// Bytes of texture memory uploaded.
    pub fn bytes(&self) -> u64 {
        self.bytes.load(Ordering::Relaxed)
    }

    /// Textures resident.
    pub fn len(&self) -> usize {
        self.views.lock().map_or(0, |v| v.len())
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    fn get(&self, key: (u64, u64)) -> Option<wgpu::TextureView> {
        self.views.lock().ok()?.get(&key).cloned()
    }

    /// Keeps `view` for `key` unless another thread kept one first; the one kept.
    fn insert(&self, key: (u64, u64), view: wgpu::TextureView, bytes: u64) -> wgpu::TextureView {
        let Ok(mut views) = self.views.lock() else {
            return view;
        };
        views
            .entry(key)
            .or_insert_with(|| {
                self.bytes.fetch_add(bytes, Ordering::Relaxed);
                view
            })
            .clone()
    }
}

/// Where a texture entry's blob is in `pack`, the table's key.
fn texture_key(pack: &Pack, name: &str) -> Option<(u64, u64)> {
    pack.blob_id(name).map(|blob| (pack.id(), blob))
}

/// Textures by pack entry, from the world's [`TextureTable`], with the fallbacks unset
/// slots use.
pub struct Textures {
    features: GpuFeatures,
    table: Arc<TextureTable>,
    white_srgb: wgpu::TextureView,
    white: wgpu::TextureView,
    white_r8: wgpu::TextureView,
    flat_normal: wgpu::TextureView,
    sampler: wgpu::Sampler,
    layout: wgpu::BindGroupLayout,
}

/// The group-1 layout every model pipeline shares: the material uniform, six textures
/// and a sampler.
pub fn layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    let frag = wgpu::ShaderStages::FRAGMENT;
    let vf = wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT;
    let tex_entry = |binding| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: frag,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    };
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("material"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: vf,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            tex_entry(1),
            tex_entry(2),
            tex_entry(3),
            tex_entry(4),
            tex_entry(5),
            tex_entry(6),
            wgpu::BindGroupLayoutEntry {
                binding: 7,
                visibility: frag,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
        ],
    })
}

impl Textures {
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        features: GpuFeatures,
        table: Arc<TextureTable>,
    ) -> Self {
        let solid = |label, format, rgba| {
            texture::solid(device, queue, label, format, rgba).create_view(&Default::default())
        };
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("material"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            anisotropy_clamp: 8,
            ..Default::default()
        });
        Self {
            features,
            table,
            white_srgb: solid("white", wgpu::TextureFormat::Rgba8UnormSrgb, [255; 4]),
            white: solid("white linear", wgpu::TextureFormat::Rgba8Unorm, [255; 4]),
            white_r8: solid("white mask", wgpu::TextureFormat::R8Unorm, [255; 4]),
            flat_normal: solid(
                "flat normal",
                wgpu::TextureFormat::Rgba8Unorm,
                [128, 128, 255, 255],
            ),
            sampler,
            layout: layout(device),
        }
    }

    /// The shared group-1 layout.
    pub fn layout(&self) -> &wgpu::BindGroupLayout {
        &self.layout
    }

    fn get(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        pack: &Pack,
        name: Option<&str>,
        fallback: &wgpu::TextureView,
    ) -> Result<wgpu::TextureView> {
        let Some(name) = name else {
            return Ok(fallback.clone());
        };
        let key = texture_key(pack, name);
        if let Some(view) = key.and_then(|k| self.table.get(k)) {
            return Ok(view);
        }
        let tex = pack.texture(name).with_context(|| name.to_owned())?;
        let bytes = tex.meta.mips.iter().map(|m| u64::from(m.len)).sum::<u64>();
        let gpu = texture::upload(device, queue, self.features, &tex);
        let view = gpu.create_view(&Default::default());
        Ok(match key {
            Some(key) => self.table.insert(key, view, bytes),
            None => view,
        })
    }

    /// Reads and uploads every texture of `materials` not loaded yet, across the CPU's
    /// cores (a match's live models at load), so [`Textures::material`] finds them
    /// loaded. One that fails is left for `material` to report.
    pub fn preload<'m>(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        pack: &Pack,
        materials: impl IntoIterator<Item = &'m Material>,
    ) {
        let mut todo: Vec<&str> = materials
            .into_iter()
            .flat_map(|m| {
                let t = &m.textures;
                [
                    &t.base_color,
                    &t.team_mask,
                    &t.normal,
                    &t.metallic_roughness,
                    &t.occlusion,
                    &t.emissive,
                ]
            })
            .filter_map(|name| name.as_deref())
            .collect();
        // One name per blob not resident yet.
        let mut keyed: Vec<((u64, u64), &str)> = todo
            .drain(..)
            .filter_map(|name| Some((texture_key(pack, name)?, name)))
            .filter(|(key, _)| self.table.get(*key).is_none())
            .collect();
        keyed.sort_unstable();
        keyed.dedup_by_key(|(key, _)| *key);
        if keyed.is_empty() {
            return;
        }
        let names: Vec<&str> = keyed.iter().map(|(_, name)| *name).collect();
        let _span = tracing::info_span!("textures_preload", count = names.len()).entered();
        let loaded = texture::upload_all(device, queue, self.features, pack, &names);
        for ((key, _), loaded) in keyed.iter().zip(loaded) {
            if let Ok((texture, bytes)) = loaded {
                self.table
                    .insert(*key, texture.create_view(&Default::default()), bytes);
            }
        }
    }

    /// One material's uniform and bind group (`glow`: the model's colour-keyed glow).
    pub fn material(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        pack: &Pack,
        material: &Material,
        glow: Option<&Glow>,
    ) -> Result<GpuMaterial> {
        let t = &material.textures;
        let mut flags = 0;
        if material.team_color.is_some() {
            flags |= FLAG_TEAM;
        }
        if t.team_mask.is_some() {
            flags |= FLAG_TEAM_MASK;
        }
        if material.foliage {
            flags |= FLAG_FOLIAGE;
        }
        if material.double_sided {
            flags |= FLAG_DOUBLE_SIDED;
        }
        if t.normal.is_some() {
            flags |= FLAG_NORMAL_MAP;
        }
        if t.occlusion.is_some() {
            flags |= FLAG_OCCLUSION_MAP;
        }
        if material.painted {
            flags |= FLAG_PAINTED;
        }
        if material.active.is_some() {
            flags |= FLAG_ACTIVE;
        }
        if material.rock.is_some() {
            flags |= FLAG_ROCK;
        }
        match material.alpha {
            AlphaMode::Mask => flags |= FLAG_ALPHA_MASK,
            AlphaMode::Blend => flags |= FLAG_ALPHA_BLEND,
            AlphaMode::Additive => flags |= FLAG_ALPHA_BLEND | FLAG_ADDITIVE,
            AlphaMode::Modulate => flags |= FLAG_ALPHA_BLEND | FLAG_MODULATE,
            AlphaMode::Opaque | AlphaMode::Drop => {}
        }
        let team = material.team_color.as_ref();
        let uniform = MaterialUniform {
            base_color: material.base_color,
            emissive: [
                material.emissive[0],
                material.emissive[1],
                material.emissive[2],
                material.normal_scale,
            ],
            params: [
                material.roughness,
                material.metalness,
                material.alpha_cutoff,
                material.occlusion_strength,
            ],
            light: [
                material.backside_lighting,
                if material.foliage {
                    material.crown_normal
                } else {
                    0.0
                },
                team.map_or(1.0, |t| t.source_max),
                material.active.map_or(0.0, |a| a.pulse),
            ],
            team_default: team.map_or([1.0; 4], |t| {
                [t.default[0], t.default[1], t.default[2], 1.0]
            }),
            flags: [
                match material.vertex_color {
                    VertexColor::None => 0,
                    VertexColor::Tint => VERTEX_TINT,
                    VertexColor::Occlusion => VERTEX_OCCLUSION,
                },
                flags,
                0,
                0,
            ],
            glow: glow.map_or([0.0; 4], |g| {
                [g.color[0], g.color[1], g.color[2], g.strength]
            }),
            glow_terms: glow.map_or([[0.0; 4]; 3], |g| {
                g.terms
                    .map(|t| [t.weights[0], t.weights[1], t.weights[2], t.from])
            }),
            glow_to: {
                let mut to = glow.map_or([1.0; 4], |g| {
                    [g.terms[0].to, g.terms[1].to, g.terms[2].to, 0.0]
                });
                to[3] = material.active.map_or(0.0, |a| a.flow);
                to
            },
            motion: [
                material.uv_scroll[0],
                material.uv_scroll[1],
                material.pulse.as_ref().map_or(0.0, |p| p.period.max(0.05)),
                material
                    .pulse
                    .as_ref()
                    .map_or(0.0, |p| f32::from(u8::from(p.sync))),
            ],
            pulse: material.pulse.as_ref().map_or([0.0; 4], |p| {
                [p.min, p.max, p.curve.len().min(8) as f32, 0.0]
            }),
            subsurface: [
                material.subsurface[0],
                material.subsurface[1],
                material.subsurface[2],
                material.subsurface_tint,
            ],
            shading: [
                material.specular,
                f32::from(u8::from(material.dithered)),
                0.0,
                0.0,
            ],
            rock: material.rock.unwrap_or([[0.0; 4]; 8]),
            curve: {
                let mut curve = [[0.0; 4]; 2];
                for (i, v) in material
                    .pulse
                    .iter()
                    .flat_map(|p| p.curve.iter())
                    .take(8)
                    .enumerate()
                {
                    curve[i / 4][i % 4] = *v;
                }
                curve
            },
        };
        let uniform_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("material"),
            contents: bytemuck::bytes_of(&uniform),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let (white_srgb, white, white_r8, flat) = (
            self.white_srgb.clone(),
            self.white.clone(),
            self.white_r8.clone(),
            self.flat_normal.clone(),
        );
        let views = [
            self.get(device, queue, pack, t.base_color.as_deref(), &white_srgb)?,
            self.get(device, queue, pack, t.team_mask.as_deref(), &white_r8)?,
            self.get(device, queue, pack, t.normal.as_deref(), &flat)?,
            self.get(device, queue, pack, t.metallic_roughness.as_deref(), &white)?,
            self.get(device, queue, pack, t.occlusion.as_deref(), &white)?,
            self.get(device, queue, pack, t.emissive.as_deref(), &white_srgb)?,
        ];
        let mut entries = vec![wgpu::BindGroupEntry {
            binding: 0,
            resource: uniform_buffer.as_entire_binding(),
        }];
        for (i, view) in views.iter().enumerate() {
            entries.push(wgpu::BindGroupEntry {
                binding: i as u32 + 1,
                resource: wgpu::BindingResource::TextureView(view),
            });
        }
        entries.push(wgpu::BindGroupEntry {
            binding: 7,
            resource: wgpu::BindingResource::Sampler(&self.sampler),
        });
        Ok(GpuMaterial {
            bind_group: device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(&material.name),
                layout: &self.layout,
                entries: &entries,
            }),
            variant: Variant::of(material),
            casts_shadow: material.casts_shadow,
            rock: material.rock.is_some(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_material_uniform_mirrors_its_wgsl() {
        crate::shader::assert_mirrors!(crate::shader::MODEL, "", "Material", MaterialUniform, {
            base_color: base_color, emissive: emissive, params: params, light: light,
            team_default: team_default, flags: flags, glow: glow, glow_terms: glow_terms,
            glow_to: glow_to, motion: motion, pulse: pulse, curve: curve,
            subsurface: subsurface, shading: shading, rock: rock,
        });
    }
}
