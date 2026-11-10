//! The frame shade: a map's painted darkening, one value per terrain vertex (0 lit as
//! authored, 1 black). `scene_out` (`frame.wgsl`) multiplies every forward surface by it,
//! terrain, scenery, units, water and effects alike, so a map can keep its non-playable
//! frame below its playable ground (docs/art-direction.md).
//!
//! The same texel carries the terrain's sky cover ([`crate::terrain::sky`], D135): the
//! share of the sky the ground round the vertex hides, the height it was measured from
//! and how far above that the hiding ground rises, from which `sky_light` (`lighting.wgsl`) dims the
//! ambient light of everything in a canyon. Without a terrain the texture is one empty
//! texel and the frame uniform turns both lookups off.
//!
//! Beside it, the abyss of a map's voids ([`crate::terrain::TerrainAbyss`]): per terrain
//! vertex the rim of the ledge over a void and whether it is one (RG16F), from which
//! `scene_out` fades every surface under a rim into the abyss colour. Without voids it is
//! one texel and the uniform turns it off.
//!
//! And the water as a medium ([`crate::water::medium`]): per terrain vertex the water's
//! level and profile slot (RG16F), with the water's profile table, from which
//! `scene_out` sees every surface under the water through it. Without water it is one
//! texel and the uniform turns it off.

use crate::terrain::TerrainAbyss;
use crate::terrain::sky::Cover;
use crate::water::{WaterProfile, medium::WaterMedium};
use wgpu::util::DeviceExt;

/// Where a world's water lies, for the frame uniform.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WaterPlacement {
    /// World x and z of vertex 0, and vertices per side.
    pub origin: f32,
    pub vertices: u32,
    /// The highest water level.
    pub top: f32,
}

/// Where a world's shade texture lies, for the frame uniform.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShadePlacement {
    /// World x and z of vertex 0, and vertices per side.
    pub origin: f32,
    pub vertices: u32,
    /// The map paints a frame shade.
    pub painted: bool,
    /// It carries the terrain's sky cover.
    pub sky: bool,
}

/// Where a world's abyss lies and what it fades into, for the frame uniform.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AbyssPlacement {
    /// World x and z of vertex 0, and vertices per side.
    pub origin: f32,
    pub vertices: u32,
    /// Linear colour, and the metres it fades over.
    pub color: [f32; 3],
    pub fade: f32,
}

/// The shade and abyss textures on the GPU.
pub struct ShadeGpu {
    pub view: wgpu::TextureView,
    /// `None` without a terrain.
    pub placement: Option<ShadePlacement>,
    pub abyss_view: wgpu::TextureView,
    /// `None` without voids.
    pub abyss: Option<AbyssPlacement>,
    pub water_view: wgpu::TextureView,
    /// The water's profile table ([`crate::water::profile_rows`]), also bound by the
    /// water surface.
    pub water_profiles: wgpu::Buffer,
    /// `None` without water.
    pub water: Option<WaterPlacement>,
}

impl ShadeGpu {
    /// No shade, no abyss and no water: one neutral texel each.
    pub fn none(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        Self::new(device, queue, 0.0, 1, None, None, None, None, &[])
    }

    /// `values` are `vertices²` shade values, row index z, vertex 0 at `origin`; `sky`
    /// the ground's sky cover, `abyss` the voids and `medium` the water
    /// over the same vertices, `profiles` the water's profiles.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        origin: f32,
        vertices: u32,
        values: Option<&[f32]>,
        sky: Option<&[Cover]>,
        abyss: Option<&TerrainAbyss>,
        medium: Option<&WaterMedium>,
        profiles: &[WaterProfile],
    ) -> Self {
        let _span = tracing::info_span!("shade_upload").entered();
        let texels = (vertices as usize).pow(2);
        let values = values.filter(|v| v.len() == texels);
        let sky = sky.filter(|cover| cover.len() == texels);
        let (view, placement) = if values.is_some() || sky.is_some() {
            let half = crate::water::f16_bits;
            let mut bits = vec![0u16; texels * 4];
            for (i, texel) in bits.chunks_exact_mut(4).enumerate() {
                if let Some(values) = values {
                    // In the 256 steps the shade was always drawn in.
                    texel[0] = half((values[i].clamp(0.0, 1.0) * 255.0).round() / 255.0);
                }
                if let Some(cover) = sky {
                    texel[1] = half(cover[i].hidden);
                    texel[2] = half(cover[i].ground);
                    texel[3] = half(cover[i].rise);
                }
            }
            (
                upload(
                    device,
                    queue,
                    "frame shade",
                    wgpu::TextureFormat::Rgba16Float,
                    8,
                    vertices,
                    bytemuck::cast_slice(&bits),
                ),
                Some(ShadePlacement {
                    origin,
                    vertices,
                    painted: values.is_some(),
                    sky: sky.is_some(),
                }),
            )
        } else {
            (
                upload(
                    device,
                    queue,
                    "frame shade",
                    wgpu::TextureFormat::Rgba16Float,
                    8,
                    1,
                    &[0; 8],
                ),
                None,
            )
        };
        let abyss = abyss.filter(|a| a.rim.len() == (vertices as usize).pow(2));
        let (abyss_view, abyss) = match abyss {
            Some(a) => {
                let bytes: Vec<u8> = a
                    .rim
                    .iter()
                    .zip(&a.void)
                    .flat_map(|(&rim, &void)| {
                        [crate::water::f16_bits(rim), crate::water::f16_bits(void)]
                    })
                    .flat_map(u16::to_le_bytes)
                    .collect();
                (
                    upload(
                        device,
                        queue,
                        "abyss",
                        wgpu::TextureFormat::Rg16Float,
                        4,
                        vertices,
                        &bytes,
                    ),
                    Some(AbyssPlacement {
                        origin,
                        vertices,
                        color: a.color,
                        fade: a.fade,
                    }),
                )
            }
            None => (
                upload(
                    device,
                    queue,
                    "abyss",
                    wgpu::TextureFormat::Rg16Float,
                    4,
                    1,
                    &[0; 4],
                ),
                None,
            ),
        };
        let medium = medium.filter(|m| m.texels.len() == (vertices as usize).pow(2));
        let (water_view, water) = match medium {
            Some(m) => (
                upload(
                    device,
                    queue,
                    "water medium",
                    wgpu::TextureFormat::Rgba16Float,
                    8,
                    vertices,
                    bytemuck::cast_slice(&m.bits()),
                ),
                Some(WaterPlacement {
                    origin,
                    vertices,
                    top: m.top,
                }),
            ),
            None => (
                upload(
                    device,
                    queue,
                    "water medium",
                    wgpu::TextureFormat::Rgba16Float,
                    8,
                    1,
                    bytemuck::cast_slice(&[
                        crate::water::f16_bits(crate::water::medium::NO_WATER),
                        0,
                        0,
                        0,
                    ]),
                ),
                None,
            ),
        };
        let mut rows: Vec<[[f32; 4]; crate::water::PROFILE_ROWS]> =
            profiles.iter().map(crate::water::profile_rows).collect();
        if rows.is_empty() {
            rows.push([[0.0; 4]; crate::water::PROFILE_ROWS]);
        }
        let water_profiles = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("water profiles"),
            contents: bytemuck::cast_slice(&rows),
            usage: wgpu::BufferUsages::STORAGE,
        });
        Self {
            view,
            placement,
            abyss_view,
            abyss,
            water_view,
            water_profiles,
            water,
        }
    }
}

fn upload(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    label: &str,
    format: wgpu::TextureFormat,
    texel: u32,
    side: u32,
    bytes: &[u8],
) -> wgpu::TextureView {
    let size = wgpu::Extent3d {
        width: side,
        height: side,
        depth_or_array_layers: 1,
    };
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        bytes,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(side * texel),
            rows_per_image: Some(side),
        },
        size,
    );
    texture.create_view(&Default::default())
}
