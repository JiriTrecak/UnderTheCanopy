//! Static models: scenery, resources and buildings, drawn in static poses.
//!
//! Every instance lives in one persistent buffer, sorted by model. Each frame a compute
//! pass culls all of them against the camera and the sun and appends the visible ones
//! to per-model lists (canopy instances the cutaway or the RTS ceiling may cut this frame
//! to a list of their own, [`CUT_LIST`]); a second dispatch writes each draw's instance
//! count. Draws are
//! indirect, one per model section (plus one depth-stream draw and one per alpha-tested
//! section for shadows), so their number depends on the models in the scene, never on
//! how many instances there are (renderer §4.5). Without `indirect-first-instance`
//! (D2) each list is reached through a dynamic offset instead of a first instance.

use crate::{
    camera::frustum_planes,
    device::GpuFeatures,
    material::{GpuMaterial, TextureTable, Textures, Variant},
    shadow::CasterCull,
    targets,
};
use anyhow::{Context, Result};
use bytemuck::{Pod, Zeroable};
use canopy_assets::{IndexFormat, ModelMeta, Pack, SkinVertex};
use glam::{Mat4, Vec3, Vec4};
use std::collections::{BTreeMap, HashMap};
use wgpu::util::DeviceExt;

/// A placed model.
#[derive(Debug, Clone, PartialEq)]
pub struct StaticInstance {
    /// Pack entry of the model.
    pub model: String,
    /// Model space → world (affine).
    pub transform: Mat4,
    /// The owner's linear colour, for team-coloured materials; `None` uses the
    /// material's own.
    pub owner_color: Option<[f32; 3]>,
    /// Linear colour multiplying the model's albedo (a placement's tint, D118); `None`
    /// keeps it.
    pub tint: Option<[f32; 3]>,
    /// Its baked light (on a landscape with mesh lightmaps):
    /// `None` is lit from the volume's baked light as before.
    pub baked: Option<BakedLight>,
    /// Where its rock's faces take the ground under them (cliff rock placed as scenery):
    /// the up shares from and to. Nothing sets it today (rock kits draw in the cliff's own
    /// shader, D193).
    pub ground: Option<[f32; 2]>,
}

/// A placed model's baked light: the entry of the landscape's mesh lightmaps
/// ([`crate::landscape::MeshLightmapsFile`]) and where this placement's own rectangle starts
/// in the entry's lightmap and shadow map.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BakedLight {
    pub entry: u32,
    pub lightmap: [f32; 2],
    pub shadow: [f32; 2],
}

/// A colour-keyed glow added to a model's emission (old deposit glow): `color ·
/// strength · Π smoothstep(from, to, weights · albedo)` over three terms.
#[derive(Debug, Clone, Copy, PartialEq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Glow {
    pub color: [f32; 3],
    pub strength: f32,
    pub terms: [GlowTerm; 3],
}

#[derive(Debug, Clone, Copy, PartialEq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GlowTerm {
    pub weights: [f32; 3],
    pub from: f32,
    pub to: f32,
}

/// Visible-list slots are aligned so a dynamic offset can reach them.
const SLOT_ALIGN: u32 = 64;
const MODEL_STRIDE: u64 = 256;
/// Shorter instances cast no shadow (old `SHADOW_MIN_HEIGHT`); the live models keep it.
pub const SHADOW_MIN_HEIGHT: f32 = 0.75;
/// How far wind may lift a vertex above its rest bounds, world units.
const SWAY_REACH: f32 = 1.0;
/// Canopy parts this far above their base are not drawn (statics.wgsl `RTS_CEILING`).
const RTS_CEILING: f32 = 75.0;
/// The cutaway opens only canopy models at least this tall (statics.wgsl `cut_away`).
const CUTAWAY_HEIGHT: f32 = 7.5;

/// The visible lists of a model: the camera's, the sun's, and the camera's canopy
/// instances that may be cut this frame (drawn after their depth prepass).
const LISTS: usize = 3;
const CAMERA_LIST: usize = 0;
const SUN_LIST: usize = 1;
const CUT_LIST: usize = 2;
/// Most levels of detail a placed model draws (its full mesh and four hand-made ones).
const MAX_LEVELS: usize = 5;
/// What may cut a canopy instance (`CullItem::info[3]`, cull.wgsl `CUT_*`): the cutaway
/// (the instance is tall enough) and the RTS ceiling (it reaches it).
const CUT_CUTAWAY: u32 = 1;
const CUT_CEILING: u32 = 2;

/// Side of the cells of [`ModelCells`], world units.
const CELL: f32 = 32.0;

/// Which models have instances where: the instances bucketed into square cells of the
/// ground, each cell with the box around its instances' spheres and the set of models it
/// holds. A model none of whose cells touch a view has no instance in that view's list,
/// so its draws are left out instead of drawing nothing (renderer §9).
#[derive(Debug, Clone, Default)]
pub struct ModelCells {
    cells: Vec<(Vec3, Vec3, Vec<u64>)>,
    words: usize,
}

impl ModelCells {
    /// `spheres`: each instance's model and world bounding sphere.
    pub fn new(models: usize, spheres: impl Iterator<Item = (usize, Vec4)>) -> Self {
        let words = models.div_ceil(64).max(1);
        let mut map: BTreeMap<(i32, i32), (Vec3, Vec3, Vec<u64>)> = BTreeMap::new();
        for (model, s) in spheres {
            let key = ((s.x / CELL).floor() as i32, (s.z / CELL).floor() as i32);
            let (lo, hi, set) = map
                .entry(key)
                .or_insert_with(|| (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN), vec![0; words]));
            *lo = lo.min(s.truncate() - s.w);
            *hi = hi.max(s.truncate() + s.w);
            set[model / 64] |= 1 << (model % 64);
        }
        Self {
            cells: map.into_values().collect(),
            words,
        }
    }

    /// The models with a cell touching every plane's inner side (n·p + d ≥ 0), as a bit
    /// set: a box is outside a plane only when its corner farthest along the normal is.
    pub fn touching(&self, planes: &[Vec4]) -> Vec<u64> {
        let mut set = vec![0; self.words];
        for (lo, hi, models) in &self.cells {
            let inside = planes.iter().all(|p| {
                let n = p.truncate();
                let corner = Vec3::select(n.cmpge(Vec3::ZERO), *hi, *lo);
                n.dot(corner) + p.w >= -0.01
            });
            if inside {
                for (s, m) in set.iter_mut().zip(models) {
                    *s |= m;
                }
            }
        }
        set
    }
}

impl ModelCells {
    /// The streams (a model at a level of detail, `levels(model)`: its first stream, its
    /// levels, their screen sizes and its instances' smallest and largest radius) the cells
    /// inside `planes` may hold, by their distance from `eye`: a level is possible when some
    /// instance size at some distance of the cell gives it (`scale`: radius over distance to
    /// share). As a bit set over `streams`.
    pub fn streams(
        &self,
        planes: &[Vec4],
        eye: Vec3,
        scale: f32,
        streams: usize,
        levels: impl Fn(usize) -> (usize, usize, [f32; 4], [f32; 2]),
    ) -> Vec<u64> {
        let mut set = vec![0u64; streams.div_ceil(64).max(1)];
        let level = |share: f32, n: usize, screens: &[f32; 4]| {
            (1..n).rev().find(|&i| share < screens[i - 1]).unwrap_or(0)
        };
        for (lo, hi, models) in &self.cells {
            let inside = planes.iter().all(|p| {
                let n = p.truncate();
                let corner = Vec3::select(n.cmpge(Vec3::ZERO), *hi, *lo);
                n.dot(corner) + p.w >= -0.01
            });
            if !inside {
                continue;
            }
            let near = (eye.clamp(*lo, *hi) - eye).length().max(1.0);
            let far = (Vec3::select(eye.cmplt((*lo + *hi) * 0.5), *hi, *lo) - eye)
                .length()
                .max(1.0);
            for (w, &word) in models.iter().enumerate() {
                let mut bits = word;
                while bits != 0 {
                    let m = w * 64 + bits.trailing_zeros() as usize;
                    bits &= bits - 1;
                    let (first, n, screens, [rmin, rmax]) = levels(m);
                    let finest = level(scale * rmax / near, n, &screens);
                    let coarsest = level(scale * rmin / far, n, &screens);
                    for l in finest..=coarsest.max(finest) {
                        let stream = first + l;
                        set[stream / 64] |= 1 << (stream % 64);
                    }
                }
            }
        }
        set
    }
}

/// A placement as uploaded: its input index, itself, and where its own vertex colours start
/// in `paints` when it shares its model's geometry with other painted ones.
type PaintedPlacement<'a> = (usize, &'a StaticInstance, Option<u32>);

/// What a model is apart from its vertex colours: models alike in it may draw as one, each
/// placement with its own colours.
/// Its textures count by their content: a cooked model names its textures under its own
/// entry, so painted copies of one model name the same pictures differently.
fn geometry_key(pack: &Pack, name: &str, model: &canopy_assets::Model<'_>) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    let mut meta = model.meta.clone();
    meta.colors = None;
    meta.asset.clear();
    let text = format!("{meta:?}");
    let asset = name.split('/').next().unwrap_or(name);
    let own = format!("\"{asset}/");
    let mut rest = text.as_str();
    while let Some(at) = rest.find(&own) {
        let entry = &rest[at + 1..];
        let end = entry.find('"').unwrap_or(entry.len());
        pack.blob_id(&entry[..end]).hash(&mut h);
        rest = &entry[end..];
    }
    text.replace(&own, "\"/").hash(&mut h);
    bytemuck::cast_slice::<_, u8>(model.vertices()).hash(&mut h);
    model.indices().bytes().hash(&mut h);
    model
        .lightmap_uvs()
        .map(bytemuck::cast_slice::<_, u8>)
        .hash(&mut h);
    model
        .tangents()
        .map(bytemuck::cast_slice::<_, u8>)
        .hash(&mut h);
    model
        .leaves()
        .map(bytemuck::cast_slice::<_, u8>)
        .hash(&mut h);
    bytemuck::cast_slice::<_, u8>(model.depth_positions()).hash(&mut h);
    model.depth_indices().bytes().hash(&mut h);
    model.colors().map(<[_]>::len).hash(&mut h);
    h.finish()
}

fn has_model(set: &[u64], model: usize) -> bool {
    set.get(model / 64)
        .is_some_and(|w| w & (1 << (model % 64)) != 0)
}

/// Scenery is cut lower: low ground clutter (curled leaves, acorns, fern sprigs) needs its
/// small shadows to read as depth from the play camera.
pub const STATIC_SHADOW_MIN_HEIGHT: f32 = 0.2;

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct ModelUniform {
    position_min: [f32; 4],
    position_extent: [f32; 4],
    uv: [f32; 4],
    wind: [f32; 4],
    /// The idle clip's skin offsets (main, depth stream), first matrix, joints.
    anim: [u32; 4],
    /// Clip seconds, baked frames, 1 when the idle clip plays.
    clip: [f32; 4],
}

/// The animation states scenery loops where it stands, by preference (D118).
pub const IDLE_STATES: [&str; 2] = ["idle", "stand"];

/// The clip a static model loops: its first [`IDLE_STATES`] state, if it has a skin.
pub fn idle_clip(model: &canopy_assets::Model) -> Option<usize> {
    model.skin()?;
    let state = IDLE_STATES.iter().find_map(|s| model.state(s))?;
    let clip = model.meta.clips.get(state.clip as usize)?;
    (clip.frame_count > 0).then_some(state.clip as usize)
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct InstanceGpu {
    rows: [[f32; 4]; 3],
    color: [f32; 4],
    /// rgb: albedo tint; a: 1 when tinted.
    tint: [f32; 4],
    /// The baked light's offsets: its lightmap's (xy) and its shadow map's (zw).
    baked: [f32; 4],
    /// x: the baked light's entry; y: 1 with baked light.
    baked_entry: [f32; 4],
    /// x, y: the up shares where its faces start and end taking the ground; z: 1 with them.
    ground: [f32; 4],
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct CullItem {
    sphere: [f32; 4],
    info: [u32; 4],
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct CullParams {
    planes: [[f32; 4]; 12],
    counts: [u32; 4],
    caster_planes: [[f32; 4]; 5],
    sweep: [f32; 4],
    floor: [f32; 4],
    sun_depth: [f32; 4],
    view_proj: [[f32; 4]; 4],
    cutaway: [f32; 4],
    /// xyz: the camera's eye; w: the scale of a sphere's radius over its distance to the
    /// share of the view's height it covers (levels of detail).
    eye: [f32; 4],
}

/// A model's levels of detail as the culling pass reads them: its first stream and its levels;
/// the screen sizes below which levels 1 to 4 are drawn.
#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct ModelLevels {
    stream: [u32; 4],
    screens: [f32; 4],
}

/// One level of detail of a placed model: index ranges per section and in the depth stream.
struct StaticLevel {
    screen: f32,
    sections: Vec<[u32; 2]>,
    depth: [u32; 2],
}

/// One indirect draw.
struct DrawRecord {
    model: usize,
    /// Section index, or `None` for the depth stream.
    section: Option<usize>,
    /// The visible list it draws ([`CAMERA_LIST`], [`SUN_LIST`] or [`CUT_LIST`]).
    list: usize,
    args: usize,
    /// The model's level of detail it draws, and that level's stream (a model's instances at
    /// one level, with lists of their own).
    stream: usize,
}

struct GpuModel {
    name: String,
    vertices: wgpu::Buffer,
    colors: wgpu::Buffer,
    leaves: wgpu::Buffer,
    /// The second texture coordinates (zeros without them).
    lightmap_uvs: wgpu::Buffer,
    /// Tangents and their bitangents' sides (zeros without them).
    tangents: wgpu::Buffer,
    indices: wgpu::Buffer,
    index_format: wgpu::IndexFormat,
    depth_positions: Option<wgpu::Buffer>,
    depth_indices: Option<(wgpu::Buffer, wgpu::IndexFormat)>,
    sections: Vec<canopy_assets::Section>,
    materials: Vec<GpuMaterial>,
    masked_shadow_sections: Vec<usize>,
    /// A canopy model: the cutaway may open it (its prepass discards).
    canopy: bool,
    /// Highest point of any instance over its base, world units (with the wind's reach).
    reach: f32,
    /// What may cut any instance (`CUT_*`).
    cuts: u32,
    /// Its levels of detail (the full mesh first) and the stream of the first.
    levels: Vec<StaticLevel>,
    first_stream: usize,
    /// The smallest and largest world bounding radius of its instances.
    radius: [f32; 2],
    instances: u32,
}

/// Counts of the static scene.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct StaticsStats {
    pub models: u32,
    pub instances: u32,
    /// Instances that loop an idle clip (D118).
    pub animated: u32,
    pub forward_draws: u32,
    pub shadow_draws: u32,
}

pub struct StaticsGpu {
    models: Vec<GpuModel>,
    forward_draws: Vec<DrawRecord>,
    blend_draws: Vec<DrawRecord>,
    /// This frame's order of `blend_draws`: alpha-blended models farthest first (by their
    /// nearest instance in view), then the order-free ones (additive, modulated).
    /// Instances of one model keep the GPU's order.
    blend_order: Vec<usize>,
    /// World spheres of the instances of models with alpha-blended sections, by model.
    blend_spheres: Vec<(usize, Vec4)>,
    shadow_draws: Vec<DrawRecord>,
    pipelines: HashMap<Variant, wgpu::RenderPipeline>,
    /// Opaque sections of models the cutaway or the RTS ceiling may cut, by
    /// double-sidedness: the depth prepass (with the discards), then the lit pass (depth
    /// equal, no discard).
    prepass_pipelines: HashMap<bool, wgpu::RenderPipeline>,
    cut_pipelines: HashMap<bool, wgpu::RenderPipeline>,
    /// The occlusion prepass ([`crate::occlusion`]) of opaque and masked sections, by
    /// double-sidedness.
    occlusion_pipelines: HashMap<bool, wgpu::RenderPipeline>,
    /// Layered rock sections' forward and occlusion pipelines: the rock program
    /// (`shader::MODEL_ROCK`).
    rock_pipelines: [wgpu::RenderPipeline; 2],
    depth_pipeline: wgpu::RenderPipeline,
    /// The depth stream of models no shadow ceiling cuts: no fragment stage.
    plain_depth_pipeline: wgpu::RenderPipeline,
    masked_pipeline: wgpu::RenderPipeline,
    /// Water drops (D227): their pipeline, the layout and sampler of the scene and depth they
    /// look through ([`Self::set_behind`]), and that group once the renderer has given them.
    drop_pipeline: wgpu::RenderPipeline,
    behind_layout: wgpu::BindGroupLayout,
    behind_sampler: wgpu::Sampler,
    behind: Option<wgpu::BindGroup>,
    has_drops: bool,
    instance_group: wgpu::BindGroup,
    cull_group: wgpu::BindGroup,
    cull_pipeline: wgpu::ComputePipeline,
    finish_pipeline: wgpu::ComputePipeline,
    params: wgpu::Buffer,
    counters: wgpu::Buffer,
    /// The cutaway mask's farthest unit depth per block (`CutawayMask::block_depths`),
    /// and whether it holds the current mask's.
    cut_blocks: wgpu::Buffer,
    cut_blocks_current: std::cell::Cell<bool>,
    args: wgpu::Buffer,
    items: u32,
    draws: u32,
    /// Cull items (one per instance, in model order) and each input instance's item.
    item_buffer: wgpu::Buffer,
    item_info: Vec<[u32; 4]>,
    slot_of: Vec<u32>,
    /// Where each model's instances are, and the streams (a model at a level of detail) the
    /// camera's and the sun's views may hold this frame ([`ModelCells::streams`]).
    cells: ModelCells,
    in_camera: Vec<u64>,
    in_sun: Vec<u64>,
    /// The streams the near shadow cascade's map can hold (Unreal's cascades; none: one map).
    in_near_cascade: Option<Vec<u64>>,
    /// First visible slot per list, per stream.
    stream_regions: Vec<[u32; LISTS]>,
    /// Bytes of GPU memory in buffers (textures are the world's [`TextureTable`]'s).
    pub bytes: u64,
    pub stats: StaticsStats,
}

fn picture_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2Array,
            multisampled: false,
        },
        count: None,
    }
}

fn wgpu_index(format: IndexFormat) -> wgpu::IndexFormat {
    match format {
        IndexFormat::U16 => wgpu::IndexFormat::Uint16,
        IndexFormat::U32 => wgpu::IndexFormat::Uint32,
    }
}

/// Bounding sphere of an axis-aligned box.
fn sphere(meta: &ModelMeta) -> (Vec3, f32) {
    let min = Vec3::from_array(meta.bounds.min);
    let max = Vec3::from_array(meta.bounds.max);
    ((min + max) * 0.5, (max - min).length() * 0.5)
}

/// A world sphere containing the model sphere under `transform`.
pub fn world_sphere(transform: &Mat4, center: Vec3, radius: f32) -> Vec4 {
    let scale = transform
        .x_axis
        .truncate()
        .length()
        .max(transform.y_axis.truncate().length())
        .max(transform.z_axis.truncate().length());
    transform.transform_point3(center).extend(radius * scale)
}

/// Whether a sphere touches the frustum (the shader's test, on the CPU).
pub fn sphere_visible(planes: &[Vec4; 6], sphere: Vec4) -> bool {
    planes
        .iter()
        .all(|p| p.truncate().dot(sphere.truncate()) + p.w >= -sphere.w)
}

impl StaticsGpu {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        features: GpuFeatures,
        pack: &Pack,
        instances: &[StaticInstance],
        glows: &BTreeMap<String, Glow>,
        frame_layout: &wgpu::BindGroupLayout,
        kept: &crate::kept::Kept,
        table: std::sync::Arc<TextureTable>,
        baked: Option<&crate::landscape::MeshLightmaps>,
        ground: &crate::landscape::GroundPicture,
    ) -> Result<Self> {
        let _span = tracing::info_span!("statics_upload").entered();
        // Instances by model, each with its input index (for `set_hidden`).
        let mut by_model: BTreeMap<&str, Vec<(usize, &StaticInstance)>> = BTreeMap::new();
        for (input, instance) in instances.iter().enumerate() {
            by_model
                .entry(&instance.model)
                .or_default()
                .push((input, instance));
        }
        // Placements painted with their own vertex colours are models of their own only for
        // those colours (a map's painted rock: Unreal paints colours per component). Models
        // alike in all else draw as one: each member's colours go to a storage buffer, and
        // each instance reads its own (`paints`, the instance's `baked_entry.zw`), so a map of
        // one-off painted rocks costs a draw a geometry, not a draw a rock.
        let mut paints: Vec<[u8; 4]> = Vec::new();
        let mut groups: Vec<(&str, Vec<PaintedPlacement<'_>>)> = Vec::new();
        {
            let mut members: Vec<(&str, Vec<&str>)> = Vec::new();
            let mut by_key: BTreeMap<u64, usize> = BTreeMap::new();
            for name in by_model.keys() {
                let model = pack.model(name).with_context(|| (*name).to_owned())?;
                match model.colors().map(|_| geometry_key(pack, name, &model)) {
                    Some(key) => match by_key.get(&key) {
                        Some(&g) => members[g].1.push(name),
                        None => {
                            by_key.insert(key, members.len());
                            members.push((name, vec![name]));
                        }
                    },
                    None => members.push((name, vec![name])),
                }
            }
            for (first, names) in members {
                let shared = names.len() > 1;
                let mut placed = Vec::new();
                for name in names {
                    let base = if shared {
                        let model = pack.model(name).with_context(|| name.to_owned())?;
                        let base = paints.len() as u32;
                        paints.extend_from_slice(model.colors().unwrap_or_default());
                        Some(base)
                    } else {
                        None
                    };
                    placed.extend(
                        by_model[name]
                            .iter()
                            .map(|&(input, instance)| (input, instance, base)),
                    );
                }
                groups.push((first, placed));
            }
        }
        let mut slot_of = vec![u32::MAX; instances.len()];
        let mut textures = Textures::new(device, queue, features, table);
        let vf = wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT;
        let storage = |binding, dynamic, visibility, read_only| wgpu::BindGroupLayoutEntry {
            binding,
            visibility,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Storage { read_only },
                has_dynamic_offset: dynamic,
                min_binding_size: None,
            },
            count: None,
        };
        let instance_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("static instances"),
            entries: &[
                storage(0, false, vf, true),
                storage(1, true, wgpu::ShaderStages::VERTEX, true),
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: vf,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: true,
                        min_binding_size: wgpu::BufferSize::new(
                            std::mem::size_of::<ModelUniform>() as u64,
                        ),
                    },
                    count: None,
                },
                storage(3, false, wgpu::ShaderStages::VERTEX, true),
                storage(4, false, wgpu::ShaderStages::VERTEX, true),
                // painted placements' own vertex colours
                storage(9, false, wgpu::ShaderStages::VERTEX, true),
                // Baked light: the entries, their pages, a sampler.
                storage(5, false, wgpu::ShaderStages::FRAGMENT, true),
                wgpu::BindGroupLayoutEntry {
                    binding: 6,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2Array,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 7,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                // The ground's material picture: colour and specular, normal and roughness.
                picture_entry(8),
            ],
        });

        let mut models = Vec::new();
        // Idle clips of animated scenery: skin words, then matrix rows (D118).
        let mut idle_skin: Vec<SkinVertex> = Vec::new();
        let mut idle_frames: Vec<[f32; 4]> = Vec::new();
        let mut animated = 0u32;
        let mut gpu_instances = Vec::with_capacity(instances.len());
        let mut items = Vec::with_capacity(instances.len());
        let mut model_uniforms: Vec<u8> = Vec::new();
        let mut slots = 0u32;
        let mut largest = SLOT_ALIGN;
        let mut stream_regions: Vec<[u32; LISTS]> = Vec::new();
        let mut bytes = 0u64;
        for (model_index, (name, placed)) in groups.iter().enumerate() {
            let model = pack.model(name).with_context(|| (*name).to_owned())?;
            let meta = &model.meta;
            let buffer = |label: &str, contents: &[u8], usage| {
                device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some(label),
                    contents,
                    usage,
                })
            };
            let vertex = wgpu::BufferUsages::VERTEX;
            let n = meta.vertex_count as usize;
            let colors: Vec<[u8; 4]> = model
                .colors()
                .map_or_else(|| vec![[255; 4]; n], <[_]>::to_vec);
            let leaves: Vec<[u16; 4]> = model
                .leaves()
                .map_or_else(|| vec![[0; 4]; n], <[_]>::to_vec);
            let vertices = buffer(
                "model vertices",
                bytemuck::cast_slice(model.vertices()),
                vertex,
            );
            let colors = buffer("model colours", bytemuck::cast_slice(&colors), vertex);
            let leaves = buffer("model leaves", bytemuck::cast_slice(&leaves), vertex);
            let lightmap_uvs: Vec<[f32; 2]> = model
                .lightmap_uvs()
                .map_or_else(|| vec![[0.0; 2]; n], <[_]>::to_vec);
            let lightmap_uvs = buffer(
                "model lightmap coordinates",
                bytemuck::cast_slice(&lightmap_uvs),
                vertex,
            );
            let tangents: Vec<[i16; 4]> = model
                .tangents()
                .map_or_else(|| vec![[0; 4]; n], <[_]>::to_vec);
            let tangents = buffer("model tangents", bytemuck::cast_slice(&tangents), vertex);
            let indices = buffer(
                "model indices",
                model.indices().bytes(),
                wgpu::BufferUsages::INDEX,
            );
            bytes += (n * (16 + 4 + 8 + 8 + 8)) as u64 + model.indices().bytes().len() as u64;
            let has_depth = meta.depth.index_count > 0;
            let depth_positions = has_depth.then(|| {
                buffer(
                    "model depth",
                    bytemuck::cast_slice(model.depth_positions()),
                    vertex,
                )
            });
            let depth_indices = has_depth.then(|| {
                (
                    buffer(
                        "model depth indices",
                        model.depth_indices().bytes(),
                        wgpu::BufferUsages::INDEX,
                    ),
                    wgpu_index(meta.depth.index_format),
                )
            });

            let glow = glows.get(*name);
            let mut materials = Vec::with_capacity(meta.materials.len());
            for material in &meta.materials {
                materials.push(textures.material(device, queue, pack, material, glow)?);
            }

            // A model with an idle clip loops it in place, every instance at its own phase.
            let mut anim = [0u32; 4];
            let mut clip = [0.0f32; 4];
            if let (Some(index), Some(skin), Some(skeleton)) =
                (idle_clip(&model), model.skin(), meta.skeleton.as_ref())
            {
                let c = &meta.clips[index];
                anim = [
                    idle_skin.len() as u32,
                    0,
                    (idle_frames.len() / 3) as u32,
                    skeleton.joints.len() as u32,
                ];
                idle_skin.extend_from_slice(skin);
                anim[1] = idle_skin.len() as u32;
                if let Some(depth) = model.depth_skin() {
                    idle_skin.extend_from_slice(depth);
                }
                for m in model.clip_matrices(index) {
                    idle_frames.extend([
                        [m[0], m[1], m[2], m[3]],
                        [m[4], m[5], m[6], m[7]],
                        [m[8], m[9], m[10], m[11]],
                    ]);
                }
                clip = [c.duration, c.frame_count as f32, 1.0, 0.0];
                animated += placed.len() as u32;
            }
            let wind = meta.wind.as_ref();
            let rest_height = meta.rest_bounds.max[1];
            let uniform = ModelUniform {
                position_min: [
                    meta.position_min[0],
                    meta.position_min[1],
                    meta.position_min[2],
                    rest_height,
                ],
                position_extent: [
                    meta.position_extent[0],
                    meta.position_extent[1],
                    meta.position_extent[2],
                    if wind.is_some() { 1.0 } else { 0.0 },
                ],
                uv: [
                    meta.uv_min[0],
                    meta.uv_min[1],
                    meta.uv_extent[0],
                    meta.uv_extent[1],
                ],
                wind: [
                    wind.map_or(0.0, |w| w.amplitude),
                    wind.map_or(0.0, |w| w.speed),
                    // A canopy model's height opens it around units (0: never).
                    if meta.canopy {
                        meta.rest_bounds.max[1] - meta.rest_bounds.min[1]
                    } else {
                        0.0
                    },
                    meta.plant_height.unwrap_or(12.0),
                ],
                anim,
                clip,
            };
            model_uniforms.extend_from_slice(bytemuck::bytes_of(&uniform));
            model_uniforms.resize(
                model_uniforms.len().next_multiple_of(MODEL_STRIDE as usize),
                0,
            );

            let casts = materials.iter().any(|m| m.casts_shadow);
            let (center, radius) = sphere(meta);
            let height = meta.rest_bounds.max[1] - meta.rest_bounds.min[1];
            let (mut reach, mut model_cuts) = (0.0f32, 0);
            let (mut rmin, mut rmax) = (f32::MAX, 0.0f32);
            for &(input, instance, paint) in placed {
                slot_of[input] = items.len() as u32;
                let t = instance.transform;
                let rows = t.transpose();
                gpu_instances.push(InstanceGpu {
                    rows: [
                        rows.x_axis.to_array(),
                        rows.y_axis.to_array(),
                        rows.z_axis.to_array(),
                    ],
                    color: instance
                        .owner_color
                        .map_or([0.0; 4], |c| [c[0], c[1], c[2], 1.0]),
                    tint: instance
                        .tint
                        .map_or([1.0, 1.0, 1.0, 0.0], |c| [c[0], c[1], c[2], 1.0]),
                    baked: instance.baked.map_or([0.0; 4], |b| {
                        [b.lightmap[0], b.lightmap[1], b.shadow[0], b.shadow[1]]
                    }),
                    // Only where the landscape carries the entry and the model the
                    // coordinates to look it up with.
                    baked_entry: instance
                        .baked
                        .filter(|b| {
                            meta.lightmap_uvs.is_some()
                                && baked.is_some_and(|m| b.entry < m.file.entries)
                        })
                        .map_or([0.0; 4], |b| [b.entry as f32, 1.0, 0.0, 0.0]),
                    ground: instance.ground.map_or([0.0; 4], |g| [g[0], g[1], 1.0, 0.0]),
                });
                if let Some(base) = paint {
                    let entry = &mut gpu_instances.last_mut().expect("pushed").baked_entry;
                    entry[2] = base as f32;
                    entry[3] = 1.0;
                }
                let scale_y = t.y_axis.truncate().length();
                let sphere = world_sphere(&t, center, radius);
                rmin = rmin.min(sphere.w);
                rmax = rmax.max(sphere.w);
                let top = sphere.y + sphere.w - t.w_axis.y + SWAY_REACH;
                reach = reach.max(top);
                // What may cut it, with a margin over the shader's own tests.
                let mut cuts = 0;
                if meta.canopy && uniform.wind[2] > 0.0 {
                    if uniform.wind[2] * scale_y >= CUTAWAY_HEIGHT * 0.999 {
                        cuts |= CUT_CUTAWAY;
                    }
                    if top >= RTS_CEILING * 0.999 {
                        cuts |= CUT_CEILING;
                    }
                }
                model_cuts |= cuts;
                items.push(CullItem {
                    sphere: sphere.to_array(),
                    info: [
                        model_index as u32,
                        u32::from(casts && height * scale_y >= STATIC_SHADOW_MIN_HEIGHT),
                        0,
                        cuts,
                    ],
                });
            }
            let count = placed.len() as u32;
            let padded = count.next_multiple_of(SLOT_ALIGN).max(SLOT_ALIGN);
            largest = largest.max(padded);
            // Its levels of detail: the full mesh, then the hand-made levels that switch by
            // screen size (Unreal's for its static meshes), each a stream with its own lists.
            let mut levels = vec![StaticLevel {
                screen: f32::INFINITY,
                sections: meta
                    .sections
                    .iter()
                    .map(|s| [s.first_index, s.index_count])
                    .collect(),
                depth: [0, meta.depth.index_count],
            }];
            levels.extend(
                meta.lods
                    .iter()
                    .filter_map(|l| {
                        l.screen_size.map(|screen| StaticLevel {
                            screen,
                            sections: l.sections.clone(),
                            depth: l.depth,
                        })
                    })
                    .take(MAX_LEVELS - 1),
            );
            let first_stream = stream_regions.len();
            for _ in &levels {
                stream_regions.push([slots, slots + padded, slots + padded * 2]);
                slots += padded * LISTS as u32;
            }
            let masked_shadow_sections = meta
                .depth
                .masked
                .iter()
                .map(|&s| s as usize)
                .filter(|&s| s < meta.sections.len())
                .collect();
            models.push(GpuModel {
                name: (*name).to_owned(),
                vertices,
                colors,
                leaves,
                lightmap_uvs,
                tangents,
                indices,
                index_format: wgpu_index(meta.index_format),
                depth_positions,
                depth_indices,
                sections: meta.sections.clone(),
                materials,
                masked_shadow_sections,
                canopy: uniform.wind[2] > 0.0,
                reach,
                cuts: model_cuts,
                levels,
                first_stream,
                radius: [rmin.min(rmax), rmax],
                instances: count,
            });
        }

        // Draw records and their indirect arguments.
        let mut args: Vec<wgpu::util::DrawIndexedIndirectArgs> = Vec::new();
        let mut draw_info: Vec<[u32; 4]> = Vec::new();
        let mut forward_draws = Vec::new();
        let mut blend_draws = Vec::new();
        let mut shadow_draws = Vec::new();
        for (m, model) in models.iter().enumerate() {
            // Canopy models also draw the instances that may be cut, from their own list.
            let lists: &[usize] = if model.canopy {
                &[CAMERA_LIST, CUT_LIST]
            } else {
                &[CAMERA_LIST]
            };
            for (level, lod) in model.levels.iter().enumerate() {
                let stream = model.first_stream + level;
                for (s, section) in model.sections.iter().enumerate() {
                    let [first_index, index_count] = lod.sections.get(s).copied().unwrap_or([0, 0]);
                    if index_count == 0 {
                        continue;
                    }
                    for &list in lists {
                        let record = DrawRecord {
                            model: m,
                            section: Some(s),
                            list,
                            args: args.len(),
                            stream,
                        };
                        args.push(wgpu::util::DrawIndexedIndirectArgs {
                            index_count,
                            instance_count: 0,
                            first_index,
                            base_vertex: section.base_vertex as i32,
                            first_instance: 0,
                        });
                        draw_info.push([stream as u32, list as u32, 0, 0]);
                        if model.materials[section.material as usize]
                            .variant
                            .is_blend()
                        {
                            blend_draws.push(record);
                        } else {
                            forward_draws.push(record);
                        }
                    }
                }
                // A drop (D227) casts no solid shadow.
                let all_drops = model.materials.iter().all(|m| m.variant == Variant::Drop);
                if lod.depth[1] > 0 && !all_drops {
                    shadow_draws.push(DrawRecord {
                        model: m,
                        section: None,
                        list: SUN_LIST,
                        args: args.len(),
                        stream,
                    });
                    args.push(wgpu::util::DrawIndexedIndirectArgs {
                        index_count: lod.depth[1],
                        instance_count: 0,
                        first_index: lod.depth[0],
                        base_vertex: 0,
                        first_instance: 0,
                    });
                    draw_info.push([stream as u32, SUN_LIST as u32, 0, 0]);
                }
                for &s in &model.masked_shadow_sections {
                    let section = model.sections[s];
                    let [first_index, index_count] = lod.sections.get(s).copied().unwrap_or([0, 0]);
                    if index_count == 0 {
                        continue;
                    }
                    shadow_draws.push(DrawRecord {
                        model: m,
                        section: Some(s),
                        list: SUN_LIST,
                        args: args.len(),
                        stream,
                    });
                    args.push(wgpu::util::DrawIndexedIndirectArgs {
                        index_count,
                        instance_count: 0,
                        first_index,
                        base_vertex: section.base_vertex as i32,
                        first_instance: 0,
                    });
                    draw_info.push([stream as u32, SUN_LIST as u32, 0, 0]);
                }
            }
        }
        // Group draws by pipeline to save state changes.
        forward_draws.sort_by_key(|d| {
            let model = &models[d.model];
            let section = model.sections[d.section.unwrap_or(0)];
            (
                model.materials[section.material as usize].variant,
                d.list,
                d.model,
                d.stream,
            )
        });

        let storage_init = |label: &str, contents: &[u8], extra| {
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some(label),
                // Buffers may not be empty.
                contents: if contents.is_empty() {
                    &[0u8; 64]
                } else {
                    contents
                },
                usage: wgpu::BufferUsages::STORAGE | extra,
            })
        };
        let instance_buffer = storage_init(
            "static instances",
            bytemuck::cast_slice(&gpu_instances),
            wgpu::BufferUsages::empty(),
        );
        let item_buffer = storage_init(
            "static cull items",
            bytemuck::cast_slice(&items),
            wgpu::BufferUsages::COPY_DST,
        );
        let regions: Vec<[u32; 4]> = stream_regions
            .iter()
            .map(|r| [r[0], r[1], r[2], 0])
            .collect();
        let model_levels: Vec<ModelLevels> = models
            .iter()
            .map(|m| {
                let mut screens = [0.0f32; 4];
                for (i, l) in m.levels.iter().skip(1).enumerate() {
                    screens[i] = l.screen;
                }
                ModelLevels {
                    stream: [m.first_stream as u32, m.levels.len() as u32, 0, 0],
                    screens,
                }
            })
            .collect();
        let level_buffer = storage_init(
            "static levels of detail",
            bytemuck::cast_slice(&model_levels),
            wgpu::BufferUsages::empty(),
        );
        let region_buffer = storage_init(
            "static regions",
            bytemuck::cast_slice(&regions),
            wgpu::BufferUsages::empty(),
        );
        let draw_buffer = storage_init(
            "static draws",
            bytemuck::cast_slice(&draw_info),
            wgpu::BufferUsages::empty(),
        );
        let arg_bytes: Vec<u8> = args.iter().flat_map(|a| a.as_bytes().to_vec()).collect();
        let args_buffer = storage_init(
            "static draw arguments",
            &arg_bytes,
            wgpu::BufferUsages::INDIRECT | wgpu::BufferUsages::COPY_SRC,
        );
        let counters = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("static counters"),
            size: (stream_regions.len().max(1) * LISTS * 4) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let visible = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("static visible lists"),
            // Every region is bound with the largest region's size, so the last one
            // needs room behind it.
            size: u64::from(slots + largest) * 4,
            usage: wgpu::BufferUsages::STORAGE,
            mapped_at_creation: false,
        });
        let paint_buffer = storage_init(
            "static paints",
            bytemuck::cast_slice(&paints),
            wgpu::BufferUsages::empty(),
        );
        bytes += paints.len() as u64 * 4;
        let idle_skin_buffer = storage_init(
            "static idle skin",
            bytemuck::cast_slice(&idle_skin),
            wgpu::BufferUsages::empty(),
        );
        let idle_frame_buffer = storage_init(
            "static idle frames",
            bytemuck::cast_slice(&idle_frames),
            wgpu::BufferUsages::empty(),
        );
        bytes += (idle_skin.len() * 8 + idle_frames.len() * 16) as u64;
        if model_uniforms.is_empty() {
            model_uniforms.resize(MODEL_STRIDE as usize, 0);
        }
        let model_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("static models"),
            contents: &model_uniforms,
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let cut_blocks = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("cutaway blocks"),
            size: (crate::cutaway::BLOCKS[0] * crate::cutaway::BLOCKS[1] * 4) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let params = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("cull params"),
            size: std::mem::size_of::<CullParams>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        bytes += (gpu_instances.len() * std::mem::size_of::<InstanceGpu>()
            + items.len() * 32
            + slots as usize * 4
            + args.len() * 20) as u64;

        // The baked light of placed models (the landscape's mesh lightmaps): its entries and
        // pages, or one blank entry and texel.
        let blank_entry = [0.0f32; crate::landscape::MESH_ENTRY_WORDS];
        let baked_entries = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("baked light entries"),
            contents: bytemuck::cast_slice(baked.map_or(&blank_entry[..], |b| &b.entries[..])),
            usage: wgpu::BufferUsages::STORAGE,
        });
        let (page_size, pages, page_bytes) = match baked {
            Some(b) => (b.file.page_size, b.file.pages.max(1), &b.pages[..]),
            None => ([1, 1], 1, &[0u8; 4][..]),
        };
        let baked_texture = device.create_texture_with_data(
            queue,
            &wgpu::TextureDescriptor {
                label: Some("baked light pages"),
                size: wgpu::Extent3d {
                    width: page_size[0],
                    height: page_size[1],
                    depth_or_array_layers: pages,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            page_bytes,
        );
        bytes += page_bytes.len() as u64;
        let baked_view = baked_texture.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            ..Default::default()
        });
        let baked_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("baked light"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        let instance_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("static instances"),
            layout: &instance_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: instance_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &visible,
                        offset: 0,
                        size: wgpu::BufferSize::new(u64::from(largest) * 4),
                    }),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &model_buffer,
                        offset: 0,
                        size: wgpu::BufferSize::new(std::mem::size_of::<ModelUniform>() as u64),
                    }),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: idle_skin_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 9,
                    resource: paint_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: idle_frame_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: baked_entries.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 6,
                    resource: wgpu::BindingResource::TextureView(&baked_view),
                },
                wgpu::BindGroupEntry {
                    binding: 7,
                    resource: wgpu::BindingResource::Sampler(&baked_sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 8,
                    resource: wgpu::BindingResource::TextureView(&ground.view),
                },
            ],
        });

        // Culling.
        let comp = wgpu::ShaderStages::COMPUTE;
        let cull_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("cull"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: comp,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                storage(1, false, comp, true),
                storage(2, false, comp, true),
                storage(3, false, comp, false),
                storage(4, false, comp, false),
                storage(5, false, comp, true),
                storage(6, false, comp, false),
                storage(7, false, comp, true),
                storage(8, false, comp, true),
            ],
        });
        let cull_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("cull"),
            layout: &cull_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: params.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: item_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: region_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: counters.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: visible.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: draw_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 6,
                    resource: args_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 7,
                    resource: cut_blocks.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 8,
                    resource: level_buffer.as_entire_binding(),
                },
            ],
        });
        let (cull_pipeline, finish_pipeline) = kept.get("statics cull", || {
            let cull_module =
                crate::shader::module(device, "cull", &[], include_str!("../shaders/cull.wgsl"));
            let cull_pipeline_layout =
                device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("cull"),
                    bind_group_layouts: &[Some(&cull_layout)],
                    immediate_size: 0,
                });
            let compute = |entry| {
                device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                    label: Some(entry),
                    layout: Some(&cull_pipeline_layout),
                    module: &cull_module,
                    entry_point: Some(entry),
                    compilation_options: Default::default(),
                    cache: None,
                })
            };
            (compute("cull"), compute("finish"))
        });

        // Drawing.
        let (
            pipelines,
            prepass_pipelines,
            cut_pipelines,
            occlusion_pipelines,
            rock_pipelines,
            depth_pipeline,
            plain_depth_pipeline,
            masked_pipeline,
        ) = kept.get("statics", || {
            let module = crate::shader::module(
                device,
                "statics",
                crate::shader::MODEL,
                include_str!("../shaders/statics.wgsl"),
            );
            let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("statics"),
                bind_group_layouts: &[
                    Some(frame_layout),
                    Some(textures.layout()),
                    Some(&instance_layout),
                ],
                immediate_size: 0,
            });
            let main_attributes =
                wgpu::vertex_attr_array![0 => Unorm16x4, 1 => Snorm16x2, 2 => Unorm16x2];
            let color_attributes = wgpu::vertex_attr_array![3 => Unorm8x4];
            let leaf_attributes = wgpu::vertex_attr_array![4 => Unorm16x4];
            let lightmap_attributes = wgpu::vertex_attr_array![5 => Float32x2];
            let tangent_attributes = wgpu::vertex_attr_array![6 => Snorm16x4];
            let main_buffers = [
                Some(wgpu::VertexBufferLayout {
                    array_stride: 16,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &main_attributes,
                }),
                Some(wgpu::VertexBufferLayout {
                    array_stride: 4,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &color_attributes,
                }),
                Some(wgpu::VertexBufferLayout {
                    array_stride: 8,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &leaf_attributes,
                }),
                Some(wgpu::VertexBufferLayout {
                    array_stride: 8,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &lightmap_attributes,
                }),
                Some(wgpu::VertexBufferLayout {
                    array_stride: 8,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &tangent_attributes,
                }),
            ];
            let mut pipelines = HashMap::new();
            for variant in Variant::ALL {
                let (cull_mode, blend) = variant.states();
                let opaque = matches!(variant, Variant::Opaque { .. });
                let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some("statics"),
                    layout: Some(&layout),
                    vertex: wgpu::VertexState {
                        module: &module,
                        entry_point: Some("vs_main"),
                        compilation_options: Default::default(),
                        buffers: &main_buffers,
                    },
                    primitive: wgpu::PrimitiveState {
                        cull_mode,
                        ..Default::default()
                    },
                    depth_stencil: Some(if blend.is_none() {
                        targets::scene_depth_prepassed(true)
                    } else {
                        targets::scene_depth(false)
                    }),
                    multisample: wgpu::MultisampleState::default(),
                    fragment: Some(wgpu::FragmentState {
                        module: &module,
                        entry_point: Some(if opaque { "fs_opaque" } else { "fs_main" }),
                        compilation_options: Default::default(),
                        targets: &targets::forward_targets(blend, blend.is_none()),
                    }),
                    multiview_mask: None,
                    cache: None,
                });
                pipelines.insert(variant, pipeline);
            }
            let mut occlusion_pipelines = HashMap::new();
            for double_sided in [false, true] {
                occlusion_pipelines.insert(
                    double_sided,
                    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                        label: Some("statics occlusion"),
                        layout: Some(&layout),
                        vertex: wgpu::VertexState {
                            module: &module,
                            entry_point: Some("vs_main"),
                            compilation_options: Default::default(),
                            buffers: &main_buffers,
                        },
                        primitive: wgpu::PrimitiveState {
                            cull_mode: (!double_sided).then_some(wgpu::Face::Back),
                            ..Default::default()
                        },
                        depth_stencil: Some(crate::occlusion::depth_state()),
                        multisample: wgpu::MultisampleState::default(),
                        fragment: Some(wgpu::FragmentState {
                            module: &module,
                            entry_point: Some("fs_occlusion"),
                            compilation_options: Default::default(),
                            targets: &crate::occlusion::targets(),
                        }),
                        multiview_mask: None,
                        cache: None,
                    }),
                );
            }
            // Layered rock: opaque, single-sided, never cut; its own program.
            let rock_module = crate::shader::module(
                device,
                "statics rock",
                crate::shader::MODEL_ROCK,
                include_str!("../shaders/statics.wgsl"),
            );
            let rock_pipeline =
                |label,
                 depth,
                 multisample,
                 fragment,
                 targets: &[Option<wgpu::ColorTargetState>]| {
                    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                        label: Some(label),
                        layout: Some(&layout),
                        vertex: wgpu::VertexState {
                            module: &rock_module,
                            entry_point: Some("vs_main"),
                            compilation_options: Default::default(),
                            buffers: &main_buffers,
                        },
                        primitive: wgpu::PrimitiveState {
                            cull_mode: Some(wgpu::Face::Back),
                            ..Default::default()
                        },
                        depth_stencil: Some(depth),
                        multisample,
                        fragment: Some(wgpu::FragmentState {
                            module: &rock_module,
                            entry_point: Some(fragment),
                            compilation_options: Default::default(),
                            targets,
                        }),
                        multiview_mask: None,
                        cache: None,
                    })
                };
            let rock_pipelines = [
                rock_pipeline(
                    "statics rock",
                    targets::scene_depth_prepassed(true),
                    wgpu::MultisampleState::default(),
                    "fs_opaque",
                    &targets::forward_targets(None, true),
                ),
                rock_pipeline(
                    "statics rock occlusion",
                    crate::occlusion::depth_state(),
                    wgpu::MultisampleState::default(),
                    "fs_occlusion",
                    &crate::occlusion::targets(),
                ),
            ];
            let mut prepass_pipelines = HashMap::new();
            let mut cut_pipelines = HashMap::new();
            for double_sided in [false, true] {
                let primitive = wgpu::PrimitiveState {
                    cull_mode: (!double_sided).then_some(wgpu::Face::Back),
                    ..Default::default()
                };
                let pipeline =
                    |label, vertex, depth, fragment, targets: &[Option<wgpu::ColorTargetState>]| {
                        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                            label: Some(label),
                            layout: Some(&layout),
                            vertex: wgpu::VertexState {
                                module: &module,
                                entry_point: Some(vertex),
                                compilation_options: Default::default(),
                                buffers: &main_buffers,
                            },
                            primitive,
                            depth_stencil: Some(depth),
                            multisample: wgpu::MultisampleState::default(),
                            fragment: Some(wgpu::FragmentState {
                                module: &module,
                                entry_point: Some(fragment),
                                compilation_options: Default::default(),
                                targets,
                            }),
                            multiview_mask: None,
                            cache: None,
                        })
                    };
                prepass_pipelines.insert(
                    double_sided,
                    pipeline(
                        "statics prepass",
                        "vs_prepass",
                        targets::scene_depth(true),
                        "fs_prepass_cut",
                        &targets::depth_only_targets(),
                    ),
                );
                cut_pipelines.insert(
                    double_sided,
                    pipeline(
                        "statics after prepass",
                        "vs_lit",
                        targets::scene_depth_equal(),
                        "fs_lit",
                        &targets::forward_targets(None, true),
                    ),
                );
            }
            let depth_attributes = wgpu::vertex_attr_array![0 => Unorm16x4];
            let depth_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("statics depth"),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vs_depth"),
                    compilation_options: Default::default(),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: 8,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &depth_attributes,
                    })],
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: Some(targets::shadow_depth()),
                multisample: wgpu::MultisampleState::default(),
                // Only to cut giants at the shadow ceiling (statics.wgsl `fs_depth`).
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some("fs_depth"),
                    compilation_options: Default::default(),
                    targets: &[],
                }),
                multiview_mask: None,
                cache: None,
            });
            let plain_depth_pipeline =
                device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some("statics plain depth"),
                    layout: Some(&layout),
                    vertex: wgpu::VertexState {
                        module: &module,
                        entry_point: Some("vs_depth"),
                        compilation_options: Default::default(),
                        buffers: &[Some(wgpu::VertexBufferLayout {
                            array_stride: 8,
                            step_mode: wgpu::VertexStepMode::Vertex,
                            attributes: &depth_attributes,
                        })],
                    },
                    primitive: wgpu::PrimitiveState::default(),
                    depth_stencil: Some(targets::shadow_depth()),
                    multisample: wgpu::MultisampleState::default(),
                    fragment: None,
                    multiview_mask: None,
                    cache: None,
                });
            let masked_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("statics masked depth"),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vs_masked"),
                    compilation_options: Default::default(),
                    buffers: &main_buffers,
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: Some(targets::shadow_depth()),
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some("fs_masked"),
                    compilation_options: Default::default(),
                    targets: &[],
                }),
                multiview_mask: None,
                cache: None,
            });
            (
                pipelines,
                prepass_pipelines,
                cut_pipelines,
                occlusion_pipelines,
                rock_pipelines,
                depth_pipeline,
                plain_depth_pipeline,
                masked_pipeline,
            )
        });

        // Water drops (D227): `fs_drop` over the scene and depth the opaque pass left (the
        // copies the water reads), in a fourth group; drawn with the blended sections.
        let (drop_pipeline, behind_layout, behind_sampler) = kept.get("statics drop", || {
            let module = crate::shader::module(
                device,
                "statics drop",
                crate::shader::MODEL,
                include_str!("../shaders/statics.wgsl"),
            );
            let frag = wgpu::ShaderStages::FRAGMENT;
            let texture = |binding| wgpu::BindGroupLayoutEntry {
                binding,
                visibility: frag,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            };
            let behind_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("statics drop behind"),
                entries: &[
                    texture(0),
                    texture(1),
                    wgpu::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: frag,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                ],
            });
            let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("statics drop"),
                bind_group_layouts: &[
                    Some(frame_layout),
                    Some(textures.layout()),
                    Some(&instance_layout),
                    Some(&behind_layout),
                ],
                immediate_size: 0,
            });
            let main_attributes =
                wgpu::vertex_attr_array![0 => Unorm16x4, 1 => Snorm16x2, 2 => Unorm16x2];
            let color_attributes = wgpu::vertex_attr_array![3 => Unorm8x4];
            let leaf_attributes = wgpu::vertex_attr_array![4 => Unorm16x4];
            let lightmap_attributes = wgpu::vertex_attr_array![5 => Float32x2];
            let tangent_attributes = wgpu::vertex_attr_array![6 => Snorm16x4];
            let buffers = [
                Some(wgpu::VertexBufferLayout {
                    array_stride: 16,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &main_attributes,
                }),
                Some(wgpu::VertexBufferLayout {
                    array_stride: 4,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &color_attributes,
                }),
                Some(wgpu::VertexBufferLayout {
                    array_stride: 8,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &leaf_attributes,
                }),
                Some(wgpu::VertexBufferLayout {
                    array_stride: 8,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &lightmap_attributes,
                }),
                Some(wgpu::VertexBufferLayout {
                    array_stride: 8,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &tangent_attributes,
                }),
            ];
            let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("statics drop"),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vs_main"),
                    compilation_options: Default::default(),
                    buffers: &buffers,
                },
                primitive: wgpu::PrimitiveState {
                    cull_mode: Some(wgpu::Face::Back),
                    ..Default::default()
                },
                depth_stencil: Some(targets::scene_depth(true)),
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some("fs_drop"),
                    compilation_options: Default::default(),
                    targets: &targets::forward_targets(None, true),
                }),
                multiview_mask: None,
                cache: None,
            });
            let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("statics drop behind"),
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                ..Default::default()
            });
            (pipeline, behind_layout, sampler)
        });
        let has_drops = blend_draws.iter().any(|d| {
            let model = &models[d.model];
            let section = model.sections[d.section.unwrap_or(0)];
            model.materials[section.material as usize].variant == Variant::Drop
        });

        let stats = StaticsStats {
            models: models.len() as u32,
            instances: items.len() as u32,
            animated,
            forward_draws: (forward_draws.len() + blend_draws.len()) as u32,
            shadow_draws: shadow_draws.len() as u32,
        };
        tracing::info!(?stats, "statics");
        let cells = ModelCells::new(
            models.len(),
            items
                .iter()
                .map(|i| (i.info[0] as usize, Vec4::from_array(i.sphere))),
        );
        let blend_spheres: Vec<(usize, Vec4)> = {
            let sorted: std::collections::BTreeSet<usize> = blend_draws
                .iter()
                .filter(|d| {
                    let model = &models[d.model];
                    let section = model.sections[d.section.unwrap_or(0)];
                    !model.materials[section.material as usize]
                        .variant
                        .is_order_free()
                })
                .map(|d| d.model)
                .collect();
            items
                .iter()
                .map(|i| (i.info[0] as usize, Vec4::from_array(i.sphere)))
                .filter(|(m, _)| sorted.contains(m))
                .collect()
        };
        Ok(Self {
            in_camera: vec![!0; stream_regions.len().div_ceil(64).max(1)],
            in_sun: vec![!0; stream_regions.len().div_ceil(64).max(1)],
            in_near_cascade: None,
            stream_regions,
            cells,
            items: items.len() as u32,
            draws: args.len() as u32,
            item_info: items.iter().map(|i| i.info).collect(),
            item_buffer,
            slot_of,
            models,
            forward_draws,
            blend_order: (0..blend_draws.len()).collect(),
            blend_spheres,
            blend_draws,
            shadow_draws,
            pipelines,
            prepass_pipelines,
            cut_pipelines,
            occlusion_pipelines,
            rock_pipelines,
            depth_pipeline,
            plain_depth_pipeline,
            masked_pipeline,
            drop_pipeline,
            behind_layout,
            behind_sampler,
            behind: None,
            has_drops,
            instance_group,
            cull_group,
            cull_pipeline,
            finish_pipeline,
            params,
            counters,
            cut_blocks,
            cut_blocks_current: std::cell::Cell::new(false),
            args: args_buffer,
            bytes,
            stats,
        })
    }

    /// Sets the culling planes of the camera and the sun, and the cutaway's units (`None`
    /// while the cutaway is shut; `changed`: the mask changed since the last frame).
    #[allow(clippy::too_many_arguments)]
    pub fn prepare(
        &mut self,
        queue: &impl crate::upload::Writes,
        camera: Mat4,
        sun: Mat4,
        casters: &CasterCull,
        cutaway: Option<&crate::cutaway::CutawayMask>,
        changed: bool,
        eye: Vec3,
        lod_scale: f32,
        near_cascade: Option<Mat4>,
    ) {
        let streams = self.stream_regions.len();
        let models = &self.models;
        let levels = |m: usize| {
            let model = &models[m];
            let mut screens = [0.0f32; 4];
            for (i, l) in model.levels.iter().skip(1).enumerate() {
                screens[i] = l.screen;
            }
            (
                model.first_stream,
                model.levels.len(),
                screens,
                model.radius,
            )
        };
        self.in_camera =
            self.cells
                .streams(&frustum_planes(camera), eye, lod_scale, streams, levels);
        self.in_sun = self
            .cells
            .streams(&frustum_planes(sun), eye, lod_scale, streams, levels);
        // A caster outside a cascade's box casts nothing into its map (the map is an
        // orthographic projection along the sun).
        self.in_near_cascade = near_cascade.map(|near| {
            self.cells
                .streams(&frustum_planes(near), eye, lod_scale, streams, levels)
        });
        if self.blend_draws.len() > 1 {
            // Each alpha-blended model's nearest instance in view (`w` of the view).
            let planes = frustum_planes(camera);
            let w = camera.row(3);
            let mut depths = vec![f32::MAX; self.models.len()];
            for &(m, sphere) in &self.blend_spheres {
                if sphere_visible(&planes, sphere) {
                    depths[m] = depths[m].min(w.dot(sphere.truncate().extend(1.0)));
                }
            }
            let variant = |d: &DrawRecord| {
                let model = &self.models[d.model];
                let section = model.sections[d.section.unwrap_or(0)];
                model.materials[section.material as usize].variant
            };
            let draws = &self.blend_draws;
            self.blend_order.sort_by(|&a, &b| {
                let (da, db) = (&draws[a], &draws[b]);
                let (va, vb) = (variant(da), variant(db));
                va.is_order_free()
                    .cmp(&vb.is_order_free())
                    .then(depths[db.model].total_cmp(&depths[da.model]))
                    .then((da.model, da.section, da.list).cmp(&(db.model, db.section, db.list)))
            });
        }
        let mut planes = [[0.0; 4]; 12];
        for (i, p) in frustum_planes(camera)
            .iter()
            .chain(frustum_planes(sun).iter())
            .enumerate()
        {
            planes[i] = p.to_array();
        }
        let params = CullParams {
            planes,
            counts: [self.items, self.draws, 0, 0],
            caster_planes: casters.planes.map(|p| p.to_array()),
            sweep: casters.sweep.to_array(),
            floor: [casters.floor, 0.0, 0.0, 0.0],
            sun_depth: casters.depth.to_array(),
            view_proj: camera.to_cols_array_2d(),
            cutaway: [
                if cutaway.is_some() { 1.0 } else { 0.0 },
                crate::cutaway::BLOCKS[0] as f32,
                crate::cutaway::BLOCKS[1] as f32,
                0.0,
            ],
            eye: [eye.x, eye.y, eye.z, lod_scale],
        };
        queue.write_buffer(&self.params, 0, bytemuck::bytes_of(&params));
        match cutaway {
            Some(mask) if changed || !self.cut_blocks_current.get() => {
                queue.write_buffer(
                    &self.cut_blocks,
                    0,
                    bytemuck::cast_slice(&mask.block_depths()),
                );
                self.cut_blocks_current.set(true);
            }
            Some(_) => {}
            None => self.cut_blocks_current.set(false),
        }
    }

    /// Clears the counters (record before the culling pass).
    pub fn clear(&self, encoder: &mut wgpu::CommandEncoder) {
        encoder.clear_buffer(&self.counters, 0, None);
    }

    pub fn cull(&self, pass: &mut wgpu::ComputePass<'_>) {
        if self.items == 0 {
            return;
        }
        pass.set_bind_group(0, &self.cull_group, &[]);
        pass.set_pipeline(&self.cull_pipeline);
        pass.dispatch_workgroups(self.items.div_ceil(64), 1, 1);
        pass.set_pipeline(&self.finish_pipeline);
        pass.dispatch_workgroups(self.draws.div_ceil(64), 1, 1);
    }

    fn offsets(&self, model: usize, stream: usize, list: usize) -> [u32; 2] {
        [
            self.stream_regions[stream][list] * 4,
            (model as u64 * MODEL_STRIDE) as u32,
        ]
    }

    /// Whether the cutaway or the RTS ceiling may cut model `m` this frame (statics.wgsl
    /// `cut`); `cutaway`: the frame's cutaway is open somewhere.
    fn may_cut(&self, m: usize, cutaway: bool) -> bool {
        let model = &self.models[m];
        model.canopy
            && ((cutaway && model.cuts & CUT_CUTAWAY != 0) || model.cuts & CUT_CEILING != 0)
    }

    /// Draws sections; opaque sections of the instances that may be cut draw after their
    /// prepass.
    fn draw_sections<'a>(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        draws: impl Iterator<Item = &'a DrawRecord>,
        cutaway: bool,
    ) -> u32 {
        let mut current: Option<(Variant, bool, bool)> = None;
        let mut bound_model = (usize::MAX, usize::MAX);
        let mut count = 0;
        for draw in draws {
            // No instance of a model nothing can cut this frame is in its cut list, nor of
            // a model out of view in any list.
            if (draw.list == CUT_LIST && !self.may_cut(draw.model, cutaway))
                || !has_model(&self.in_camera, draw.stream)
            {
                continue;
            }
            count += 1;
            let model = &self.models[draw.model];
            let section = model.sections[draw.section.expect("a section draw")];
            let material = &model.materials[section.material as usize];
            let cut = matches!(material.variant, Variant::Opaque { .. }) && draw.list == CUT_LIST;
            let rock = material.rock && !cut;
            if current != Some((material.variant, cut, rock)) {
                match material.variant {
                    _ if rock => pass.set_pipeline(&self.rock_pipelines[0]),
                    Variant::Opaque { double_sided } if cut => {
                        pass.set_pipeline(&self.cut_pipelines[&double_sided]);
                    }
                    Variant::Drop => {
                        let Some(behind) = &self.behind else {
                            count -= 1;
                            continue;
                        };
                        pass.set_pipeline(&self.drop_pipeline);
                        pass.set_bind_group(3, behind, &[]);
                    }
                    variant => pass.set_pipeline(&self.pipelines[&variant]),
                }
                current = Some((material.variant, cut, rock));
            }
            if bound_model.0 != draw.model {
                pass.set_vertex_buffer(0, model.vertices.slice(..));
                pass.set_vertex_buffer(1, model.colors.slice(..));
                pass.set_vertex_buffer(2, model.leaves.slice(..));
                pass.set_vertex_buffer(3, model.lightmap_uvs.slice(..));
                pass.set_vertex_buffer(4, model.tangents.slice(..));
                pass.set_index_buffer(model.indices.slice(..), model.index_format);
            }
            if bound_model != (draw.model, draw.stream * LISTS + draw.list) {
                pass.set_bind_group(
                    2,
                    &self.instance_group,
                    &self.offsets(draw.model, draw.stream, draw.list),
                );
                bound_model = (draw.model, draw.stream * LISTS + draw.list);
            }
            pass.set_bind_group(1, &material.bind_group, &[]);
            pass.draw_indexed_indirect(&self.args, (draw.args * 20) as u64);
        }
        count
    }

    /// The depth prepass of opaque sections the cutaway or the RTS ceiling may cut: record
    /// first in the forward pass, before anything they may cover. `cutaway`: the frame's
    /// cutaway is open somewhere.
    pub fn draw_prepass(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        frame: &wgpu::BindGroup,
        cutaway: bool,
    ) -> u32 {
        pass.set_bind_group(0, frame, &[]);
        let mut current = None;
        let mut bound_model = usize::MAX;
        let mut count = 0;
        for draw in &self.forward_draws {
            let model = &self.models[draw.model];
            let section = model.sections[draw.section.expect("a section draw")];
            let material = &model.materials[section.material as usize];
            let Variant::Opaque { double_sided } = material.variant else {
                continue;
            };
            if draw.list != CUT_LIST
                || !self.may_cut(draw.model, cutaway)
                || !has_model(&self.in_camera, draw.stream)
            {
                continue;
            }
            if current != Some(double_sided) {
                pass.set_pipeline(&self.prepass_pipelines[&double_sided]);
                current = Some(double_sided);
            }
            if bound_model != draw.stream {
                pass.set_bind_group(
                    2,
                    &self.instance_group,
                    &self.offsets(draw.model, draw.stream, CUT_LIST),
                );
                pass.set_vertex_buffer(0, model.vertices.slice(..));
                pass.set_vertex_buffer(1, model.colors.slice(..));
                pass.set_vertex_buffer(2, model.leaves.slice(..));
                pass.set_vertex_buffer(3, model.lightmap_uvs.slice(..));
                pass.set_vertex_buffer(4, model.tangents.slice(..));
                pass.set_index_buffer(model.indices.slice(..), model.index_format);
                bound_model = draw.stream;
            }
            // The vertex stage reads the material (foliage flutter).
            pass.set_bind_group(1, &material.bind_group, &[]);
            pass.draw_indexed_indirect(&self.args, (draw.args * 20) as u64);
            count += 1;
        }
        count
    }

    /// Into the occlusion prepass: the opaque and masked sections the forward pass shades.
    pub fn draw_occlusion(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        frame: &wgpu::BindGroup,
        cutaway: bool,
    ) -> u32 {
        pass.set_bind_group(0, frame, &[]);
        let mut current = None;
        let mut bound_model = (usize::MAX, usize::MAX);
        let mut count = 0;
        for draw in &self.forward_draws {
            if (draw.list == CUT_LIST && !self.may_cut(draw.model, cutaway))
                || !has_model(&self.in_camera, draw.stream)
            {
                continue;
            }
            let model = &self.models[draw.model];
            let section = model.sections[draw.section.expect("a section draw")];
            let material = &model.materials[section.material as usize];
            let (Variant::Opaque { double_sided } | Variant::Mask { double_sided }) =
                material.variant
            else {
                continue;
            };
            if current != Some((double_sided, material.rock)) {
                pass.set_pipeline(if material.rock {
                    &self.rock_pipelines[1]
                } else {
                    &self.occlusion_pipelines[&double_sided]
                });
                current = Some((double_sided, material.rock));
            }
            if bound_model.0 != draw.model {
                pass.set_vertex_buffer(0, model.vertices.slice(..));
                pass.set_vertex_buffer(1, model.colors.slice(..));
                pass.set_vertex_buffer(2, model.leaves.slice(..));
                pass.set_vertex_buffer(3, model.lightmap_uvs.slice(..));
                pass.set_vertex_buffer(4, model.tangents.slice(..));
                pass.set_index_buffer(model.indices.slice(..), model.index_format);
            }
            if bound_model != (draw.model, draw.stream * LISTS + draw.list) {
                pass.set_bind_group(
                    2,
                    &self.instance_group,
                    &self.offsets(draw.model, draw.stream, draw.list),
                );
                bound_model = (draw.model, draw.stream * LISTS + draw.list);
            }
            pass.set_bind_group(1, &material.bind_group, &[]);
            pass.draw_indexed_indirect(&self.args, (draw.args * 20) as u64);
            count += 1;
        }
        count
    }

    pub fn draw_forward(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        frame: &wgpu::BindGroup,
        cutaway: bool,
    ) -> u32 {
        pass.set_bind_group(0, frame, &[]);
        self.draw_sections(pass, self.forward_draws.iter(), cutaway)
    }

    /// Whether any placed model has a drop's material (D227): the renderer then copies the
    /// scene for it after the opaque pass, as for water.
    pub fn has_drops(&self) -> bool {
        self.has_drops
    }

    /// Hands the drops the scene and depth copies they look through.
    pub fn set_behind(
        &mut self,
        device: &wgpu::Device,
        scene: &wgpu::TextureView,
        depth: &wgpu::TextureView,
    ) {
        if !self.has_drops {
            return;
        }
        self.behind = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("statics drop behind"),
            layout: &self.behind_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(scene),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(depth),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&self.behind_sampler),
                },
            ],
        }));
    }

    pub fn draw_transparent(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        frame: &wgpu::BindGroup,
    ) -> u32 {
        pass.set_bind_group(0, frame, &[]);
        self.draw_sections(
            pass,
            self.blend_order.iter().map(|&i| &self.blend_draws[i]),
            false,
        )
    }

    /// The casters' depth; `ceiling`: the biome's shadow ceiling over a giant's base.
    /// `near`: the near cascade's map (only what can reach it).
    pub fn draw_shadow(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        frame: &wgpu::BindGroup,
        ceiling: f32,
        near: bool,
    ) -> u32 {
        pass.set_bind_group(0, frame, &[]);
        let mut count = 0;
        let set = match (&self.in_near_cascade, near) {
            (Some(near), true) => near,
            _ => &self.in_sun,
        };
        for draw in &self.shadow_draws {
            if !has_model(set, draw.stream) {
                continue;
            }
            let model = &self.models[draw.model];
            pass.set_bind_group(
                2,
                &self.instance_group,
                &self.offsets(draw.model, draw.stream, SUN_LIST),
            );
            match draw.section {
                None => {
                    let (Some(positions), Some((indices, format))) =
                        (&model.depth_positions, &model.depth_indices)
                    else {
                        continue;
                    };
                    // Only a canopy model reaching the ceiling needs the cutting fragment.
                    pass.set_pipeline(if model.canopy && model.reach > ceiling {
                        &self.depth_pipeline
                    } else {
                        &self.plain_depth_pipeline
                    });
                    // The depth pipeline reads no material, but the layout wants one.
                    pass.set_bind_group(1, &model.materials[0].bind_group, &[]);
                    pass.set_vertex_buffer(0, positions.slice(..));
                    pass.set_index_buffer(indices.slice(..), *format);
                }
                Some(s) => {
                    let section = model.sections[s];
                    pass.set_pipeline(&self.masked_pipeline);
                    pass.set_bind_group(
                        1,
                        &model.materials[section.material as usize].bind_group,
                        &[],
                    );
                    pass.set_vertex_buffer(0, model.vertices.slice(..));
                    pass.set_vertex_buffer(1, model.colors.slice(..));
                    pass.set_vertex_buffer(2, model.leaves.slice(..));
                    pass.set_vertex_buffer(3, model.lightmap_uvs.slice(..));
                    pass.set_vertex_buffer(4, model.tangents.slice(..));
                    pass.set_index_buffer(model.indices.slice(..), model.index_format);
                }
            }
            pass.draw_indexed_indirect(&self.args, (draw.args * 20) as u64);
            count += 1;
        }
        count
    }

    /// Hides or shows instance `input` (its index in the list the scene was built from):
    /// a felled tree or a depleted deposit leaves the static scene while the live scene
    /// draws what it became. Writes 16 bytes.
    pub fn set_hidden(&mut self, queue: &wgpu::Queue, input: usize, hidden: bool) {
        let Some(&slot) = self.slot_of.get(input) else {
            return;
        };
        let info = &mut self.item_info[slot as usize];
        if (info[2] != 0) == hidden {
            return;
        }
        info[2] = u32::from(hidden);
        // `CullItem.info` follows the 16-byte sphere.
        let offset = u64::from(slot) * std::mem::size_of::<CullItem>() as u64 + 16;
        queue.write_buffer(&self.item_buffer, offset, bytemuck::bytes_of(info));
    }

    /// Triangles the latest culled frame drew for the camera and into the shadow map,
    /// read back from the indirect arguments (benchmarks; waits for the GPU).
    pub fn read_triangles(&self, device: &wgpu::Device, queue: &wgpu::Queue) -> (u64, u64) {
        let size = self.args.size();
        let readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("static draw arguments readback"),
            size,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&Default::default());
        encoder.copy_buffer_to_buffer(&self.args, 0, &readback, 0, size);
        queue.submit([encoder.finish()]);
        readback.map_async(wgpu::MapMode::Read, .., |_| {});
        if device.poll(wgpu::PollType::wait_indefinitely()).is_err() {
            return (0, 0);
        }
        let Ok(view) = readback.get_mapped_range(..) else {
            return (0, 0);
        };
        let args: &[u32] = bytemuck::cast_slice(&view);
        let sum = |draws: &[DrawRecord]| -> u64 {
            draws
                .iter()
                .map(|d| u64::from(args[d.args * 5]) * u64::from(args[d.args * 5 + 1]) / 3)
                .sum()
        };
        let camera = sum(&self.forward_draws) + sum(&self.blend_draws);
        (camera, sum(&self.shadow_draws))
    }

    /// Instances of each model, for reports.
    pub fn model_counts(&self) -> impl Iterator<Item = (&str, u32)> {
        self.models.iter().map(|m| (m.name.as_str(), m.instances))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::{FlatGround, RtsCamera};

    #[test]
    fn models_out_of_view_have_no_cell_in_it() {
        let view = RtsCamera::new([100.0, 100.0], None).view(16.0 / 9.0, &FlatGround);
        let planes = view.frustum();
        let spheres = [
            (0, Vec4::new(100.0, 0.0, 100.0, 2.0)),
            (1, Vec4::new(900.0, 0.0, 900.0, 2.0)),
            (1, Vec4::new(901.0, 0.0, 905.0, 2.0)),
            (70, Vec4::new(100.0, 0.0, 30.0, 40.0)),
        ];
        let cells = ModelCells::new(71, spheres.into_iter());
        let set = cells.touching(&planes);
        for (model, sphere) in spheres {
            // Every model with a visible instance is in the set.
            if sphere_visible(&planes, sphere) {
                assert!(has_model(&set, model), "{model}");
            }
        }
        assert!(has_model(&set, 0) && has_model(&set, 70));
        assert!(!has_model(&set, 1));
    }

    #[test]
    fn spheres_follow_the_transform_and_the_frustum() {
        let t = Mat4::from_scale_rotation_translation(
            Vec3::new(2.0, 3.0, 2.0),
            glam::Quat::from_rotation_y(1.0),
            Vec3::new(100.0, 0.0, 100.0),
        );
        let s = world_sphere(&t, Vec3::new(0.0, 1.0, 0.0), 2.0);
        assert!((s.truncate() - Vec3::new(100.0, 3.0, 100.0)).length() < 1e-4);
        assert_eq!(s.w, 6.0);
        let view = RtsCamera::new([100.0, 100.0], None).view(16.0 / 9.0, &FlatGround);
        let planes = view.frustum();
        assert!(sphere_visible(&planes, s));
        assert!(!sphere_visible(&planes, Vec4::new(400.0, 0.0, 100.0, 5.0)));
        // A sphere just outside a plane but overlapping it by its radius is kept.
        assert!(sphere_visible(&planes, Vec4::new(100.0, 0.0, 30.0, 40.0)));
    }
}
