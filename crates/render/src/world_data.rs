//! The world's data every lit pass reads beside the frame uniform (group 0, bindings 10 and
//! 13): the abyss of a map's voids ([`crate::terrain::TerrainAbyss`]) as a texture, and one
//! storage buffer holding the light bake's probe volume and ground light (D186) and the
//! screen-space ambient occlusion's result ([`crate::occlusion`]).
//!
//! The light and the occlusion share one buffer, read as pairs of words, because the
//! terrain's fragments already sample WebGPU's 16 textures a stage (D2), and one buffer
//! keeps group 0 at two storage bindings. Where each part starts is in the frame uniform
//! (`Frame.data`).

use crate::bake::ProbeGrid;
use crate::terrain::TerrainAbyss;
use wgpu::util::DeviceExt;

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

/// The abyss texture and the light and occlusion buffer on the GPU.
pub struct WorldData {
    /// Per terrain vertex the rim of the ledge over a void and whether it is one (RG16F);
    /// one texel without voids.
    pub abyss_view: wgpu::TextureView,
    /// `None` without voids.
    pub abyss: Option<AbyssPlacement>,
    /// The probe volume, the ground light and the occlusion, one after the other.
    pub buffer: wgpu::Buffer,
    /// The probe volume (four slabs of RGBA half floats from the buffer's start); `None`
    /// without a bake.
    pub probes: Option<ProbeGrid>,
    /// The ground's light and where its texels start in the buffer (in 4-byte words);
    /// `None` without.
    pub ground: Option<(GroundLightPlacement, u32)>,
    /// The screen occlusion's place at the buffer's end: its first word and its size in
    /// pixels, a word (an f32) a pixel; `None` without.
    pub occlusion: Option<(u32, [u32; 2])>,
    /// What the buffer holds before the occlusion, as uploaded.
    light_bytes: Vec<u8>,
}

impl WorldData {
    /// The data of a world without voids or a bake: one neutral texel and a few zero words.
    pub fn none(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        Self::new(device, queue, 0.0, 1, None)
    }

    /// `abyss`: the voids over `vertices²` terrain vertices, vertex 0 at `origin`.
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        origin: f32,
        vertices: u32,
        abyss: Option<&TerrainAbyss>,
    ) -> Self {
        let _span = tracing::info_span!("world_data_upload").entered();
        let abyss = abyss.filter(|a| a.rim.len() == (vertices as usize).pow(2));
        let (abyss_view, abyss) = match abyss {
            Some(a) => {
                let bytes: Vec<u8> = a
                    .rim
                    .iter()
                    .zip(&a.void)
                    .flat_map(|(&rim, &void)| {
                        [crate::half::f16_bits(rim), crate::half::f16_bits(void)]
                    })
                    .flat_map(u16::to_le_bytes)
                    .collect();
                (
                    upload(device, queue, vertices, &bytes),
                    Some(AbyssPlacement {
                        origin,
                        vertices,
                        color: a.color,
                        fade: a.fade,
                    }),
                )
            }
            None => (upload(device, queue, 1, &[0; 4]), None),
        };
        Self {
            abyss_view,
            abyss,
            buffer: upload_buffer(device, &[0u8; 4 * 4 * 2]),
            probes: None,
            ground: None,
            occlusion: None,
            light_bytes: Vec::new(),
        }
    }

    /// The light bake's (D186): its probe volume and the ground's light; none takes both
    /// away.
    pub fn set_baked(&mut self, device: &wgpu::Device, bake: Option<&crate::bake::LightBake>) {
        self.probes = None;
        self.ground = None;
        let mut bytes = Vec::new();
        if let Some(bake) = bake {
            let [nx, ny, nz] = bake.volume.size;
            if bake.volume_data.len() == (nx * ny * nz) as usize * 4 * 4 * 2 {
                bytes = bake.volume_data.clone();
                self.probes = Some(bake.volume);
            }
            let g = &bake.ground;
            if !g.texels.is_empty() && g.texels.len() == g.size[0] as usize * g.size[1] as usize {
                bytes.resize(bytes.len().next_multiple_of(8), 0);
                let first = (bytes.len() / 4) as u32;
                bytes.extend(g.texels.iter().flatten().flat_map(|h| h.to_le_bytes()));
                let placement = GroundLightPlacement {
                    origin: g.origin,
                    texel: g.texel,
                    size: g.size,
                };
                self.ground = Some((placement, first));
            }
        }
        if !bytes.is_empty() {
            bytes.resize(bytes.len().next_multiple_of(8).max(32), 0);
        }
        self.light_bytes = bytes;
        self.upload(device);
    }

    /// Makes room for the screen occlusion of a `size` picture after the light (or takes it
    /// away); true when the buffer changed and its bind groups must be rebuilt.
    pub fn set_occlusion(&mut self, device: &wgpu::Device, size: Option<[u32; 2]>) -> bool {
        if self.occlusion.map(|(_, s)| s) == size {
            return false;
        }
        self.occlusion = size.map(|s| (0, s));
        self.upload(device);
        true
    }

    fn upload(&mut self, device: &wgpu::Device) {
        let mut bytes = if self.light_bytes.is_empty() {
            vec![0u8; 4 * 4 * 2]
        } else {
            self.light_bytes.clone()
        };
        if let Some((first, [width, height])) = &mut self.occlusion {
            *first = (bytes.len() / 4) as u32;
            // unoccluded until the first frame's passes have run
            let pixels = *width as usize * *height as usize;
            bytes.extend(std::iter::repeat_n(1.0f32.to_le_bytes(), pixels).flatten());
            bytes.resize(bytes.len().next_multiple_of(8), 0);
        }
        self.buffer = upload_buffer(device, &bytes);
    }
}

fn upload_buffer(device: &wgpu::Device, bytes: &[u8]) -> wgpu::Buffer {
    device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("world data"),
        contents: bytes,
        usage: wgpu::BufferUsages::STORAGE,
    })
}

/// The abyss texture: `side²` RG16F texels.
fn upload(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    side: u32,
    bytes: &[u8],
) -> wgpu::TextureView {
    let size = wgpu::Extent3d {
        width: side,
        height: side,
        depth_or_array_layers: 1,
    };
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("abyss"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rg16Float,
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
            bytes_per_row: Some(side * 4),
            rows_per_image: Some(side),
        },
        size,
    );
    texture.create_view(&Default::default())
}
