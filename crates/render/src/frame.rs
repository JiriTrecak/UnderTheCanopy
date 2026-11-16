//! The per-frame uniform (group 0 of every pass) and its bind groups.

use crate::{camera::CameraView, environment::Lighting};
use bytemuck::{Pod, Zeroable};
use glam::Mat4;

/// How far receivers step along their normal before reading the sun's map, world units.
pub const NORMAL_OFFSET: f32 = 0.025;

/// Mirrors `Frame` in `shaders/lib/frame.wgsl`.
#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct FrameUniform {
    pub view_proj: [[f32; 4]; 4],
    pub shadow_matrix: [[f32; 4]; 4],
    pub eye: [f32; 4],
    pub viewport: [f32; 4],
    pub sun_direction: [f32; 4],
    pub sun: [f32; 4],
    pub ambient: [f32; 4],
    pub sky: [f32; 4],
    pub probe_up: [f32; 4],
    pub probe_side: [f32; 4],
    pub probe_down: [f32; 4],
    pub environment: [[f32; 4]; 9],
    pub canopy: [f32; 4],
    pub canopy_offset: [f32; 4],
    pub shadow: [f32; 4],
    /// rgb: background; w: the camera's view fade (0 at RTS pitches, 1 near the horizon,
    /// [`crate::surroundings::view_fade`]).
    pub background: [f32; 4],
    pub haze: [f32; 4],
    pub haze_range: [f32; 4],
    pub counts: [u32; 4],
    /// x: 1 / fog size, y: fog on (0/1), z: fog size.
    pub fog: [f32; 4],
    /// x: scenery cutaway on (0/1) ([`crate::cutaway`]); y: frame shade on (0/1), z: world x
    /// and z of the shade's vertex 0, w: 1 / shade vertices per side ([`crate::shade`]).
    pub cutaway: [f32; 4],
    /// The light on live models alone ([`Lighting::units`], D121): rgb the key's
    /// irradiance, w 1 when there is one; the unit vector towards the key, w 1 when it
    /// is the sun (shadowed, under the canopy); rgb the fill's irradiance.
    pub unit_key: [f32; 4],
    pub unit_key_direction: [f32; 4],
    pub unit_fill: [f32; 4],
    /// The world fog ([`crate::world_fog::WorldFog`]): distance fog (style, start, end or
    /// density, most) and its colour, height fog (density, top, falloff, most) and its
    /// colour.
    pub distance_fog: [f32; 4],
    pub distance_fog_color: [f32; 4],
    pub height_fog: [f32; 4],
    pub height_fog_color: [f32; 4],
    /// rgb: the abyss colour of the world's voids (linear); w: metres it fades over, 0
    /// without voids ([`crate::shade`]).
    pub abyss: [f32; 4],
    /// x: world x and z of the abyss's vertex 0; y: 1 / its vertices per side.
    pub abyss_grid: [f32; 4],
    /// The water medium ([`crate::shade`]): x world x and z of its vertex 0, y 1 / its
    /// vertices per side, z 1 with water (0 without), w the highest water level.
    pub water: [f32; 4],
    /// The sun's width ([`Lighting::shadow_spread`], [`penumbra`]): x the filter radius,
    /// in the sun map's uv, a shadow gains per unit of the map's depth between a caster
    /// and what it shades (0: one width everywhere); y the widest radius, uv.
    pub penumbra: [f32; 4],
    /// The canyons' shade ([`Lighting::canyon_shade`], `canyon_light` in `frame.wgsl`):
    /// rgb what the ambient light keeps where the terrain hides the whole sky (linear),
    /// w its strength (0: none, or no terrain to read the sky's cover from).
    pub canyon: [f32; 4],
    /// The volume's baked light ([`crate::landscape::VolumeFile`]): xyz its origin, w its
    /// step; xyz its voxels along x, height and z, w 1 when there is one.
    pub volume: [f32; 4],
    pub volume_size: [f32; 4],
    /// The fog slab ([`crate::landscape::FogVolumeFile`]): xyz its box's low corner, w its
    /// extinction per metre; xyz its high corner, w 1 when there is one; its base,
    /// thickness, soften and soften power; its low colour and shape power; its high colour
    /// and colour power; its shape map's first word, texels per side, the sun's
    /// scattering and the phase's g; its uv axes; its centre.
    pub fog_low: [f32; 4],
    pub fog_high: [f32; 4],
    pub fog_shape: [f32; 4],
    pub fog_color_low: [f32; 4],
    pub fog_color_high: [f32; 4],
    pub fog_map: [f32; 4],
    pub fog_axes: [f32; 4],
    pub fog_centre: [f32; 4],
    /// The ground's material picture ([`crate::landscape::GroundPicture`]): xy the world x
    /// and z of its low corner, z 1 / its side in metres, w 1 when there is one.
    pub ground_picture: [f32; 4],
    /// Unreal's shadow cascades ([`crate::shadow::cascades`]): the far cascade's matrix (the
    /// near one is `shadow_matrix`; the map's layers 1 and 0).
    pub shadow_matrix_far: [[f32; 4]; 4],
    /// x: the view depth where the near cascade starts to give way, y: 1 / the depth it gives
    /// way over, z: 1 with cascades.
    pub cascades: [f32; 4],
    /// xy: the near and the far cascade's depth bias, in their maps' depth.
    pub cascade_bias: [f32; 4],
    /// The ground's picture's coarse level, as `ground_picture` the fine one.
    pub ground_picture_far: [f32; 4],
}

const _: () = assert!(std::mem::size_of::<FrameUniform>() == 1040);

/// The frame's penumbra row for a sun `spread` degrees wide seen through `shadow` (world
/// → the sun map's clip): a point `d` metres behind its caster is lit by the part of the
/// sun's disk the caster leaves, a disk of radius `d · tan(spread / 2)` around it in
/// the map, no wider than [`crate::shadow::penumbra_reach`].
fn penumbra(shadow: Mat4, spread: f32) -> [f32; 4] {
    // The orthographic map's scales: uv and depth per metre.
    let uv = shadow.row(0).truncate().length() * 0.5;
    let depth = shadow.row(2).truncate().length();
    if spread <= 0.0 || uv <= 0.0 || depth <= 0.0 {
        return [0.0; 4];
    }
    [
        (spread.to_radians() * 0.5).tan() * uv / depth,
        crate::shadow::penumbra_reach(spread) * uv,
        0.0,
        0.0,
    ]
}

/// Most point lights the frame buffer holds: the scenery's in view
/// ([`crate::scenery_lights`]), then the marks' and the effects'.
pub const MAX_POINT_LIGHTS: usize = 256;
/// 32-bit words of a light grid cell's mask (one bit per light).
const MASK_WORDS: usize = MAX_POINT_LIGHTS / 32;

/// A point light: position, range, linear colour × intensity.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
pub struct PointLight {
    pub position: [f32; 3],
    pub range: f32,
    pub color: [f32; 3],
    /// How it fades: [`LINEAR_FALLOFF`] or [`WARCRAFT_FALLOFF`] (scenery lights, D118)
    /// or 0, the windowed inverse square (spells, effects, marks).
    pub pad: f32,
}

/// [`PointLight::pad`] of a light fading linearly to its range.
pub const LINEAR_FALLOFF: f32 = 1.0;
/// [`PointLight::pad`] of a light lighting as Warcraft III's (`warcraft_light` in
/// `lighting.wgsl`): in display values, `intensity · colour · (1 − d / range) · N·L`,
/// together with the other such lights at most to the surface's own colour. Its
/// `color` is the linear colour × intensity^2.2 ([`warcraft_color`]).
pub const WARCRAFT_FALLOFF: f32 = 2.0;

/// The packed colour of a Warcraft light: linear colour × `intensity`^2.2, so the shader
/// raises only the falloff to the display gamma.
pub fn warcraft_color(linear: [f32; 3], intensity: f32) -> [f32; 3] {
    let k = intensity.max(0.0).powf(2.2);
    linear.map(|c| c * k)
}

/// Most cells of the light grid on a side.
const LIGHT_GRID: f32 = 64.0;
/// Bytes of the lights buffer: the lights, the grid's header and its largest cell list.
pub const LIGHTS_BYTES: usize = MAX_POINT_LIGHTS * std::mem::size_of::<PointLight>()
    + 32
    + (LIGHT_GRID as usize) * (LIGHT_GRID as usize) * MASK_WORDS * 4;

/// The light grid (`Lights` in frame.wgsl): a grid over the ground covering every
/// light's reach, each cell listing, as a 256-bit mask, the lights whose range reaches
/// it. A surface sums only its cell's lights, in their order, so its light is the same
/// as summing them all (those left out are out of range and add nothing).
pub fn light_buffer_contents(lights: &[PointLight]) -> Vec<u8> {
    let lights = &lights[..lights.len().min(MAX_POINT_LIGHTS)];
    let mut list = [PointLight::zeroed(); MAX_POINT_LIGHTS];
    list[..lights.len()].copy_from_slice(lights);
    let mut bytes = bytemuck::cast_slice::<_, u8>(&list).to_vec();
    // Reach in xz, a little generous so rounding at a cell's edge never drops a light.
    let reach = |l: &PointLight| l.range.max(0.0) * 1.001 + 0.05;
    let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
    for l in lights {
        let r = reach(l);
        lo = [lo[0].min(l.position[0] - r), lo[1].min(l.position[2] - r)];
        hi = [hi[0].max(l.position[0] + r), hi[1].max(l.position[2] + r)];
    }
    if lights.is_empty() || !(lo[0].is_finite() && hi[0].is_finite()) {
        bytes.extend_from_slice(bytemuck::cast_slice(&[0.0f32; 4]));
        bytes.extend_from_slice(bytemuck::cast_slice(&[0u32; 4]));
        bytes.extend_from_slice(bytemuck::cast_slice(&[0u32; MASK_WORDS]));
        return bytes;
    }
    let cell = ((hi[0] - lo[0]).max(hi[1] - lo[1]) / LIGHT_GRID).max(0.5);
    let size = [
        (((hi[0] - lo[0]) / cell).ceil() as usize).clamp(1, LIGHT_GRID as usize),
        (((hi[1] - lo[1]) / cell).ceil() as usize).clamp(1, LIGHT_GRID as usize),
    ];
    let mut cells = vec![[0u32; MASK_WORDS]; size[0] * size[1]];
    for (i, l) in lights.iter().enumerate() {
        let r = reach(l);
        let (x, z) = (l.position[0], l.position[2]);
        let first =
            |c: f32, o: f32, n: usize| (((c - r - o) / cell).floor().max(0.0) as usize).min(n - 1);
        let last =
            |c: f32, o: f32, n: usize| (((c + r - o) / cell).floor().max(0.0) as usize).min(n - 1);
        for cz in first(z, lo[1], size[1])..=last(z, lo[1], size[1]) {
            for cx in first(x, lo[0], size[0])..=last(x, lo[0], size[0]) {
                // The cell square's nearest point to the light.
                let nx = x.clamp(lo[0] + cx as f32 * cell, lo[0] + (cx + 1) as f32 * cell);
                let nz = z.clamp(lo[1] + cz as f32 * cell, lo[1] + (cz + 1) as f32 * cell);
                if (nx - x).hypot(nz - z) <= r {
                    cells[cz * size[0] + cx][i / 32] |= 1 << (i % 32);
                }
            }
        }
    }
    bytes.extend_from_slice(bytemuck::cast_slice(&[lo[0], lo[1], 1.0 / cell, 0.0]));
    bytes.extend_from_slice(bytemuck::cast_slice(&[
        size[0] as u32,
        size[1] as u32,
        0,
        0,
    ]));
    bytes.extend_from_slice(bytemuck::cast_slice(&cells));
    bytes
}

fn v4(v: glam::Vec3, w: f32) -> [f32; 4] {
    [v.x, v.y, v.z, w]
}

/// What a frame needs besides the world.
pub struct FrameParams<'a> {
    pub camera: &'a CameraView,
    pub lighting: &'a Lighting,
    pub shadow_matrix: Mat4,
    pub shadow_texel: f32,
    /// Unreal's cascades in place of the one fitted map: `shadow_matrix` is the near one's.
    pub cascades: Option<crate::shadow::CascadeViews>,
    pub shadows: bool,
    /// Shader switches of terms a capture measures without ([`crate::audit`]).
    pub without: u32,
    pub seconds: f32,
    pub viewport: [u32; 2],
    pub haze: glam::Vec3,
    pub haze_range: [f32; 2],
    pub point_lights: u32,
    /// Cells per side of the viewer's fog of war; `None` without fog.
    pub fog: Option<u32>,
    /// Some unit covers the scenery cutaway's mask.
    pub cutaway: bool,
    /// The world's shade texture (the painted frame shade, the sky's cover); `None`
    /// without a terrain.
    pub shade: Option<crate::shade::ShadePlacement>,
    /// The world fog (none in the minimap and the portrait).
    pub world_fog: crate::world_fog::WorldFog,
    /// The world's voids; `None` without.
    pub abyss: Option<crate::shade::AbyssPlacement>,
    /// The world's water as a medium; `None` without.
    pub water: Option<crate::shade::WaterPlacement>,
    /// The volume's baked light; `None` without.
    pub volume: Option<crate::landscape::VolumeFile>,
    /// The fog slab and its shape map's first word in the volume buffer; `None` without.
    pub fog_volume: Option<(crate::landscape::FogVolumeFile, u32)>,
    /// The screen occlusion in the volume buffer: its first word and its width in pixels;
    /// `None` without.
    pub occlusion: Option<(u32, u32)>,
    /// The square of ground the ground's material picture shows (low x, low z, side in
    /// metres); `None` without one.
    pub ground_picture: [[f32; 4]; 2],
}

impl FrameUniform {
    pub fn new(p: &FrameParams<'_>) -> Self {
        let l = p.lighting;
        let (offset, transmission) = crate::environment::canopy_motion(&l.canopy, p.seconds);
        let mut environment = [[0.0; 4]; 9];
        for (out, c) in environment.iter_mut().zip(l.environment) {
            *out = v4(c, 0.0);
        }
        // the first coefficient's spare word: what reflections are normalised by (0: nothing)
        environment[0][3] = l.reflection_average;
        // the next two's: the screen occlusion's width and first word, as bits
        if let Some((first, width)) = p.occlusion {
            environment[1][3] = f32::from_bits(width);
            environment[2][3] = f32::from_bits(first);
        }
        let (w, h) = (p.viewport[0] as f32, p.viewport[1] as f32);
        Self {
            view_proj: p.camera.view_projection.to_cols_array_2d(),
            shadow_matrix: p.shadow_matrix.to_cols_array_2d(),
            eye: v4(p.camera.eye, p.seconds),
            viewport: [w, h, 1.0 / w, 1.0 / h],
            sun_direction: v4(l.sun_direction, if p.shadows { 1.0 } else { 0.0 }),
            sun: v4(l.sun * transmission, 0.0),
            ambient: v4(l.ambient, 0.0),
            sky: v4(l.sky, 0.0),
            probe_up: v4(l.ground_probe[0], 0.0),
            probe_side: v4(l.ground_probe[1], 0.0),
            probe_down: v4(l.ground_probe[2], 0.0),
            environment,
            canopy: [
                1.0 / l.canopy.scale,
                l.canopy.height,
                l.canopy.strength,
                if l.canopy.strength > 0.0 { 1.0 } else { 0.0 },
            ],
            canopy_offset: [offset[0], offset[1], l.canopy.sky_shade, 0.0],
            shadow: [
                p.shadow_texel,
                l.shadow_softness,
                // Normal offset of receivers, and a constant depth bias.
                NORMAL_OFFSET,
                0.0004,
            ],
            background: v4(l.background, crate::surroundings::view_fade(p.camera)),
            haze: v4(p.haze, 0.0),
            haze_range: [p.haze_range[0], p.haze_range[1], l.frost, l.shadow_ceiling],
            counts: [
                p.point_lights,
                p.without,
                // The Unreal lighting model (under trial, docs/renderer.md, the Unreal lighting model, D182).
                u32::from(l.exposure > 0.0),
                // The stationary sun's dynamic shadow distance, whole metres (0: none).
                l.dynamic_shadow_distance.round() as u32,
            ],
            fog: p.fog.map_or([0.0; 4], |size| {
                [1.0 / size.max(1) as f32, 1.0, size as f32, 0.0]
            }),
            cutaway: match p.shade {
                Some(shade) => [
                    if p.cutaway { 1.0 } else { 0.0 },
                    if shade.painted { 1.0 } else { 0.0 },
                    shade.origin,
                    1.0 / shade.vertices.max(1) as f32,
                ],
                None => [if p.cutaway { 1.0 } else { 0.0 }, 0.0, 0.0, 0.0],
            },
            unit_key: l.units.map_or([0.0; 4], |u| v4(u.key, 1.0)),
            unit_key_direction: l.units.map_or([0.0; 4], |u| {
                v4(u.direction, if u.follows_sun { 1.0 } else { 0.0 })
            }),
            unit_fill: l.units.map_or([0.0; 4], |u| v4(u.fill, 0.0)),
            distance_fog: p
                .world_fog
                .distance_for(p.camera.eye.distance(p.camera.target)),
            distance_fog_color: v4(
                p.world_fog.distance_color,
                if p.world_fog.display { 1.0 } else { 0.0 },
            ),
            height_fog: p.world_fog.height,
            height_fog_color: v4(p.world_fog.height_color, 0.0),
            abyss: p
                .abyss
                .map_or([0.0; 4], |a| [a.color[0], a.color[1], a.color[2], a.fade]),
            abyss_grid: p.abyss.map_or([0.0; 4], |a| {
                [a.origin, 1.0 / a.vertices.max(1) as f32, 0.0, 0.0]
            }),
            water: p
                .water
                .filter(|_| p.without & crate::audit::NO_WATER == 0)
                .map_or([0.0; 4], |w| {
                    [w.origin, 1.0 / w.vertices.max(1) as f32, 1.0, w.top]
                }),
            penumbra: penumbra(p.shadow_matrix, l.shadow_spread),
            canyon: v4(
                l.canyon_shade_tint,
                if p.shade.is_some_and(|s| s.sky) {
                    l.canyon_shade
                } else {
                    0.0
                },
            ),
            volume: p.volume.map_or([0.0; 4], |v| {
                [v.origin[0], v.origin[1], v.origin[2], v.step]
            }),
            volume_size: p.volume.map_or([0.0; 4], |v| {
                [v.size[0] as f32, v.size[1] as f32, v.size[2] as f32, 1.0]
            }),
            fog_low: p.fog_volume.map_or([0.0; 4], |(f, _)| {
                [f.min[0], f.min[1], f.min[2], f.extinction]
            }),
            fog_high: p
                .fog_volume
                .map_or([0.0; 4], |(f, _)| [f.max[0], f.max[1], f.max[2], 1.0]),
            fog_shape: p.fog_volume.map_or([0.0; 4], |(f, _)| {
                [f.base, f.thickness, f.soften, f.soften_power]
            }),
            fog_color_low: p.fog_volume.map_or([0.0; 4], |(f, _)| {
                [
                    f.color_low[0],
                    f.color_low[1],
                    f.color_low[2],
                    f.shape_power,
                ]
            }),
            fog_color_high: p.fog_volume.map_or([0.0; 4], |(f, _)| {
                [
                    f.color_high[0],
                    f.color_high[1],
                    f.color_high[2],
                    f.color_power,
                ]
            }),
            fog_map: p.fog_volume.map_or([0.0; 4], |(f, at)| {
                [at as f32, f.size as f32, f.sun_scattering, f.phase]
            }),
            fog_axes: p.fog_volume.map_or([0.0; 4], |(f, _)| {
                [
                    f.uv_axes[0][0],
                    f.uv_axes[0][1],
                    f.uv_axes[1][0],
                    f.uv_axes[1][1],
                ]
            }),
            fog_centre: p
                .fog_volume
                .map_or([0.0; 4], |(f, _)| [f.centre[0], f.centre[1], 0.0, 0.0]),
            ground_picture: p.ground_picture[0],
            ground_picture_far: p.ground_picture[1],
            shadow_matrix_far: p
                .cascades
                .map_or(Mat4::IDENTITY, |c| c.far.view_projection)
                .to_cols_array_2d(),
            cascades: {
                let mut c = p
                    .cascades
                    .map_or([0.0; 4], |c| [c.fade[0], 1.0 / c.fade[1], 1.0, 0.0]);
                c[3] = if crate::targets::samples() == 1 {
                    1.0
                } else {
                    0.0
                };
                c
            },
            cascade_bias: p
                .cascades
                .map_or([0.0; 4], |c| [c.bias[0], c.bias[1], 0.0, 0.0]),
        }
    }

    /// The same frame seen from the sun, for the shadow pass.
    pub fn for_shadow(&self, shadow_view_proj: Mat4) -> Self {
        Self {
            view_proj: shadow_view_proj.to_cols_array_2d(),
            ..*self
        }
    }
}

/// Group 0 layout shared by every pass.
pub fn layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    let all =
        wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT | wgpu::ShaderStages::COMPUTE;
    let texture = |binding, sample_type| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type,
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    };
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("frame"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: all,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: wgpu::BufferSize::new(
                        std::mem::size_of::<FrameUniform>() as u64
                    ),
                },
                count: None,
            },
            // the sun's shadow map: a layer a cascade (one layer without cascades)
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Depth,
                    view_dimension: wgpu::TextureViewDimension::D2Array,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 2,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
                count: None,
            },
            texture(3, wgpu::TextureSampleType::Float { filterable: true }),
            wgpu::BindGroupLayoutEntry {
                binding: 4,
                visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 5,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            texture(6, wgpu::TextureSampleType::Float { filterable: true }),
            wgpu::BindGroupLayoutEntry {
                binding: 7,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
            texture(8, wgpu::TextureSampleType::Float { filterable: false }),
            texture(9, wgpu::TextureSampleType::Float { filterable: true }),
            texture(10, wgpu::TextureSampleType::Float { filterable: true }),
            // The water medium and the water's profiles ([`crate::shade`]).
            texture(11, wgpu::TextureSampleType::Float { filterable: true }),
            // The volume's baked light ([`crate::shade::ShadeGpu::set_volume`]), packed half
            // floats in a buffer: textures are at their limit in the terrain's fragments.
            wgpu::BindGroupLayoutEntry {
                binding: 13,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 12,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
        ],
    })
}
