//! Group 0 of every pass ([`crate::frame::layout`]): what its bind groups hold (the frame
//! uniform, the sun's shadow map, the point lights, the fog of war, the cutaway mask, the
//! world data) and the three frames a frame draws with (the view's and the two cascades').

use super::Environment;
use crate::{quality::Quality, targets::SHADOW_FORMAT, world_data::WorldData};

/// What the frame bind groups hold besides the per-frame uniform, the shadow map and the
/// fog of war.
pub(super) struct FrameBindings {
    pub layout: wgpu::BindGroupLayout,
    shadow_sampler: wgpu::Sampler,
    repeat_sampler: wgpu::Sampler,
    clamp_sampler: wgpu::Sampler,
    /// Stands in for the shadow map where a frame samples none (the cascades' own frames,
    /// the bake's, the portrait's).
    dummy_shadow: wgpu::TextureView,
    cutaway_view: wgpu::TextureView,
    /// The point lights and their grid ([`crate::frame::light_buffer_contents`]).
    pub lights: wgpu::Buffer,
    pub data: WorldData,
}

impl FrameBindings {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, cutaway: &wgpu::Texture) -> Self {
        let filtering = |label, address_mode| {
            device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some(label),
                address_mode_u: address_mode,
                address_mode_v: address_mode,
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                ..Default::default()
            })
        };
        Self {
            layout: crate::frame::layout(device),
            shadow_sampler: device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("shadow"),
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                compare: Some(wgpu::CompareFunction::LessEqual),
                ..Default::default()
            }),
            repeat_sampler: filtering("repeat", wgpu::AddressMode::Repeat),
            clamp_sampler: filtering("clamp", wgpu::AddressMode::ClampToEdge),
            dummy_shadow: shadow_map(device, "no shadow", 1, 1).0,
            cutaway_view: cutaway.create_view(&Default::default()),
            lights: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("point lights"),
                size: crate::frame::LIGHTS_BYTES as u64,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            data: WorldData::none(device, queue),
        }
    }

    /// A frame bind group over the frame uniform in `buffer`, sampling `shadow` (none: no
    /// shadow) and the fog of war `fog`.
    pub fn group(
        &self,
        device: &wgpu::Device,
        label: &str,
        buffer: &wgpu::Buffer,
        shadow: Option<&wgpu::TextureView>,
        fog: &wgpu::TextureView,
    ) -> wgpu::BindGroup {
        let view = wgpu::BindingResource::TextureView;
        let entry = |binding, resource| wgpu::BindGroupEntry { binding, resource };
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some(label),
            layout: &self.layout,
            entries: &[
                entry(0, buffer.as_entire_binding()),
                entry(1, view(shadow.unwrap_or(&self.dummy_shadow))),
                entry(2, wgpu::BindingResource::Sampler(&self.shadow_sampler)),
                entry(4, wgpu::BindingResource::Sampler(&self.repeat_sampler)),
                entry(5, self.lights.as_entire_binding()),
                entry(6, view(fog)),
                entry(7, wgpu::BindingResource::Sampler(&self.clamp_sampler)),
                entry(8, view(&self.cutaway_view)),
                entry(10, view(&self.data.abyss_view)),
                entry(13, self.data.buffer.as_entire_binding()),
            ],
        })
    }
}

/// A frame uniform's buffer and its bind group.
pub(super) type FrameGroup = (wgpu::Buffer, wgpu::BindGroup);

/// The frames a world frame draws with: the view's, and the near and far cascades' (the
/// same values seen from the sun, sampling no shadow map).
pub(super) struct FrameGroups {
    pub main: FrameGroup,
    pub near: FrameGroup,
    pub far: FrameGroup,
}

impl FrameGroups {
    pub fn new(
        device: &wgpu::Device,
        bindings: &FrameBindings,
        shadow: &wgpu::TextureView,
        fog: &wgpu::TextureView,
    ) -> Self {
        let frame = |label: &str, shadow: Option<&wgpu::TextureView>| {
            let buffer = frame_buffer(device, label);
            let group = bindings.group(device, label, &buffer, shadow, fog);
            (buffer, group)
        };
        Self {
            main: frame("frame", Some(shadow)),
            near: frame("shadow frame", None),
            far: frame("far shadow frame", None),
        }
    }

    /// Their bind groups again, after a texture they hold changed.
    pub fn rebind(
        &mut self,
        device: &wgpu::Device,
        bindings: &FrameBindings,
        shadow: &wgpu::TextureView,
        fog: &wgpu::TextureView,
    ) {
        self.main.1 = bindings.group(device, "frame", &self.main.0, Some(shadow), fog);
        self.near.1 = bindings.group(device, "shadow frame", &self.near.0, None, fog);
        self.far.1 = bindings.group(device, "far shadow frame", &self.far.0, None, fog);
    }
}

/// A frame uniform's buffer.
pub(super) fn frame_buffer(device: &wgpu::Device, label: &str) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size: std::mem::size_of::<crate::frame::FrameUniform>() as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

/// The square depth maps the sun's shadow renders into and the lit passes sample: a layer a
/// cascade. The view of all layers, and each layer's own.
pub(super) fn shadow_map(
    device: &wgpu::Device,
    label: &str,
    size: u32,
    layers: u32,
) -> (wgpu::TextureView, Vec<wgpu::TextureView>) {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width: size,
            height: size,
            depth_or_array_layers: layers,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: SHADOW_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    let all = texture.create_view(&wgpu::TextureViewDescriptor {
        dimension: Some(wgpu::TextureViewDimension::D2Array),
        ..Default::default()
    });
    let each = (0..layers)
        .map(|layer| {
            texture.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(wgpu::TextureViewDimension::D2),
                base_array_layer: layer,
                array_layer_count: Some(1),
                ..Default::default()
            })
        })
        .collect();
    (all, each)
}

/// The shadow map's resolution: Unreal's two cascades at the atmosphere's resolution,
/// within the preset's cap (lower presets keep smaller maps on smaller GPUs).
pub(super) fn shadow_resolution(environment: &Environment, quality: &Quality) -> u32 {
    let own = environment.lighting.cascades.resolution.clamp(256, 4096);
    if quality.shadow_cap > 0 {
        own.min(quality.shadow_cap.max(256))
    } else {
        own
    }
}
