//! The frame shade: a map's painted darkening, one value per terrain vertex (0 lit as
//! authored, 1 black). `scene_out` (`frame.wgsl`) multiplies every forward surface by it,
//! terrain, scenery, units, water and effects alike, so a map can keep its non-playable
//! frame below its playable ground (docs/art-direction.md).
//!
//! Without a terrain the texture is one empty texel and the frame uniform turns the lookup
//! off.
//!
//! Beside it, the abyss of a map's voids ([`crate::terrain::TerrainAbyss`]): per terrain
//! vertex the rim of the ledge over a void and whether it is one (RG16F), from which
//! `scene_out` fades every surface under a rim into the abyss colour. Without voids it is
//! one texel and the uniform turns it off.

use crate::terrain::TerrainAbyss;
use wgpu::util::DeviceExt;

/// Where a world's shade texture lies, for the frame uniform.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShadePlacement {
    /// World x and z of vertex 0, and vertices per side.
    pub origin: f32,
    pub vertices: u32,
    /// The map paints a frame shade.
    pub painted: bool,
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

/// Where a world's ground light lies ([`crate::bake::GroundLight`]), for the frame uniform.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GroundLightPlacement {
    /// World x and z of texel 0's low corner, metres a texel, texels along x and z.
    pub origin: [f32; 2],
    pub texel: f32,
    pub size: [u32; 2],
}

/// The shade and abyss textures on the GPU.
pub struct ShadeGpu {
    pub view: wgpu::TextureView,
    /// `None` without a terrain.
    pub placement: Option<ShadePlacement>,
    pub abyss_view: wgpu::TextureView,
    /// `None` without voids.
    pub abyss: Option<AbyssPlacement>,
    /// The volume's baked light ([`crate::landscape::VolumeFile`]) as packed half floats;
    /// one neutral voxel per slab without.
    pub volume_buffer: wgpu::Buffer,
    /// `None` without baked light in the volume.
    pub volume: Option<crate::landscape::VolumeFile>,
    /// The fog slab and where its shape map starts in `volume_buffer` (in 4-byte words);
    /// `None` without.
    pub fog: Option<(crate::landscape::FogVolumeFile, u32)>,
    /// The ground's baked light ([`crate::bake::GroundLight`]) and where its texels start in
    /// `volume_buffer` (in 4-byte words); `None` without.
    pub ground: Option<(GroundLightPlacement, u32)>,
    /// What `volume_buffer` holds, each part as uploaded: the volume's light, the ground's
    /// light and the fog's shape map (the buffer is rebuilt round them when one changes or
    /// the screen occlusion's size does).
    volume_part: Vec<u8>,
    ground_part: Vec<u8>,
    fog_part: Vec<u8>,
    volume_bytes: Vec<u8>,
    /// The screen occlusion's place at the end of `volume_buffer` ([`crate::occlusion`]): its
    /// first word and its size in pixels, a word (an f32) a pixel; `None` without.
    pub occlusion: Option<(u32, [u32; 2])>,
}

impl ShadeGpu {
    /// No shade and no abyss: one neutral texel each.
    pub fn none(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        Self::new(device, queue, 0.0, 1, None, None)
    }

    /// `values` are `vertices²` shade values, row index z, vertex 0 at `origin`; `abyss`
    /// the voids over the same vertices.
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        origin: f32,
        vertices: u32,
        values: Option<&[f32]>,
        abyss: Option<&TerrainAbyss>,
    ) -> Self {
        let _span = tracing::info_span!("shade_upload").entered();
        let texels = (vertices as usize).pow(2);
        let values = values.filter(|v| v.len() == texels);
        let (view, placement) = if let Some(values) = values {
            let half = crate::water::f16_bits;
            let mut bits = vec![0u16; texels * 4];
            for (i, texel) in bits.chunks_exact_mut(4).enumerate() {
                // In the 256 steps the shade was always drawn in.
                texel[0] = half((values[i].clamp(0.0, 1.0) * 255.0).round() / 255.0);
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
                    painted: true,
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
        Self {
            view,
            placement,
            abyss_view,
            abyss,
            volume_buffer: upload_volume(device, &[0u8; 4 * 4 * 2]),
            volume: None,
            fog: None,
            ground: None,
            volume_part: Vec::new(),
            ground_part: Vec::new(),
            fog_part: Vec::new(),
            volume_bytes: Vec::new(),
            occlusion: None,
        }
    }

    /// The volume's baked light: four slabs of RGBA half floats ([`crate::landscape::VolumeFile`]),
    /// then the fog slab's shape map as f32 ([`crate::landscape::FogVolumeFile`]).
    pub fn set_volume(
        &mut self,
        device: &wgpu::Device,
        volume: Option<(&crate::landscape::VolumeFile, &[u8])>,
        fog: Option<(&crate::landscape::FogVolumeFile, &[f32])>,
    ) {
        self.volume = None;
        self.volume_part.clear();
        if let Some((file, data)) = volume {
            let [nx, ny, nz] = file.size;
            if data.len() == (nx * ny * nz) as usize * 4 * 4 * 2 {
                self.volume_part = data.to_vec();
                self.volume = Some(*file);
            } else {
                tracing::warn!(len = data.len(), "volume light: wrong size, skipped");
            }
        }
        self.fog = fog.map(|(file, _)| (*file, 0));
        self.fog_part = fog.map_or_else(Vec::new, |(_, map)| {
            map.iter().flat_map(|v| v.to_le_bytes()).collect()
        });
        self.pack_volume(device);
    }

    /// The light bake's (D186): its probe volume in place of the volume's light, and the
    /// ground's light; none takes both away. The fog's shape map stays.
    pub fn set_baked(&mut self, device: &wgpu::Device, bake: Option<&crate::bake::LightBake>) {
        self.volume = None;
        self.volume_part.clear();
        self.ground = None;
        self.ground_part.clear();
        if let Some(bake) = bake {
            let [nx, ny, nz] = bake.volume.size;
            if bake.volume_data.len() == (nx * ny * nz) as usize * 4 * 4 * 2 {
                self.volume_part = bake.volume_data.clone();
                self.volume = Some(bake.volume);
            }
            let g = &bake.ground;
            if !g.texels.is_empty() && g.texels.len() == g.size[0] as usize * g.size[1] as usize {
                self.ground_part = g
                    .texels
                    .iter()
                    .flatten()
                    .flat_map(|h| h.to_le_bytes())
                    .collect();
                let placement = GroundLightPlacement {
                    origin: g.origin,
                    texel: g.texel,
                    size: g.size,
                };
                self.ground = Some((placement, 0));
            }
        }
        self.pack_volume(device);
    }

    /// Lays the volume's light, the ground's light and the fog's shape map one after the
    /// other (each from a pair of words: the shader reads the buffer as pairs) and uploads
    /// them.
    fn pack_volume(&mut self, device: &wgpu::Device) {
        let mut bytes = self.volume_part.clone();
        if let Some((_, first)) = &mut self.ground {
            bytes.resize(bytes.len().next_multiple_of(8), 0);
            *first = (bytes.len() / 4) as u32;
            bytes.extend_from_slice(&self.ground_part);
        }
        if let Some((_, first)) = &mut self.fog {
            bytes.resize(bytes.len().next_multiple_of(8), 0);
            *first = (bytes.len() / 4) as u32;
            bytes.extend_from_slice(&self.fog_part);
        }
        if !bytes.is_empty() {
            bytes.resize(bytes.len().next_multiple_of(8).max(32), 0);
        }
        self.volume_bytes = bytes;
        self.upload_volume(device);
    }

    /// Makes room for the screen occlusion of a `size` picture after the volume's data (or
    /// takes it away); true when the buffer changed and its bind groups must be rebuilt.
    pub fn set_occlusion(&mut self, device: &wgpu::Device, size: Option<[u32; 2]>) -> bool {
        if self.occlusion.map(|(_, s)| s) == size {
            return false;
        }
        self.occlusion = size.map(|s| (0, s));
        self.upload_volume(device);
        true
    }

    fn upload_volume(&mut self, device: &wgpu::Device) {
        let mut bytes = if self.volume_bytes.is_empty() {
            vec![0u8; 4 * 4 * 2]
        } else {
            self.volume_bytes.clone()
        };
        if let Some((first, [width, height])) = &mut self.occlusion {
            *first = (bytes.len() / 4) as u32;
            // unoccluded until the first frame's passes have run
            let pixels = *width as usize * *height as usize;
            bytes.extend(std::iter::repeat_n(1.0f32.to_le_bytes(), pixels).flatten());
            bytes.resize(bytes.len().next_multiple_of(8), 0);
        }
        self.volume_buffer = upload_volume(device, &bytes);
    }
}

/// Four slabs of (x, height, z) RGBA half-float voxels, stacked (slab, height, z, x).
fn upload_volume(device: &wgpu::Device, bytes: &[u8]) -> wgpu::Buffer {
    device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("volume light"),
        contents: bytes,
        usage: wgpu::BufferUsages::STORAGE,
    })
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
