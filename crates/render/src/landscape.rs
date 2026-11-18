//! The landscape (docs/renderer.md, the lighting model, D182): the ground drawn as Unreal draws a
//! landscape. A heightmap is one grid; its ground is up to [`MAX_LAYERS`] layers, each an
//! albedo, normal and mask (roughness in green) at its own tiling, normal intensity and
//! roughness, mixed per pixel by painted weight maps. Nothing is mixed ahead of time.
//!
//! A map names a landscape asset (`landscape.ground`); its data files are the description
//! (`data.bin`, JSON), the heights (`data_2.bin`, f32 per sample, row by row along x) and
//! the weights (`data_3.bin`, 8 bytes per sample, one per layer).

use crate::{device::GpuFeatures, targets};
use anyhow::{Context, Result, bail};
use serde::Deserialize;
use wgpu::util::DeviceExt;

/// Most layers a landscape mixes.
pub const MAX_LAYERS: usize = 8;

/// One ground layer: the pack entries of its images and how it is laid.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LandscapeLayer {
    pub albedo: String,
    pub normal: String,
    pub mask: String,
    /// Repeats per metre.
    pub tiling: f32,
    #[serde(default = "one")]
    pub normal_intensity: f32,
    /// The mask's roughness (green) times this.
    #[serde(default = "one")]
    pub roughness: f32,
    /// A roughness of its own instead of the mask's.
    #[serde(default)]
    pub roughness_fixed: Option<f32>,
    /// The albedo's linear tint.
    #[serde(default = "white")]
    pub tint: [f32; 3],
    /// The albedo times this.
    #[serde(default = "one")]
    pub brightness: f32,
    /// The albedo towards its luminance by this (negative saturates).
    #[serde(default)]
    pub desaturation: f32,
    /// Unreal's landscape height blend: the layer's weight becomes
    /// clamp(2 × weight − 1 + this × height^contrast, 0.0001, 1), its height the mask's
    /// alpha; without it the layer's weight counts as it is.
    #[serde(default)]
    pub blend_amount: Option<f32>,
    /// The height blend's contrast (the height's exponent).
    #[serde(default)]
    pub blend_contrast: f32,
    /// Turns the layer's images by this share of a full turn about the middle of a repeat.
    #[serde(default)]
    pub rotation: f32,
    /// Random tile rotation: a second sample turned by this share of a turn, chosen over
    /// the first where the landscape's tile noise (`tileNoise`) and its height say.
    #[serde(default)]
    pub secondary_rotation: Option<f32>,
    /// Ambient occlusion from the mask's blue: blue^intensity, applied by
    /// mix(occlusion, 1, amount) to the colour (amount 1: none).
    #[serde(default = "one")]
    pub ao_intensity: f32,
    #[serde(default = "one")]
    pub ao_amount: f32,
    /// Unreal's specularity (0.5 by default there), mixed towards the albedo's red by
    /// `specular_from_albedo`; set on any layer, the ground's specular follows Unreal's
    /// virtual texture (none on level ground, more on slopes).
    #[serde(default)]
    pub specular: Option<f32>,
    #[serde(default)]
    pub specular_from_albedo: f32,
    /// The layer (index) whose height this layer's roughness weight blends with, where the
    /// material's roughness blend reads another layer's height than its colour blend does.
    #[serde(default)]
    pub roughness_height_from: Option<u32>,
}

fn white() -> [f32; 3] {
    [1.0; 3]
}

fn one() -> f32 {
    1.0
}

/// A landscape's description file.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LandscapeFile {
    /// World x, z of the first sample.
    pub origin: [f32; 2],
    /// Metres between samples.
    pub spacing: f32,
    /// Samples along x and z.
    pub size: [u32; 2],
    pub layers: Vec<LandscapeLayer>,
    /// Baked light (Unreal's lightmaps), when the landscape carries it.
    #[serde(default)]
    pub lightmap: Option<LightmapFile>,
    /// The baked light of everything else (Unreal's volumetric lightmap), when it carries it.
    #[serde(default)]
    pub volume: Option<VolumeFile>,
    /// Decals painted over the ground (Unreal's runtime virtual texture decals).
    #[serde(default)]
    pub decals: Option<DecalsFile>,
    /// A slab of lit fog over the ground (Unreal's volume fog material), when it carries it.
    #[serde(default)]
    pub fog: Option<FogVolumeFile>,
    /// The layers' texture frame: uv = axes × ((x, z) − origin), in metres; the world's x
    /// and z when absent.
    #[serde(default)]
    pub uv_frame: Option<UvFrame>,
    /// The noise that picks a random tile rotation's sample (Unreal's per-layer second
    /// rotation), sampled at the texture frame times `scale`.
    #[serde(default)]
    pub tile_noise: Option<TileNoise>,
    /// Unreal's runtime virtual texture: the layers are drawn into it at this texel size
    /// (metres) and read back at its finest level, so they are sampled at this size, not at
    /// the screen's.
    #[serde(default)]
    pub texel: Option<f32>,
    /// The point the virtual texture pass's view vectors run to, which its specularity depends
    /// on. Unreal draws the virtual texture in an orthographic view, where it applies no view
    /// origin, so the vector from a surface to the view is the one to the world's origin: that
    /// origin here (x, y, z), then 1.
    #[serde(default)]
    pub virtual_texture_view: Option<[f32; 4]>,
    /// The baked light of the map's placed models (Unreal's lightmaps of its static meshes),
    /// when it carries it.
    #[serde(default)]
    pub meshes: Option<MeshLightmapsFile>,
    /// The ground's normal stored per sample (`data_10.bin`, two f32: its x along the texture
    /// frame's u, its y along v; z rebuilt), as Unreal's heightmaps carry it. Its passes read
    /// this between samples and never derive a normal from the heights.
    #[serde(default)]
    pub normals: bool,
}

/// The baked light of a map's placed models: Unreal's lightmaps (high quality, both halves),
/// sky occlusion and the stationary sun's shadow maps, packed into pages (`data_8.bin`, RGBA8,
/// `pages` × `page_size`), and one entry per baked object (`data_9.bin`, [`MESH_ENTRY_WORDS`]
/// f32 each) saying where its light lies in them and how it decodes. A placed object names its
/// entry (`AuthoredObject::baked`); its model's second texture coordinates are looked up there.
///
/// An entry, as vec4s: where in its page the high-quality lightmap's texture lies (uv scale,
/// uv offset), the same for the sky occlusion's and the shadow map's; (the three's pages, the
/// shadow map's inverse penumbra; a shadow page below 0: no shadow map); (the lightmap's
/// coordinate scale, the shadow map's); the two coefficients' scale, add, scale, add.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MeshLightmapsFile {
    pub page_size: [u32; 2],
    pub pages: u32,
    pub entries: u32,
}

/// f32 words of one entry of [`MeshLightmapsFile`].
pub const MESH_ENTRY_WORDS: usize = 36;

/// [`MeshLightmapsFile`] with its pages and entries.
#[derive(Debug, Clone, PartialEq)]
pub struct MeshLightmaps {
    pub file: MeshLightmapsFile,
    pub pages: Vec<u8>,
    pub entries: Vec<f32>,
}

/// A texture frame on the ground.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UvFrame {
    pub origin: [f32; 2],
    pub axes: [[f32; 2]; 2],
}

/// The random tile rotation's noise: a pack image, its channel (0–3), repeats per metre.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TileNoise {
    pub image: String,
    pub channel: u32,
    pub scale: f32,
}

/// A box of lit fog (`data_7.bin`: its shape map, `size`² f32, row by row along v): the
/// fog fills the box from its floor up to `base + shape × thickness` of its height
/// (the shape map's value at the point, raised to `shape_power`), its density
/// `extinction` per metre fading to nothing over `soften` of the box's height under that
/// top. It scatters the sun's and the sky's light with its colour, from `color_low` at
/// the box's floor to `color_high` at its top.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FogVolumeFile {
    pub min: [f32; 3],
    pub max: [f32; 3],
    pub extinction: f32,
    pub base: f32,
    pub thickness: f32,
    pub soften: f32,
    pub soften_power: f32,
    pub shape_power: f32,
    pub color_low: [f32; 3],
    pub color_high: [f32; 3],
    pub color_power: f32,
    /// The shape map's texels per side.
    pub size: u32,
    /// The map's uv from world (x, z): uv = uv_axes × (x − centre.x, z − centre.z) + 0.5.
    pub centre: [f32; 2],
    pub uv_axes: [[f32; 2]; 2],
    /// The sun's light it scatters (Unreal's volumetric scattering intensity) and the
    /// phase's forward lean (Henyey–Greenstein g).
    pub sun_scattering: f32,
    pub phase: f32,
}

/// Decals over the ground: their materials (extra layers of the landscape's arrays, the
/// albedo's alpha their opacity) and where each lies.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DecalsFile {
    pub materials: Vec<DecalMaterial>,
    pub decals: Vec<Decal>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DecalMaterial {
    pub albedo: String,
    pub normal: String,
    pub mask: String,
    #[serde(default = "white")]
    pub tint: [f32; 3],
    #[serde(default)]
    pub desaturation: f32,
    #[serde(default = "one")]
    pub brightness: f32,
    #[serde(default = "one")]
    pub normal_intensity: f32,
    /// Its roughness, as Unreal's decal material makes it: the mask's green times
    /// `roughness` plus `roughness_amount`, pushed through `roughness_contrast`
    /// (saturate(lerp(−c, 1 + c, x))).
    #[serde(default = "one")]
    pub roughness: f32,
    #[serde(default)]
    pub roughness_amount: f32,
    #[serde(default)]
    pub roughness_contrast: f32,
}

/// One decal: its texture's (u, v) = `uv` × (x − centre x, z − centre z) + 0.5. A
/// negative material cuts a round hole in the landscape instead (Unreal's landscape hole
/// planes), where a model below shows through.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Decal {
    pub centre: [f32; 2],
    pub uv: [[f32; 2]; 2],
    pub material: i32,
    pub height: f32,
}

/// Metres a decal cell spans.
const DECAL_CELL: f32 = 8.0;

/// The decals as the shader reads them, one array of vec4: per material its look (tint
/// times brightness, desaturation) and its normal strength and roughness; per decal its
/// centre and map, its material and height; per cell of [`DECAL_CELL`] metres the start
/// and count of its decals in the list that follows, four indices a vec4.
fn decal_buffer(desc: &LandscapeDesc) -> (Vec<[f32; 4]>, [f32; 4], [u32; 4]) {
    let Some(file) = desc.decals.as_ref().filter(|d| !d.decals.is_empty()) else {
        return (vec![[0.0; 4]], [0.0; 4], [0; 4]);
    };
    let [ox, oz] = desc.origin;
    let extent = |n: u32| (n.max(2) - 1) as f32 * desc.spacing;
    let across = (extent(desc.size[0]) / DECAL_CELL).ceil().max(1.0) as usize;
    let down = (extent(desc.size[1]) / DECAL_CELL).ceil().max(1.0) as usize;
    let mut data: Vec<[f32; 4]> = Vec::new();
    for m in &file.materials {
        let k = m.brightness;
        data.push([m.tint[0] * k, m.tint[1] * k, m.tint[2] * k, m.desaturation]);
        data.push([
            m.normal_intensity,
            m.roughness,
            m.roughness_amount,
            m.roughness_contrast,
        ]);
    }
    let decals_at = data.len();
    let mut cells: Vec<Vec<u32>> = vec![Vec::new(); across * down];
    for (i, d) in file.decals.iter().enumerate() {
        data.push([d.centre[0], d.centre[1], d.uv[0][0], d.uv[0][1]]);
        data.push([d.uv[1][0], d.uv[1][1], d.material as f32, d.height]);
        // its corners on the ground: the inverse map of uv 0 and 1
        let [[a, b], [c, e]] = d.uv;
        let det = a * e - b * c;
        if det.abs() < 1e-9 {
            continue;
        }
        let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
        for (u, v) in [(-0.5, -0.5), (0.5, -0.5), (-0.5, 0.5), (0.5, 0.5)] {
            let x = d.centre[0] + (e * u - b * v) / det;
            let z = d.centre[1] + (-c * u + a * v) / det;
            lo = [lo[0].min(x), lo[1].min(z)];
            hi = [hi[0].max(x), hi[1].max(z)];
        }
        let cell = |v: f32, o: f32, n: usize| {
            (((v - o) / DECAL_CELL).floor().max(0.0) as usize).min(n - 1)
        };
        for cz in cell(lo[1], oz, down)..=cell(hi[1], oz, down) {
            for cx in cell(lo[0], ox, across)..=cell(hi[0], ox, across) {
                cells[cz * across + cx].push(i as u32);
            }
        }
    }
    let cells_at = data.len();
    let mut list: Vec<u32> = Vec::new();
    for c in &cells {
        data.push([list.len() as f32, c.len() as f32, 0.0, 0.0]);
        list.extend(c);
    }
    for chunk in list.chunks(4) {
        let mut v = [0.0; 4];
        for (k, &i) in chunk.iter().enumerate() {
            v[k] = i as f32;
        }
        data.push(v);
    }
    (
        data,
        [ox, oz, DECAL_CELL, across as f32],
        [
            down as u32,
            desc.layers.len() as u32,
            decals_at as u32,
            cells_at as u32,
        ],
    )
}

/// Baked light in the air over the landscape (`data_6.bin`): a grid of `size` voxels
/// (x, height, z) `step` metres apart from `origin`, four slabs of RGBA half floats stacked
/// along the texture's depth, each (height, z, x): the diffuse light's constant term per
/// colour and the sky's visibility; then per colour its linear terms along x, y, z with the
/// sky's bent normal's x, y, z in the last channels.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct VolumeFile {
    pub origin: [f32; 3],
    pub step: f32,
    pub size: [u32; 3],
}

/// A landscape's baked light: Unreal's high-quality lightmaps (`data_4.bin`, RGBA8, each
/// `hq_size`, both halves) and sky occlusion (`data_5.bin`, RGBA8, each `sky_size`), and per
/// section where its light lies in them and how it decodes.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LightmapFile {
    pub hq_size: [u32; 2],
    pub hq_count: u32,
    pub sky_size: [u32; 2],
    pub sky_count: u32,
    /// Quads a section spans, and the sections across (u, along samples' z reversed) and
    /// down (v, along samples' x), from the section at [0, 0].
    pub section_quads: u32,
    pub sections_across: [u32; 2],
    pub sections: Vec<LightmapSection>,
    /// Unreal's coordinates inside a section's region: u = quads × scale + bias (its
    /// lightmaps carry a border copied from their neighbours); without, (quads + ½) / verts.
    #[serde(default)]
    pub uv: Option<[f32; 2]>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LightmapSection {
    /// Its place among the sections: [u, v].
    pub at: [u32; 2],
    pub hq: u32,
    /// Its sky occlusion texture; none without.
    pub sky: Option<u32>,
    /// Unreal's decode: the two high-quality coefficients' scale and add.
    pub scale: [[f32; 4]; 2],
    pub add: [[f32; 4]; 2],
    pub coord_scale: [f32; 2],
    pub coord_bias: [f32; 2],
    /// The stationary sun's baked shadow map (Unreal's static shadow of a stationary light, a
    /// distance field in one channel): its layer of the lightmaps, its place there, and the
    /// inverse penumbra it is sharpened over. None: the live shadow.
    #[serde(default)]
    pub shadow: Option<u32>,
    #[serde(default)]
    pub shadow_scale: [f32; 2],
    #[serde(default)]
    pub shadow_bias: [f32; 2],
    #[serde(default)]
    pub shadow_penumbra: f32,
    /// The layers this section mixes (bit i: layer i), as Unreal's per-section material does
    /// whatever their painted weight. None: the layers painted here.
    #[serde(default)]
    pub layers: Option<u32>,
}

/// What [`LandscapeGpu`] draws.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LandscapeDesc {
    pub origin: [f32; 2],
    pub spacing: f32,
    pub size: [u32; 2],
    /// World height per sample, row by row along x.
    pub heights: Vec<f32>,
    /// Layer weights per sample (0–255).
    pub weights: Vec<[u8; MAX_LAYERS]>,
    pub layers: Vec<LandscapeLayer>,
    /// Baked light with its textures (RGBA8, all lightmaps, then all sky occlusion).
    pub lightmap: Option<(LightmapFile, Vec<u8>, Vec<u8>)>,
    /// The volume's baked light with its half floats.
    pub volume: Option<(VolumeFile, Vec<u8>)>,
    pub decals: Option<DecalsFile>,
    /// The fog slab with its shape map.
    pub fog: Option<(FogVolumeFile, Vec<f32>)>,
    pub uv_frame: Option<UvFrame>,
    pub tile_noise: Option<TileNoise>,
    pub texel: Option<f32>,
    pub virtual_texture_view: Option<[f32; 4]>,
    /// The placed models' baked light.
    pub meshes: Option<MeshLightmaps>,
    /// The ground's stored normal per sample (x along u, y along v), when it carries one.
    pub normals: Option<Vec<[f32; 2]>>,
}

impl LandscapeDesc {
    /// The landscape asset `id` from the pack.
    pub fn load(pack: &canopy_assets::Pack, id: &str) -> Result<Self> {
        let data = |n: u32| -> Result<Vec<u8>> {
            let name = if n == 1 {
                format!("{id}/data.bin")
            } else {
                format!("{id}/data_{n}.bin")
            };
            Ok(pack
                .get(&name)
                .with_context(|| name.clone())?
                .data()
                .to_vec())
        };
        // The pack pads data to its alignment: the description ends at its last brace, the
        // grids at their sample counts.
        let text = data(1)?;
        let end = text
            .iter()
            .rposition(|&b| b == b'}')
            .map_or(text.len(), |i| i + 1);
        let file: LandscapeFile =
            serde_json::from_slice(&text[..end]).with_context(|| format!("{id}: description"))?;
        let [nx, nz] = file.size;
        let samples = nx as usize * nz as usize;
        let mut raw = data(2)?;
        raw.truncate(samples * 4);
        let heights: Vec<f32> = raw
            .chunks_exact(4)
            .map(|c| f32::from_le_bytes(c.try_into().expect("4 bytes")))
            .collect();
        let mut raw = data(3)?;
        raw.truncate(samples * MAX_LAYERS);
        if heights.len() != samples || raw.len() != samples * MAX_LAYERS {
            bail!(
                "{id}: {nx}×{nz} samples, {} heights, {} weight bytes",
                heights.len(),
                raw.len()
            );
        }
        if file.layers.is_empty() || file.layers.len() > MAX_LAYERS {
            bail!("{id}: 1–{MAX_LAYERS} layers");
        }
        let weights = raw
            .chunks_exact(MAX_LAYERS)
            .map(|c| c.try_into().expect("8 bytes"))
            .collect();
        let lightmap = match file.lightmap {
            Some(l) => {
                let mut hq = data(4)?;
                hq.truncate((l.hq_size[0] * l.hq_size[1] * 4 * l.hq_count) as usize);
                let mut sky = data(5)?;
                sky.truncate((l.sky_size[0] * l.sky_size[1] * 4 * l.sky_count) as usize);
                Some((l, hq, sky))
            }
            None => None,
        };
        let volume = match file.volume {
            Some(v) => {
                let mut bytes = data(6)?;
                bytes.truncate((v.size[0] * v.size[1] * v.size[2]) as usize * 4 * 4 * 2);
                Some((v, bytes))
            }
            None => None,
        };
        let fog = match file.fog {
            Some(f) => {
                let mut raw = data(7)?;
                raw.truncate((f.size * f.size) as usize * 4);
                let map: Vec<f32> = raw
                    .chunks_exact(4)
                    .map(|c| f32::from_le_bytes(c.try_into().expect("4 bytes")))
                    .collect();
                if map.len() != (f.size * f.size) as usize {
                    bail!("{id}: fog shape map of {} texels", map.len());
                }
                Some((f, map))
            }
            None => None,
        };
        let meshes = match file.meshes {
            Some(m) => {
                let mut pages = data(8)?;
                let want = (m.page_size[0] * m.page_size[1] * 4) as usize * m.pages as usize;
                pages.truncate(want);
                let mut raw = data(9)?;
                raw.truncate(m.entries as usize * MESH_ENTRY_WORDS * 4);
                let entries: Vec<f32> = raw
                    .chunks_exact(4)
                    .map(|c| f32::from_le_bytes(c.try_into().expect("4 bytes")))
                    .collect();
                if pages.len() != want || entries.len() != m.entries as usize * MESH_ENTRY_WORDS {
                    bail!(
                        "{id}: mesh lightmaps of {} page bytes, {} entry words",
                        pages.len(),
                        entries.len()
                    );
                }
                Some(MeshLightmaps {
                    file: m,
                    pages,
                    entries,
                })
            }
            None => None,
        };
        let normals = if file.normals {
            let mut raw = data(10)?;
            raw.truncate(samples * 8);
            let normals: Vec<[f32; 2]> = raw
                .chunks_exact(8)
                .map(|c| {
                    [
                        f32::from_le_bytes(c[..4].try_into().expect("4 bytes")),
                        f32::from_le_bytes(c[4..].try_into().expect("4 bytes")),
                    ]
                })
                .collect();
            if normals.len() != samples {
                bail!(
                    "{id}: {} stored normals for {samples} samples",
                    normals.len()
                );
            }
            Some(normals)
        } else {
            None
        };
        Ok(Self {
            origin: file.origin,
            spacing: file.spacing,
            size: file.size,
            heights,
            weights,
            layers: file.layers,
            lightmap,
            volume,
            decals: file.decals,
            fog,
            uv_frame: file.uv_frame,
            tile_noise: file.tile_noise,
            texel: file.texel,
            virtual_texture_view: file.virtual_texture_view,
            meshes,
            normals,
        })
    }

    pub fn vertices(&self) -> u32 {
        self.size[0] * self.size[1]
    }
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct LandUniform {
    grid: [f32; 4],
    counts: [u32; 4],
    lightmap: [f32; 4],
    layer: [[f32; 4]; MAX_LAYERS],
    // per layer: albedo tint times brightness, desaturation
    look: [[f32; 4]; MAX_LAYERS],
    blend: [[f32; 4]; MAX_LAYERS],
    // baked light: Unreal's scale and bias inside a section (quads), 1 when set, 0
    lightmap_uv: [f32; 4],
    // decals: x, z of the cells' corner, cell metres, cells across x
    decal: [f32; 4],
    // decals: cells across z, first decal layer, offsets of the decals and the cells in the
    // decal buffer (the list follows the cells)
    decal_counts: [u32; 4],
    // per layer: rotation and second rotation (turns), 1 with a second rotation, 1 height blended
    turn: [[f32; 4]; MAX_LAYERS],
    // per layer: occlusion intensity and amount, specularity (< 0: none), from albedo
    shade: [[f32; 4]; MAX_LAYERS],
    // per layer: the layer whose height the roughness weight blends with (its own by default)
    rough_height: [[u32; 4]; MAX_LAYERS],
    // texture frame: origin, 1 when set, the tile noise's layer in the mask array; its axes
    uv_origin: [f32; 4],
    uv_axes: [f32; 4],
    // tile noise: repeats per metre, channel, 1 when set, 1 with Unreal's specular
    noise: [f32; 4],
    // the virtual texture's texel (metres), 1 when set; 1 with stored normals
    texel: [f32; 4],
    // the point the virtual texture pass's view vectors run to (xyz), 1 when set
    vt_view: [f32; 4],
}

fn decal_materials_len(desc: &LandscapeDesc) -> usize {
    desc.decals.as_ref().map_or(0, |d| d.materials.len())
}

/// One section's baked light as the shader reads it.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct SectionUniform {
    scale0: [f32; 4],
    add0: [f32; 4],
    scale1: [f32; 4],
    add1: [f32; 4],
    coord: [f32; 4],
    textures: [u32; 4],
    /// The shadow map's place (scale xy, bias zw).
    shadow: [f32; 4],
    /// x: its inverse penumbra.
    shadow_look: [f32; 4],
}

/// A landscape on the GPU.
/// The ground's own material as a picture from above, around what the view looks at: its base
/// colour and specular in one texture, its normal's two level components, its roughness and
/// where ground was drawn in the other (Unreal's runtime virtual texture of the ground, which
/// the main pass reads at level 0 and layered rock lerps to). Two levels: the fine at the
/// virtual texture's texel, the coarse at twice it, each a square of 4096 texels round the
/// view's focus. Each scrolls as a ring over the world: when the view moves, only the strips
/// of ground that came into it are drawn (one strip an axis a frame), and a point's place in
/// the picture is its world position modulo the square (`frame.wgsl ground_picture_at`).
/// The ground, its occlusion prepass and rock read it.
pub struct GroundPicture {
    /// The picture, to read: one array of four layers, each level's colour (sRGB-encoded in
    /// the shader, as one texture holds both kinds) then each level's normal.
    pub view: wgpu::TextureView,
    /// Each level's colour and normal layer, to draw into.
    colour_layers: Vec<wgpu::TextureView>,
    normal_layers: Vec<wgpu::TextureView>,
    /// Texels per side (1: no picture).
    side: u32,
    /// The fine level's texel on the ground, metres.
    texel: f32,
}

impl GroundPicture {
    /// Texels per side: 63 m of ground at Unreal's virtual texture texel of 1.54 cm (the coarse
    /// level 126 m).
    const SIDE: u32 = 4096;
    /// Texels on a side of the strips it scrolls by (one metre at the fine level).
    const STEP: u32 = 64;
    const LEVELS: usize = 2;

    /// The picture for a world: at the landscape's own virtual texture texel, or none.
    pub fn new(device: &wgpu::Device, landscape: Option<&LandscapeDesc>) -> Self {
        let texel = landscape.and_then(|l| l.texel);
        let side = if texel.is_some() { Self::SIDE } else { 1 };
        Self::with_side(device, side, texel.unwrap_or(1.0))
    }

    /// A block terrain's picture (`terrain.wgsl fs_picture` draws it once, whole): its fine
    /// level spans the terrain's `span` metres, [`Self::TERRAIN_TEXELS`] a metre (at most
    /// [`Self::TERRAIN_MAX`] a side); a point's place in it is its position modulo the span,
    /// as the landscape's ring. None: the 1-texel stand-in.
    pub fn for_terrain(device: &wgpu::Device, span: Option<u32>) -> Self {
        match span {
            Some(span) => {
                let side = (span * Self::TERRAIN_TEXELS).clamp(1, Self::TERRAIN_MAX);
                Self::with_side(device, side, span as f32 / side as f32)
            }
            None => Self::with_side(device, 1, 1.0),
        }
    }

    /// Texels a metre of a block terrain's picture, and the most a side.
    const TERRAIN_TEXELS: u32 = 4;
    const TERRAIN_MAX: u32 = 2048;

    /// Each level's colour and normal layer, to draw into.
    pub(crate) fn layers(&self, level: usize) -> (&wgpu::TextureView, &wgpu::TextureView) {
        (&self.colour_layers[level], &self.normal_layers[level])
    }

    /// Texels a side (1: no picture) and the fine level's texel, metres.
    pub(crate) fn size(&self) -> (u32, f32) {
        (self.side, self.texel)
    }

    fn with_side(device: &wgpu::Device, side: u32, texel: f32) -> Self {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("ground picture"),
            size: wgpu::Extent3d {
                width: side,
                height: side,
                depth_or_array_layers: 2 * Self::LEVELS as u32,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: Self::FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let layer = |layer: u32| {
            texture.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(wgpu::TextureViewDimension::D2),
                base_array_layer: layer,
                array_layer_count: Some(1),
                ..Default::default()
            })
        };
        let levels = Self::LEVELS as u32;
        Self {
            view: texture.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(wgpu::TextureViewDimension::D2Array),
                ..Default::default()
            }),
            colour_layers: (0..levels).map(layer).collect(),
            normal_layers: (levels..2 * levels).map(layer).collect(),
            side,
            texel,
        }
    }

    pub(crate) const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
}

/// One rectangle of the picture drawn this frame: its level, its texels (scissor) and the
/// landscape's index ranges under it.
struct PictureRect {
    level: usize,
    scissor: [u32; 4],
    ranges: Vec<std::ops::Range<u32>>,
}

/// Most rectangles drawn in a frame (the shader's `PictureStrips`).
const MAX_PICTURE_RECTS: usize = 8;

/// Quads on a side of a block, the unit the landscape is culled in.
const BLOCK: u32 = 32;

/// A block of the landscape: its range of indices and its bounds.
#[derive(Debug, Clone, Copy)]
struct Block {
    first: u32,
    count: u32,
    min: glam::Vec3,
    max: glam::Vec3,
}

/// Merged index ranges of the blocks a view draws, in block order.
fn ranges<'a>(
    blocks: &'a [Block],
    keep: impl Fn(&Block) -> bool + 'a,
) -> Vec<std::ops::Range<u32>> {
    let mut out: Vec<std::ops::Range<u32>> = Vec::new();
    for b in blocks.iter().filter(|b| keep(b)) {
        match out.last_mut() {
            Some(r) if r.end == b.first => r.end = b.first + b.count,
            _ => out.push(b.first..b.first + b.count),
        }
    }
    out
}

/// Whether a box is inside or crosses every plane (n·p + d ≥ 0 inside).
fn box_visible(planes: &[glam::Vec4], min: glam::Vec3, max: glam::Vec3) -> bool {
    planes.iter().all(|p| {
        let corner = glam::Vec3::new(
            if p.x >= 0.0 { max.x } else { min.x },
            if p.y >= 0.0 { max.y } else { min.y },
            if p.z >= 0.0 { max.z } else { min.z },
        );
        p.truncate().dot(corner) + p.w >= 0.0
    })
}

pub struct LandscapeGpu {
    /// The ground's material picture and the pipeline that draws it.
    picture: GroundPicture,
    /// Where each level of the picture lies (its low corner in strips), once drawn.
    picture_drawn: [Option<[i32; 2]>; GroundPicture::LEVELS],
    /// This frame's rectangles to draw, and where each lies (`PictureStrips`).
    picture_rects: Vec<PictureRect>,
    picture_strips: wgpu::Buffer,
    /// The picture to read (the forward and occlusion passes' group 2).
    picture_read: wgpu::BindGroup,
    picture_pipeline: wgpu::RenderPipeline,
    forward: wgpu::RenderPipeline,
    shadow: wgpu::RenderPipeline,
    /// The occlusion prepass ([`crate::occlusion`]).
    occlusion: wgpu::RenderPipeline,
    group: wgpu::BindGroup,
    indices: wgpu::Buffer,
    /// The blocks the indices are laid in, row by row.
    blocks: Vec<Block>,
    /// This frame's ranges: what the camera sees, what can shade it from the sun, what the
    /// ground's picture covers.
    camera_ranges: Vec<std::ops::Range<u32>>,
    shadow_ranges: Vec<std::ops::Range<u32>>,
    pub bytes: u64,
    /// Triangles drawn this frame by the camera's passes and the shadow's.
    pub triangles: u64,
    pub shadow_triangles: u64,
}

impl LandscapeGpu {
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        features: GpuFeatures,
        pack: &canopy_assets::Pack,
        desc: &LandscapeDesc,
        frame_layout: &wgpu::BindGroupLayout,
        picture: GroundPicture,
    ) -> Result<Self> {
        let _span = tracing::info_span!("landscape_upload").entered();
        let [nx, nz] = desc.size;
        let lm = desc.lightmap.as_ref();
        let (decal_data, decal, decal_counts) = decal_buffer(desc);
        let uniform = LandUniform {
            grid: [desc.origin[0], desc.origin[1], desc.spacing, nx as f32],
            counts: [
                nz,
                desc.layers.len() as u32,
                u32::from(lm.is_some()),
                u32::from(desc.layers.iter().any(|l| l.blend_amount.is_some())),
            ],
            lightmap: lm.map_or([0.0; 4], |(l, ..)| {
                [
                    l.section_quads as f32,
                    l.sections_across[0] as f32,
                    l.sections_across[1] as f32,
                    0.0,
                ]
            }),
            layer: std::array::from_fn(|i| match desc.layers.get(i) {
                Some(l) => [
                    l.tiling,
                    l.normal_intensity,
                    l.roughness,
                    l.roughness_fixed.unwrap_or(-1.0),
                ],
                None => [1.0, 1.0, 1.0, -1.0],
            }),
            look: std::array::from_fn(|i| match desc.layers.get(i) {
                Some(l) => [
                    l.tint[0] * l.brightness,
                    l.tint[1] * l.brightness,
                    l.tint[2] * l.brightness,
                    l.desaturation,
                ],
                None => [1.0, 1.0, 1.0, 0.0],
            }),
            blend: std::array::from_fn(|i| match desc.layers.get(i) {
                Some(l) => [l.blend_amount.unwrap_or(1.0), l.blend_contrast, 0.0, 0.0],
                None => [1.0, 0.0, 0.0, 0.0],
            }),
            lightmap_uv: lm
                .and_then(|(l, ..)| l.uv)
                .map_or([0.0; 4], |[a, b]| [a, b, 1.0, 0.0]),
            decal,
            decal_counts,
            turn: std::array::from_fn(|i| match desc.layers.get(i) {
                Some(l) => [
                    l.rotation,
                    l.secondary_rotation.unwrap_or(0.0),
                    f32::from(u8::from(l.secondary_rotation.is_some())),
                    f32::from(u8::from(l.blend_amount.is_some())),
                ],
                None => [0.0; 4],
            }),
            rough_height: std::array::from_fn(|i| {
                [
                    desc.layers
                        .get(i)
                        .and_then(|l| l.roughness_height_from)
                        .unwrap_or(i as u32),
                    0,
                    0,
                    0,
                ]
            }),
            shade: std::array::from_fn(|i| match desc.layers.get(i) {
                Some(l) => [
                    l.ao_intensity,
                    l.ao_amount,
                    l.specular.unwrap_or(-1.0),
                    l.specular_from_albedo,
                ],
                None => [1.0, 1.0, -1.0, 0.0],
            }),
            uv_origin: {
                let noise_layer = (desc.layers.len() + decal_materials_len(desc)) as f32;
                desc.uv_frame.map_or([0.0, 0.0, 0.0, noise_layer], |f| {
                    [f.origin[0], f.origin[1], 1.0, noise_layer]
                })
            },
            uv_axes: desc.uv_frame.map_or([1.0, 0.0, 0.0, 1.0], |f| {
                [f.axes[0][0], f.axes[0][1], f.axes[1][0], f.axes[1][1]]
            }),
            noise: [
                desc.tile_noise.as_ref().map_or(0.0, |n| n.scale),
                desc.tile_noise
                    .as_ref()
                    .map_or(0.0, |n| n.channel.min(3) as f32),
                f32::from(u8::from(desc.tile_noise.is_some())),
                f32::from(u8::from(desc.layers.iter().any(|l| l.specular.is_some()))),
            ],
            texel: {
                let stored = f32::from(u8::from(desc.normals.is_some()));
                desc.texel
                    .map_or([0.0, 0.0, stored, 0.0], |t| [t, 1.0, stored, 0.0])
            },
            vt_view: desc.virtual_texture_view.unwrap_or([0.0; 4]),
        };
        let uniform_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("landscape"),
            contents: bytemuck::bytes_of(&uniform),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let plain = |label, format, bytes: &[u8]| {
            device.create_texture_with_data(
                queue,
                &wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d {
                        width: nx,
                        height: nz,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                },
                wgpu::util::TextureDataOrder::LayerMajor,
                bytes,
            )
        };
        // the height, and the stored normal's x and y beside it
        let samples: Vec<[f32; 4]> = desc
            .heights
            .iter()
            .enumerate()
            .map(|(i, &h)| {
                let n = desc.normals.as_ref().map_or([0.0; 2], |n| n[i]);
                [h, n[0], n[1], 0.0]
            })
            .collect();
        let heights = plain(
            "landscape heights",
            wgpu::TextureFormat::Rgba32Float,
            bytemuck::cast_slice(&samples),
        );
        let half = |off: usize| -> Vec<u8> {
            desc.weights
                .iter()
                .flat_map(|w| w[off..off + 4].to_vec())
                .collect()
        };
        // the eight weights as one array of two layers (four each)
        let weights = device.create_texture_with_data(
            queue,
            &wgpu::TextureDescriptor {
                label: Some("landscape weights"),
                size: wgpu::Extent3d {
                    width: nx,
                    height: nz,
                    depth_or_array_layers: 2,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            &[half(0), half(4)].concat(),
        );
        // the layers' images, then the decals' as further layers of the same arrays
        let decal_materials: &[DecalMaterial] =
            desc.decals.as_ref().map_or(&[], |d| &d.materials[..]);
        let names = |f: fn(&LandscapeLayer) -> &String, g: fn(&DecalMaterial) -> &String| {
            desc.layers
                .iter()
                .map(|l| f(l).clone())
                .chain(decal_materials.iter().map(|m| g(m).clone()))
                .collect::<Vec<_>>()
        };
        let (albedo, a_bytes) = crate::texture::upload_array(
            device,
            queue,
            features,
            pack,
            "landscape albedo",
            &names(|l| &l.albedo, |m| &m.albedo),
        )?;
        let (normal, n_bytes) = crate::texture::upload_array(
            device,
            queue,
            features,
            pack,
            "landscape normal",
            &names(|l| &l.normal, |m| &m.normal),
        )?;
        // the masks, then the random tile rotation's noise as their last layer
        let mut mask_names = names(|l| &l.mask, |m| &m.mask);
        mask_names.extend(desc.tile_noise.as_ref().map(|n| n.image.clone()));
        let (mask, m_bytes) = crate::texture::upload_array(
            device,
            queue,
            features,
            pack,
            "landscape mask",
            &mask_names,
        )?;

        // The baked light: lightmaps and sky occlusion as arrays, the sections' decode in a
        // storage buffer, and which section lies where (index + 1; 0 none).
        let array = |label, size: [u32; 2], count: u32, bytes: &[u8]| {
            device.create_texture_with_data(
                queue,
                &wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d {
                        width: size[0],
                        height: size[1],
                        depth_or_array_layers: count,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                },
                wgpu::util::TextureDataOrder::LayerMajor,
                bytes,
            )
        };
        let index_texture = |w: u32, h: u32, bytes: &[u8]| {
            device.create_texture_with_data(
                queue,
                &wgpu::TextureDescriptor {
                    label: Some("landscape sections"),
                    size: wgpu::Extent3d {
                        width: w,
                        height: h,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::R32Uint,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                },
                wgpu::util::TextureDataOrder::LayerMajor,
                bytes,
            )
        };
        let blank = [0u8; 4];
        let (hq_maps, sky_maps, sections, section_map) = match lm {
            Some((l, hq, sky)) => {
                let mut map = vec![0u32; (l.sections_across[0] * l.sections_across[1]) as usize];
                let list: Vec<SectionUniform> = l
                    .sections
                    .iter()
                    .enumerate()
                    .map(|(i, s)| {
                        map[(s.at[1] * l.sections_across[0] + s.at[0]) as usize] = i as u32 + 1;
                        SectionUniform {
                            scale0: s.scale[0],
                            add0: s.add[0],
                            scale1: s.scale[1],
                            add1: s.add[1],
                            coord: [
                                s.coord_scale[0],
                                s.coord_scale[1],
                                s.coord_bias[0],
                                s.coord_bias[1],
                            ],
                            textures: [
                                s.hq,
                                s.sky.map_or(0, |t| t + 1),
                                s.shadow.map_or(0, |t| t + 1),
                                s.layers.map_or(0, |m| m | 0x8000_0000),
                            ],
                            shadow: [
                                s.shadow_scale[0],
                                s.shadow_scale[1],
                                s.shadow_bias[0],
                                s.shadow_bias[1],
                            ],
                            shadow_look: [s.shadow_penumbra, 0.0, 0.0, 0.0],
                        }
                    })
                    .collect();
                let sky_tex = if l.sky_count > 0 {
                    array("landscape sky occlusion", l.sky_size, l.sky_count, sky)
                } else {
                    array("landscape sky occlusion", [1, 1], 1, &blank)
                };
                let index = index_texture(
                    l.sections_across[0],
                    l.sections_across[1],
                    bytemuck::cast_slice(&map),
                );
                (
                    array("landscape lightmaps", l.hq_size, l.hq_count, hq),
                    sky_tex,
                    list,
                    index,
                )
            }
            None => (
                array("landscape lightmaps", [1, 1], 1, &blank),
                array("landscape sky occlusion", [1, 1], 1, &blank),
                Vec::new(),
                index_texture(1, 1, &[0u8; 4]),
            ),
        };
        let section_bytes: Vec<SectionUniform> = if sections.is_empty() {
            vec![bytemuck::Zeroable::zeroed()]
        } else {
            sections
        };
        let section_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("landscape sections"),
            contents: bytemuck::cast_slice(&section_bytes),
            usage: wgpu::BufferUsages::STORAGE,
        });

        let decal_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("landscape decals"),
            contents: bytemuck::cast_slice(&decal_data),
            usage: wgpu::BufferUsages::STORAGE,
        });

        let repeat = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("landscape layers"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            anisotropy_clamp: 8,
            ..Default::default()
        });
        let clamp = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("landscape weights"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let vf = wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT;
        let frag = wgpu::ShaderStages::FRAGMENT;
        let tex = |binding, visibility, filterable, dim| wgpu::BindGroupLayoutEntry {
            binding,
            visibility,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable },
                view_dimension: dim,
                multisampled: false,
            },
            count: None,
        };
        let d2 = wgpu::TextureViewDimension::D2;
        let d2a = wgpu::TextureViewDimension::D2Array;
        let samp = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: frag,
            ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("landscape"),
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
                tex(1, vf, false, d2),
                tex(2, frag, true, d2a),
                tex(4, frag, true, d2a),
                tex(5, frag, true, d2a),
                tex(6, frag, true, d2a),
                samp(7),
                samp(8),
                tex(9, frag, true, d2a),
                tex(10, frag, true, d2a),
                wgpu::BindGroupLayoutEntry {
                    binding: 11,
                    visibility: frag,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 12,
                    visibility: frag,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Uint,
                        view_dimension: d2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 14,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 13,
                    visibility: frag,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let view = |t: &wgpu::Texture, dim| {
            t.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(dim),
                ..Default::default()
            })
        };
        let views = [
            view(&heights, d2),
            view(&weights, d2a),
            view(&albedo, d2a),
            view(&normal, d2a),
            view(&mask, d2a),
            view(&hq_maps, d2a),
            view(&sky_maps, d2a),
            view(&section_map, d2),
        ];
        let picture_strips = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("ground picture strips"),
            size: (MAX_PICTURE_RECTS * 32) as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("landscape"),
            layout: &layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniform_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&views[0]),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&views[1]),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::TextureView(&views[2]),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: wgpu::BindingResource::TextureView(&views[3]),
                },
                wgpu::BindGroupEntry {
                    binding: 6,
                    resource: wgpu::BindingResource::TextureView(&views[4]),
                },
                wgpu::BindGroupEntry {
                    binding: 7,
                    resource: wgpu::BindingResource::Sampler(&repeat),
                },
                wgpu::BindGroupEntry {
                    binding: 8,
                    resource: wgpu::BindingResource::Sampler(&clamp),
                },
                wgpu::BindGroupEntry {
                    binding: 9,
                    resource: wgpu::BindingResource::TextureView(&views[5]),
                },
                wgpu::BindGroupEntry {
                    binding: 10,
                    resource: wgpu::BindingResource::TextureView(&views[6]),
                },
                wgpu::BindGroupEntry {
                    binding: 11,
                    resource: section_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 12,
                    resource: wgpu::BindingResource::TextureView(&views[7]),
                },
                wgpu::BindGroupEntry {
                    binding: 13,
                    resource: decal_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 14,
                    resource: picture_strips.as_entire_binding(),
                },
            ],
        });
        // The picture, read by the forward and occlusion passes (their group 2): a separate
        // group, as the picture pass draws into the same textures.
        let read_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ground picture read"),
            entries: &[tex(0, frag, true, d2a)],
        });
        let picture_read = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("ground picture read"),
            layout: &read_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&picture.view),
            }],
        });
        // Two triangles per quad, counter-clockwise seen from above (y up), laid block by
        // block so a view draws the blocks it sees as a few ranges.
        let mut index = Vec::with_capacity((nx as usize - 1) * (nz as usize - 1) * 6);
        let mut blocks = Vec::new();
        for bz in (0..nz - 1).step_by(BLOCK as usize) {
            for bx in (0..nx - 1).step_by(BLOCK as usize) {
                let first = index.len() as u32;
                let (mut lo, mut hi) = (f32::MAX, f32::MIN);
                for z in bz..(bz + BLOCK).min(nz - 1) {
                    for x in bx..(bx + BLOCK).min(nx - 1) {
                        let a = z * nx + x;
                        let (b, c, d) = (a + 1, a + nx, a + nx + 1);
                        index.extend_from_slice(&[a, c, b, b, c, d]);
                        for v in [a, b, c, d] {
                            let h = desc.heights[v as usize];
                            lo = lo.min(h);
                            hi = hi.max(h);
                        }
                    }
                }
                let x1 = (bx + BLOCK).min(nx - 1);
                let z1 = (bz + BLOCK).min(nz - 1);
                blocks.push(Block {
                    first,
                    count: index.len() as u32 - first,
                    min: glam::Vec3::new(
                        desc.origin[0] + bx as f32 * desc.spacing,
                        lo,
                        desc.origin[1] + bz as f32 * desc.spacing,
                    ),
                    max: glam::Vec3::new(
                        desc.origin[0] + x1 as f32 * desc.spacing,
                        hi,
                        desc.origin[1] + z1 as f32 * desc.spacing,
                    ),
                });
            }
        }
        let indices = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("landscape indices"),
            contents: bytemuck::cast_slice(&index),
            usage: wgpu::BufferUsages::INDEX,
        });
        let shader = crate::shader::module(
            device,
            "landscape",
            crate::shader::LIT,
            include_str!("../shaders/landscape.wgsl"),
        );
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("landscape"),
            bind_group_layouts: &[Some(frame_layout), Some(&layout)],
            immediate_size: 0,
        });
        let reading_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("landscape reading its picture"),
            bind_group_layouts: &[Some(frame_layout), Some(&layout), Some(&read_layout)],
            immediate_size: 0,
        });
        let forward = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("landscape"),
            layout: Some(&reading_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState {
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(targets::scene_depth_prepassed(true)),
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &targets::forward_targets(None, true),
            }),
            multiview_mask: None,
            cache: None,
        });
        let shadow = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("landscape shadow"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_shadow"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState {
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(targets::shadow_depth()),
            multisample: wgpu::MultisampleState::default(),
            fragment: None,
            multiview_mask: None,
            cache: None,
        });
        let occlusion = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("landscape occlusion"),
            layout: Some(&reading_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState {
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(crate::occlusion::depth_state()),
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_occlusion"),
                compilation_options: Default::default(),
                targets: &crate::occlusion::targets(),
            }),
            multiview_mask: None,
            cache: None,
        });
        let picture_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("landscape picture"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_picture"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState {
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_picture"),
                compilation_options: Default::default(),
                targets: &[
                    Some(GroundPicture::FORMAT.into()),
                    Some(GroundPicture::FORMAT.into()),
                ],
            }),
            multiview_mask: None,
            cache: None,
        });
        let samples = u64::from(nx) * u64::from(nz);
        tracing::info!(samples, layers = desc.layers.len(), "landscape uploaded");
        Ok(Self {
            picture,
            picture_drawn: [None; GroundPicture::LEVELS],
            picture_rects: Vec::new(),
            picture_strips,
            picture_read,
            picture_pipeline,
            forward,
            shadow,
            occlusion,
            group,
            camera_ranges: std::iter::once(0..index.len() as u32).collect(),
            shadow_ranges: std::iter::once(0..index.len() as u32).collect(),
            blocks,
            triangles: 0,
            shadow_triangles: 0,
            indices,
            bytes: samples * (4 + 8) + index.len() as u64 * 4 + a_bytes + n_bytes + m_bytes,
        })
    }

    /// Chooses this frame's blocks: those inside the camera's `planes` and those whose shadow
    /// can reach the camera's view (`casters`; none: no shadow pass).
    pub fn prepare(
        &mut self,
        planes: &[glam::Vec4; 6],
        casters: Option<&crate::shadow::CasterCull>,
    ) {
        let _span = tracing::trace_span!("landscape_prepare").entered();
        let sphere = |b: &Block| {
            let c = (b.min + b.max) * 0.5;
            c.extend((b.max - b.min).length() * 0.5)
        };
        self.camera_ranges = ranges(&self.blocks, |b| box_visible(planes, b.min, b.max));
        self.shadow_ranges = casters.map_or_else(Vec::new, |c| {
            ranges(&self.blocks, |b| c.casts_into_view(sphere(b)))
        });
        let tris = |r: &[std::ops::Range<u32>]| {
            r.iter()
                .map(|r| u64::from(r.end - r.start) / 3)
                .sum::<u64>()
        };
        self.triangles = tris(&self.camera_ranges);
        self.shadow_triangles = tris(&self.shadow_ranges);
    }

    /// Plans this frame's drawing of the ground's picture for a view looking at `target`: each
    /// level moves towards the square round it by at most a strip an axis (the whole square
    /// when it is not drawn yet or the view jumped a square or more), and the rectangles to
    /// draw are written to the strips' buffer. Returns each level's square as the frame's
    /// uniform takes it (low x, low z, 1 / side, 1 when drawn).
    pub fn plan_picture(
        &mut self,
        queue: &impl crate::upload::Writes,
        target: glam::Vec3,
    ) -> [[f32; 4]; 2] {
        let _span = tracing::trace_span!("ground_picture_plan").entered();
        self.picture_rects.clear();
        let mut out = [[0.0f32; 4]; 2];
        if self.picture.side <= 1 {
            return out;
        }
        let n = (GroundPicture::SIDE / GroundPicture::STEP) as i32;
        let mut strips = [[[0.0f32; 4]; 2]; MAX_PICTURE_RECTS];
        for (level, placed) in out.iter_mut().enumerate() {
            let texel = self.picture.texel * (1 << level) as f32;
            let step = GroundPicture::STEP as f32 * texel;
            let side = GroundPicture::SIDE as f32 * texel;
            let want = [
                ((target.x - side * 0.5) / step).round() as i32,
                ((target.z - side * 0.5) / step).round() as i32,
            ];
            // rectangles in strips: columns c0..c1, rows r0..r1
            let mut rects: Vec<[i32; 4]> = Vec::new();
            match self.picture_drawn[level] {
                Some(mut d) if (want[0] - d[0]).abs() < n && (want[1] - d[1]).abs() < n => {
                    if want[0] != d[0] {
                        let dir = (want[0] - d[0]).signum();
                        let c = if dir > 0 { d[0] + n } else { d[0] - 1 };
                        d[0] += dir;
                        rects.push([c, c + 1, d[1], d[1] + n]);
                    }
                    if want[1] != d[1] {
                        let dir = (want[1] - d[1]).signum();
                        let r = if dir > 0 { d[1] + n } else { d[1] - 1 };
                        d[1] += dir;
                        rects.push([d[0], d[0] + n, r, r + 1]);
                    }
                    self.picture_drawn[level] = Some(d);
                }
                _ => {
                    rects.push([want[0], want[0] + n, want[1], want[1] + n]);
                    self.picture_drawn[level] = Some(want);
                }
            }
            // Each rectangle split where the ring wraps, so each part is one run of texels.
            let split = |a: i32, b: i32| {
                let mut parts = Vec::new();
                let mut x = a;
                while x < b {
                    let end = ((x.div_euclid(n) + 1) * n).min(b);
                    parts.push((x, end));
                    x = end;
                }
                parts
            };
            for [c0, c1, r0, r1] in rects {
                for (a0, a1) in split(c0, c1) {
                    for (b0, b1) in split(r0, r1) {
                        let k = self.picture_rects.len();
                        if k >= MAX_PICTURE_RECTS {
                            break;
                        }
                        let s = GroundPicture::STEP;
                        let tx = a0.rem_euclid(n) as u32 * s;
                        let ty = b0.rem_euclid(n) as u32 * s;
                        let (wx, wz) = (a0 as f32 * step, b0 as f32 * step);
                        let (w, h) = ((a1 - a0) as f32 * step, (b1 - b0) as f32 * step);
                        strips[k] = [
                            [wx, wz, tx as f32, ty as f32],
                            [texel, 1.0 / GroundPicture::SIDE as f32, 0.0, 0.0],
                        ];
                        // the blocks under it, with a quad's margin
                        let m = 0.5;
                        let ranges = ranges(&self.blocks, |b| {
                            b.max.x >= wx - m
                                && b.min.x <= wx + w + m
                                && b.max.z >= wz - m
                                && b.min.z <= wz + h + m
                        });
                        self.picture_rects.push(PictureRect {
                            level,
                            scissor: [tx, ty, (a1 - a0) as u32 * s, (b1 - b0) as u32 * s],
                            ranges,
                        });
                    }
                }
            }
            if let Some(d) = self.picture_drawn[level] {
                *placed = [d[0] as f32 * step, d[1] as f32 * step, 1.0 / side, 1.0];
            }
        }
        if !self.picture_rects.is_empty() {
            queue.write_buffer(&self.picture_strips, 0, bytemuck::cast_slice(&strips));
        }
        out
    }

    /// Draws this frame's rectangles of the ground's material into its picture
    /// ([`Self::plan_picture`]).
    pub fn draw_picture(&self, encoder: &mut wgpu::CommandEncoder, frame: &wgpu::BindGroup) {
        for level in 0..GroundPicture::LEVELS {
            if !self.picture_rects.iter().any(|r| r.level == level) {
                continue;
            }
            let attachment = |view| {
                Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })
            };
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("ground picture"),
                color_attachments: &[
                    attachment(&self.picture.colour_layers[level]),
                    attachment(&self.picture.normal_layers[level]),
                ],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.picture_pipeline);
            pass.set_bind_group(0, frame, &[]);
            pass.set_bind_group(1, &self.group, &[]);
            pass.set_index_buffer(self.indices.slice(..), wgpu::IndexFormat::Uint32);
            for (k, rect) in self
                .picture_rects
                .iter()
                .enumerate()
                .filter(|(_, r)| r.level == level)
            {
                let [x, y, w, h] = rect.scissor;
                pass.set_scissor_rect(x, y, w, h);
                for r in &rect.ranges {
                    pass.draw_indexed(r.clone(), 0, k as u32..k as u32 + 1);
                }
            }
        }
    }

    pub fn draw_forward<'a>(
        &'a self,
        pass: &mut wgpu::RenderPass<'a>,
        frame: &'a wgpu::BindGroup,
    ) -> u32 {
        if self.camera_ranges.is_empty() {
            return 0;
        }
        pass.set_pipeline(&self.forward);
        pass.set_bind_group(0, frame, &[]);
        pass.set_bind_group(1, &self.group, &[]);
        pass.set_bind_group(2, &self.picture_read, &[]);
        pass.set_index_buffer(self.indices.slice(..), wgpu::IndexFormat::Uint32);
        for r in &self.camera_ranges {
            pass.draw_indexed(r.clone(), 0, 0..1);
        }
        self.camera_ranges.len() as u32
    }

    /// Into the occlusion prepass.
    pub fn draw_occlusion<'a>(
        &'a self,
        pass: &mut wgpu::RenderPass<'a>,
        frame: &'a wgpu::BindGroup,
    ) -> u32 {
        if self.camera_ranges.is_empty() {
            return 0;
        }
        pass.set_pipeline(&self.occlusion);
        pass.set_bind_group(0, frame, &[]);
        pass.set_bind_group(1, &self.group, &[]);
        pass.set_bind_group(2, &self.picture_read, &[]);
        pass.set_index_buffer(self.indices.slice(..), wgpu::IndexFormat::Uint32);
        for r in &self.camera_ranges {
            pass.draw_indexed(r.clone(), 0, 0..1);
        }
        self.camera_ranges.len() as u32
    }

    pub fn draw_shadow<'a>(
        &'a self,
        pass: &mut wgpu::RenderPass<'a>,
        frame: &'a wgpu::BindGroup,
    ) -> u32 {
        if self.shadow_ranges.is_empty() {
            return 0;
        }
        pass.set_pipeline(&self.shadow);
        pass.set_bind_group(0, frame, &[]);
        pass.set_bind_group(1, &self.group, &[]);
        pass.set_index_buffer(self.indices.slice(..), wgpu::IndexFormat::Uint32);
        for r in &self.shadow_ranges {
            pass.draw_indexed(r.clone(), 0, 0..1);
        }
        self.shadow_ranges.len() as u32
    }
}
