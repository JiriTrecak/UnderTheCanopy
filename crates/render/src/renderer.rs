//! The renderer: owns the frame graph's resources and records its passes in order.

use crate::upload::Writes;
use crate::{
    actors::{ActorInstance, ActorsGpu},
    camera::{CameraView, frustum_planes},
    device::Gpu,
    effects::{EffectFrame, EffectsGpu, MAX_EFFECT_LIGHTS},
    environment::{BiomeConfig, Bloom, Lighting},
    fog::FogGpu,
    frame::{self, FrameParams, FrameUniform, PointLight},
    graph::{self, FrameGraph, PassKind, passes},
    minimap::{MinimapFrame, MinimapGpu},
    portrait::PortraitGpu,
    post::PostStack,
    quality::MAX_SCENERY_LIGHTS,
    quality::Quality,
    scenery_lights::MapLight,
    shadow,
    statics::{StaticInstance, StaticsGpu},
    targets::{FAR_DEPTH, SHADOW_FORMAT, Targets},
    terrain::{TerrainDesc, gpu::TerrainGpu},
    timing::GpuTimer,
    water::{
        WaterDesc,
        gpu::{WaterGpu, WaterStats},
    },
    world_ui::{AtlasImage, MAX_MARK_LIGHTS, WorldUiFrame, WorldUiGpu},
};
use anyhow::Result;
use glam::{Mat4, Vec3};
use std::time::Instant;

/// The lighting environment of a world: its resolved light, grade, bloom and weather.
#[derive(Debug, Clone)]
pub struct Environment {
    pub lighting: Lighting,
    /// The light's look-up table baked, [`crate::environment::GRADE_SIZE`]³ RGBA8.
    pub grade: Vec<u8>,
    /// Bloom of highlights.
    pub bloom: Bloom,
    /// The weather's snow, rain and fireflies.
    pub motes: Option<crate::environment::Motes>,
}

impl Environment {
    /// A look's environment.
    pub fn new(biome: &BiomeConfig) -> Self {
        Self {
            lighting: Lighting::resolve(biome),
            grade: crate::environment::bake_grade(biome.light.lut.as_ref()),
            bloom: biome.bloom,
            motes: None,
        }
    }

    /// This environment under a map's `weather`: falling snow or rain, or fireflies. The
    /// weather never changes the light.
    pub fn with_weather(mut self, weather: crate::environment::Weather) -> Self {
        let motes = weather.motes();
        self.motes = (motes != crate::environment::Motes::default()).then_some(motes);
        self
    }
}

/// The share of a model's size a close portrait frames, from its top.
const CLOSE_PORTRAIT: f32 = 0.42;
/// A humanoid's close portrait, in lengths of its head (neck to head top): how far it
/// reaches below the neck (the shoulders) and above the head (a crown, hair).
const PORTRAIT_SHOULDERS: f32 = 1.3;
const PORTRAIT_CROWN: f32 = 0.45;

/// The model the selection portrait shows: a posed live model (its transform's scale
/// and pose are kept; the portrait places and frames it) and whether it is a building
/// (framed from higher up).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PortraitSubject {
    pub instance: ActorInstance,
    pub building: bool,
    /// Head and shoulders: the upper half of the model fills the frame (a speaker's
    /// transmission), not all of it.
    pub close: bool,
    /// The model's own close framing (asset.json `display.portrait`), used over the
    /// automatic one when `close`.
    pub framing: Option<PortraitFraming>,
}

/// What a close portrait frames, in model space: a cube of side `size` round `focus`,
/// the model turned `turn` radians about its vertical axis (default [`PORTRAIT_TURN`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PortraitFraming {
    pub focus: Vec3,
    pub size: f32,
    pub turn: Option<f32>,
}

/// How far a portrait turns its model from facing the viewer, radians.
pub const PORTRAIT_TURN: f32 = -0.32;

/// What is drawn.
#[derive(Debug, Clone, Default)]
pub struct World {
    pub terrain: Option<TerrainDesc>,
    /// The ground drawn as an Unreal landscape (docs/renderer.md, the lighting model, D182).
    pub landscape: Option<crate::landscape::LandscapeDesc>,
    pub statics: Vec<StaticInstance>,
    /// Glows by model entry.
    pub glows: std::collections::BTreeMap<String, crate::statics::Glow>,
    /// The scenery's lights, however many: each frame shows those in view, within the
    /// quality's budget ([`crate::scenery_lights`]).
    pub point_lights: Vec<MapLight>,
    /// Live models to load up front (pack entries; their order gives their indices).
    pub actor_models: Vec<String>,
    /// Water over the terrain's wet cells (needs `terrain`).
    pub water: Option<WaterDesc>,
    /// A blockout drawn as blocks (D80; the editor's block view, usually without terrain).
    pub blockout: Option<crate::blockout::BlockoutMesh>,
    /// What the blocks are dressed with: the generated cliffs (D80).
    pub dressing: Option<crate::dressing::DressingDesc>,
    /// The ground details the map lays (D133).
    pub details: Option<crate::details::DetailsDesc>,
}

/// A world's GPU resources ([`WorldUploader::build`]), for [`Renderer::install_world`].
pub struct WorldUpload {
    shade: crate::shade::ShadeGpu,
    terrain: Option<TerrainGpu>,
    landscape: Option<crate::landscape::LandscapeGpu>,
    water: Option<WaterGpu>,
    motes: Option<crate::motes::MotesGpu>,
    dressing: Option<crate::dressing::DressingGpu>,
    details: Option<crate::details::DetailsGpu>,
    blockout: Option<crate::blockout::BlockoutGpu>,
    statics: StaticsGpu,
    actors: ActorsGpu,
    /// The model textures statics and actors share.
    textures: std::sync::Arc<crate::material::TextureTable>,
    /// Buffers and textures other than the model textures.
    bytes: u64,
    map_lights: Vec<MapLight>,
    /// The ground the light bake lights (D186), and whether the world carries an imported
    /// bake (a landscape's lightmaps or volume) that lights it instead.
    bake_source: Option<std::sync::Arc<crate::bake::GroundSource>>,
    imported_bake: bool,
    /// What its bake depends on ([`crate::bake::bake_key`]).
    bake_key: u64,
}

/// Builds worlds' GPU resources on any thread (see [`Renderer::uploader`]).
#[derive(Clone)]
pub struct WorldUploader {
    device: wgpu::Device,
    queue: wgpu::Queue,
    features: crate::device::GpuFeatures,
    frame_layout: wgpu::BindGroupLayout,
    kept: crate::kept::Kept,
    effects: EffectsLoader,
}

/// Loads effects' textures and compiles their graph programs on any thread (see
/// [`Renderer::effects_loader`]); the renderer takes them when it next loads effects.
#[derive(Clone)]
pub struct EffectsLoader {
    textures: crate::effects::EffectTextureLoader,
    programs: crate::graph_fx::ProgramCompiler,
}

impl EffectsLoader {
    /// Uploads the textures of `names` (by position) that `wanted` marks and compiles the
    /// graph programs `programs` (their WGSL), so a match starts with its effects ready.
    pub fn load(
        &self,
        pack: &canopy_assets::Pack,
        names: &[String],
        wanted: &[bool],
        programs: &[&str],
    ) {
        let _span = tracing::info_span!("effects_load").entered();
        std::thread::scope(|scope| {
            scope.spawn(|| self.programs.compile(programs));
            self.textures.load(pack, names, Some(wanted));
        });
    }
}

impl WorldUploader {
    /// Loads a match's effects with the world (see [`EffectsLoader::load`]).
    pub fn load_effects(
        &self,
        pack: &canopy_assets::Pack,
        names: &[String],
        wanted: &[bool],
        programs: &[&str],
    ) {
        self.effects.load(pack, names, wanted, programs);
    }

    /// Uploads `world` (seen in `environment`): the terrain with its water and weather
    /// motes, the dressing, the scenery and the live models, each on a thread of its own.
    pub fn build(
        &self,
        pack: &canopy_assets::Pack,
        world: &World,
        environment: &Environment,
    ) -> Result<WorldUpload> {
        let _span = tracing::info_span!("world_upload").entered();
        let (device, queue, features, layout) =
            (&self.device, &self.queue, self.features, &self.frame_layout);
        // The world's model textures, one resident copy each for statics and live models.
        let textures = std::sync::Arc::new(crate::material::TextureTable::default());
        let mut shade = match &world.terrain {
            Some(desc) => crate::shade::ShadeGpu::new(
                device,
                queue,
                desc.origin,
                desc.vertices(),
                desc.shade.as_deref(),
                desc.abyss.as_ref(),
            ),
            None => crate::shade::ShadeGpu::none(device, queue),
        };
        if let Some(l) = world.landscape.as_ref() {
            shade.set_volume(
                device,
                l.volume.as_ref().map(|(f, b)| (f, &b[..])),
                l.fog.as_ref().map(|(f, m)| (f, &m[..])),
            );
        }
        type Ground = (
            Option<TerrainGpu>,
            Option<WaterGpu>,
            Option<crate::motes::MotesGpu>,
        );
        // The ground's material picture: the landscape draws it, or a block terrain whose rock
        // takes the ground; the scenery's rock reads it.
        let ground_picture = match (&world.landscape, &world.terrain) {
            (None, Some(t)) => {
                crate::landscape::GroundPicture::for_terrain(device, t.picture.then_some(t.span))
            }
            (landscape, _) => crate::landscape::GroundPicture::new(device, landscape.as_ref()),
        };
        let (ground, dressing, statics, actors) = std::thread::scope(|scope| {
            let ground = scope.spawn(|| -> Result<Ground> {
                let Some(desc) = &world.terrain else {
                    return Ok((None, None, None));
                };
                let picture = world.landscape.is_none().then_some(&ground_picture);
                let terrain =
                    TerrainGpu::new(device, queue, features, pack, desc, layout, picture)?;
                let water = match &world.water {
                    Some(water) => {
                        WaterGpu::new(device, queue, features, pack, desc, water, layout)?
                    }
                    None => None,
                };
                let motes = environment
                    .motes
                    .as_ref()
                    .map(|motes| crate::motes::MotesGpu::new(device, motes, layout));
                Ok((Some(terrain), water, motes))
            });
            let dressing = scope.spawn(|| {
                world
                    .dressing
                    .as_ref()
                    .map(|desc| {
                        crate::dressing::DressingGpu::new(
                            device, queue, features, pack, desc, layout,
                        )
                    })
                    .transpose()
            });
            let statics = scope.spawn(|| {
                StaticsGpu::new(
                    device,
                    queue,
                    features,
                    pack,
                    &world.statics,
                    &world.glows,
                    layout,
                    &self.kept,
                    textures.clone(),
                    world.landscape.as_ref().and_then(|l| l.meshes.as_ref()),
                    &ground_picture,
                )
            });
            let mut actors = ActorsGpu::new(
                device,
                queue,
                features,
                layout,
                world.glows.clone(),
                &self.kept,
                textures.clone(),
            );
            actors.sync_models(device, queue, pack, &world.actor_models);
            let join = |name| move |_| anyhow::anyhow!("uploading the {name} panicked");
            (
                ground.join().map_err(join("ground")),
                dressing.join().map_err(join("dressing")),
                statics.join().map_err(join("scenery")),
                actors,
            )
        });
        let (terrain, water, motes) = ground??;
        let dressing = dressing??;
        let statics = statics??;
        let details = match &world.details {
            Some(desc) => crate::details::DetailsGpu::new(
                device, queue, features, pack, desc, layout, &self.kept,
            )?,
            None => None,
        };
        let blockout = world
            .blockout
            .as_ref()
            .and_then(|mesh| crate::blockout::BlockoutGpu::new(device, mesh, layout, &self.kept));
        let landscape = match &world.landscape {
            Some(desc) => Some(crate::landscape::LandscapeGpu::new(
                device,
                queue,
                features,
                pack,
                desc,
                layout,
                ground_picture,
            )?),
            None => None,
        };
        let bytes = terrain.as_ref().map_or(0, |t| t.bytes)
            + landscape.as_ref().map_or(0, |l| l.bytes)
            + water.as_ref().map_or(0, |w| w.bytes)
            + motes.as_ref().map_or(0, |m| m.bytes)
            + dressing.as_ref().map_or(0, |d| d.bytes)
            + details.as_ref().map_or(0, |d| d.bytes)
            + blockout.as_ref().map_or(0, |b| b.bytes)
            + statics.bytes
            + actors.bytes;
        tracing::info!(
            textures = textures.len(),
            texture_mib = textures.bytes() as f64 / f64::from(1 << 20),
            "world model textures resident"
        );
        // The ground the light bake lights: the landscape where there is one (the terrain is
        // not drawn then), else the terrain, as it stands (its walls' tops are ground too).
        let bake_source = match (&world.landscape, &world.terrain) {
            (Some(l), _) => Some(crate::bake::GroundSource::Landscape {
                origin: l.origin,
                spacing: l.spacing,
                size: l.size,
                heights: l.heights.clone(),
            }),
            (None, Some(t)) => Some(crate::bake::GroundSource::Terrain {
                origin: t.origin,
                span: t.span,
                heights: t.lit.clone().unwrap_or_else(|| t.heights.clone()),
            }),
            (None, None) => None,
        };
        let imported_bake = world
            .landscape
            .as_ref()
            .is_some_and(|l| l.lightmap.is_some() || l.volume.is_some());
        Ok(WorldUpload {
            shade,
            terrain,
            landscape,
            water,
            motes,
            dressing,
            details,
            blockout,
            statics,
            actors,
            textures,
            bytes,
            map_lights: world.point_lights.clone(),
            bake_key: if bake_source.is_some() {
                crate::bake::bake_key(world, environment.lighting.shadow_ceiling)
            } else {
                0
            },
            bake_source: bake_source.map(std::sync::Arc::new),
            imported_bake,
        })
    }
}

/// Measurements of one frame.
#[derive(Debug, Clone, Default)]
pub struct FrameReport {
    /// Frame-graph pass names, in order.
    pub passes: Vec<&'static str>,
    /// CPU time recording each pass, ms.
    pub cpu_ms: Vec<f32>,
    /// GPU time of each pass from the latest measured frame, ms.
    /// Pass timestamps attribute work to neighbouring passes on Apple GPUs (D34): use
    /// these for relative hints only, and [`FrameReport::gpu_frame_ms`] for budgets.
    pub gpu_ms: Option<Vec<f32>>,
    /// The GPU time of a sampled frame ([`Renderer::sample_gpu_time`]), ms, on the frame
    /// its result arrives: with timestamp queries from the start of the frame's first
    /// pass to the end of its last, a few frames late and never waited for; without them
    /// from submit to idle on the sampled frame itself (the queue drained first, then the
    /// frame waited for: one stall).
    pub gpu_frame_ms: Option<f32>,
    /// CPU time of the whole `render` call, ms.
    pub cpu_total_ms: f32,
    pub draws: u32,
    pub terrain_triangles: u64,
    pub terrain_chunks: u32,
    /// Building foundations drawn (D44).
    pub foundations: u32,
    /// Patches of grass in view (D127, 8 × 8 cells each).
    pub grass_patches: u32,
    /// Live models of the frame.
    pub actors: crate::actors::ActorStats,
    /// Effects of the frame.
    pub effects: crate::effects::EffectStats,
    /// Point lights of the frame, and the scenery's among them (D118).
    pub point_lights: u32,
    pub scenery_lights: u32,
    pub water: WaterStats,
    /// Triangles submitted, by kind (statics only when read back by a benchmark).
    pub triangles: Triangles,
    /// Submit-to-idle time of each pass recorded alone ([`Renderer::isolate_passes`]),
    /// ms; empty otherwise.
    pub isolated_ms: Vec<f32>,
}

impl FrameReport {
    /// Empties the report for a new frame, keeping its lists' room.
    fn reset(&mut self) {
        let mut passes = std::mem::take(&mut self.passes);
        let mut cpu_ms = std::mem::take(&mut self.cpu_ms);
        let mut isolated_ms = std::mem::take(&mut self.isolated_ms);
        let gpu_ms = self.gpu_ms.take();
        passes.clear();
        cpu_ms.clear();
        isolated_ms.clear();
        *self = Self {
            passes,
            cpu_ms,
            isolated_ms,
            gpu_ms,
            ..Self::default()
        };
    }
}

/// Triangles a frame submits. Statics are culled on the GPU, so their counts are known
/// only when a benchmark reads the indirect arguments back.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize)]
pub struct Triangles {
    pub terrain: u64,
    pub statics: u64,
    pub actors: u64,
    pub water: u64,
    /// The map's cliffs, rocks and stones (dressing).
    pub dressing: u64,
    /// Particles and ribbons (two per quad).
    pub effects: u64,
    /// Everything drawn into the sun's shadow map.
    pub shadow: u64,
}

impl Triangles {
    /// Triangles of the camera view (the forward pass).
    pub fn forward(&self) -> u64 {
        self.terrain + self.statics + self.actors + self.water + self.dressing + self.effects
    }
}

/// The square depth maps the sun's shadow renders into and the lit passes sample: a layer a
/// cascade (one without cascades). The view of all layers, and each layer's own.
fn shadow_map(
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
fn shadow_resolution(environment: &Environment, quality: &Quality) -> u32 {
    let own = environment.lighting.cascades.resolution.clamp(256, 4096);
    if quality.shadow_cap > 0 {
        own.min(quality.shadow_cap.max(256))
    } else {
        own
    }
}

/// What the frame bind groups hold besides the per-frame buffers.
struct FrameBindings {
    shadow_sampler: wgpu::Sampler,
    repeat_sampler: wgpu::Sampler,
    clamp_sampler: wgpu::Sampler,
    dummy_shadow: wgpu::TextureView,
    cutaway_view: wgpu::TextureView,
    shade: crate::shade::ShadeGpu,
}

impl FrameBindings {
    #[allow(clippy::too_many_arguments)]
    fn group(
        &self,
        device: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
        label: &str,
        buffer: &wgpu::Buffer,
        lights: &wgpu::Buffer,
        shadow: &wgpu::TextureView,
        fog: &wgpu::TextureView,
    ) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some(label),
            layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(shadow),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&self.shadow_sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::Sampler(&self.repeat_sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: lights.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 6,
                    resource: wgpu::BindingResource::TextureView(fog),
                },
                wgpu::BindGroupEntry {
                    binding: 7,
                    resource: wgpu::BindingResource::Sampler(&self.clamp_sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 8,
                    resource: wgpu::BindingResource::TextureView(&self.cutaway_view),
                },
                wgpu::BindGroupEntry {
                    binding: 9,
                    resource: wgpu::BindingResource::TextureView(&self.shade.view),
                },
                wgpu::BindGroupEntry {
                    binding: 10,
                    resource: wgpu::BindingResource::TextureView(&self.shade.abyss_view),
                },
                wgpu::BindGroupEntry {
                    binding: 13,
                    resource: self.shade.volume_buffer.as_entire_binding(),
                },
            ],
        })
    }
}

pub struct Renderer {
    graph: FrameGraph,
    frame_layout: wgpu::BindGroupLayout,
    frame_buffer: wgpu::Buffer,
    shadow_frame_buffer: wgpu::Buffer,
    /// The far cascade's frame (Unreal's cascades).
    shadow_far_frame_buffer: wgpu::Buffer,
    shadow_far_frame_group: wgpu::BindGroup,
    frame_group: wgpu::BindGroup,
    shadow_frame_group: wgpu::BindGroup,
    light_buffer: wgpu::Buffer,
    point_lights: u32,
    /// The world's lights: those in view lead each frame's, the marks' and effects' follow.
    map_lights: Vec<MapLight>,
    /// Scratch of the scenery lights' selection, and how many it kept.
    light_scratch: Vec<(f32, u32)>,
    scenery_lights_shown: u32,
    /// The lights in the light buffer (once written), and the list the next frame's are
    /// gathered in.
    uploaded_lights: Option<Vec<PointLight>>,
    gathered_lights: Vec<PointLight>,
    lights_dirty: bool,
    effects: EffectsGpu,
    effect_frame: EffectFrame,
    /// Whether `effect_frame` has been rendered: effect graph steps and clears of a frame
    /// that was replaced before it was rendered carry over, so no step is lost (D113).
    effect_frame_rendered: bool,
    fog: FogGpu,
    /// The scenery cutaway's mask, its texture and this frame's units.
    cutaway: crate::cutaway::CutawayMask,
    cutaway_texture: wgpu::Texture,
    cutaway_subjects: Vec<crate::cutaway::CutawaySubject>,
    bindings: FrameBindings,
    world_ui: WorldUiGpu,
    world_ui_frame: WorldUiFrame,
    minimap: Option<MinimapGpu>,
    minimap_frame: MinimapFrame,
    portrait: Option<(PortraitGpu, wgpu::BindGroup)>,
    portrait_subject: Option<PortraitSubject>,
    /// Rendering the minimap's background: no fog, vignette or shadows.
    baking: bool,
    shadow_view: wgpu::TextureView,
    /// The shadow map's layers, each to render into.
    shadow_layers: Vec<wgpu::TextureView>,
    shadow_resolution: u32,
    targets: Targets,
    post: PostStack,
    output_format: wgpu::TextureFormat,
    output_size: [u32; 2],
    quality: Quality,
    environment: Environment,
    terrain: Option<TerrainGpu>,
    landscape: Option<crate::landscape::LandscapeGpu>,
    /// The square of ground the landscape's material picture was last drawn for.
    ground_picture: [[f32; 4]; 2],
    /// Unreal's screen-space ambient occlusion at the scene's size, while the lighting asks
    /// for it ([`crate::occlusion`]).
    occlusion: Option<crate::occlusion::OcclusionGpu>,
    statics: Option<StaticsGpu>,
    actors: Option<ActorsGpu>,
    /// The world's model textures (statics' and actors').
    model_textures: Option<std::sync::Arc<crate::material::TextureTable>>,
    water: Option<WaterGpu>,
    motes: Option<crate::motes::MotesGpu>,
    blockout: Option<crate::blockout::BlockoutGpu>,
    dressing: Option<crate::dressing::DressingGpu>,
    details: Option<crate::details::DetailsGpu>,
    ui: Option<crate::ui::UiLayer>,
    timer: Option<GpuTimer>,
    /// The staging belt the frame's buffer writes go through ([`crate::upload`]).
    belt: Option<wgpu::util::StagingBelt>,
    /// A frame's encoders, recorded in order and finished together ([`crate::encode`]),
    /// and room for their command buffers, kept between frames.
    finisher: crate::encode::Finisher,
    command_buffers: Vec<wgpu::CommandBuffer>,
    /// The device has timestamp queries: sampled frames are measured with them, and
    /// every frame while passes are timed ([`Self::set_pass_timing`]).
    timestamps: bool,
    pass_timing: bool,
    /// Submit every pass alone and wait for it (benchmarks: per-pass submit-to-idle
    /// times where Apple GPUs' timestamps attribute work to neighbouring passes).
    pub isolate_passes: bool,
    /// Measure the next frame's GPU time ([`FrameReport::gpu_frame_ms`]); cleared by
    /// `render`. Without timestamp queries the frame stalls the CPU until the GPU is
    /// done, so sample rarely (the game: once per stats interval).
    pub sample_gpu_time: bool,
    /// Shadows on (a setting).
    pub shadows: bool,
    /// Shader switches of terms a capture measures without ([`crate::audit`]); 0 in play.
    pub without: u32,
    /// Bytes of GPU memory the world uses.
    pub world_bytes: u64,
    /// The light bake (D186): the installed world's ground, whether its bake is still to
    /// be made, and whether ours lights the world (in place of an imported one).
    bake_source: Option<std::sync::Arc<crate::bake::GroundSource>>,
    bake_key: u64,
    bake_pending: bool,
    own_bake: bool,
    /// The sun the installed bake was made under (its bounce follows the sun), and when a
    /// sun that changed has rested long enough to bake again.
    baked_sun: Option<[Vec3; 2]>,
    bake_after: Option<Instant>,
    /// Bake a world that needs one before its first frame ([`Self::bake_light`]); callers
    /// that keep bakes (the game's cache) install theirs first with [`Self::set_light_bake`].
    pub auto_bake: bool,
    /// The editor's bakes: a world made again after an edit shows at once with the light
    /// it had (or the light kept for its key), and its own bake follows a moment after the
    /// last edit, a batch of directions a frame, so no frame waits for the whole of it.
    pub sliced_bake: bool,
    /// The bake under way over frames ([`Self::sliced_bake`]).
    bake_job: Option<BakeJob>,
    /// The latest bakes by their key ([`Self::light_bake_key`], [`Self::sliced_bake`]).
    bakes: Vec<(u64, std::sync::Arc<crate::bake::LightBake>)>,
}

/// A light bake spread over frames: its plan, its GPU half, the frames its directions are
/// drawn with, how many batches it has and how far it is.
struct BakeJob {
    plan: crate::bake::Plan,
    baker: crate::bake::BakeGpu,
    frames: Vec<(wgpu::Buffer, wgpu::BindGroup)>,
    picture: bool,
    batches: usize,
    next: usize,
    bounced: bool,
}

/// How many bakes the editor keeps by their key (each a few megabytes).
const KEPT_BAKES: usize = 3;

/// How long an edited world keeps the light it had before its own bake starts: the edits
/// of a stroke or a quick series bake once, after the last.
const EDIT_REST: std::time::Duration = std::time::Duration::from_millis(350);

/// How long a changed sun rests before our bake follows it (D186).
const SUN_REST: std::time::Duration = std::time::Duration::from_millis(400);

/// The passes a frame's encoders begin with after the first ([`crate::encode`]).
const FRAME_SPLITS: [&str; 4] = [
    passes::SHADOW,
    passes::FORWARD,
    passes::EFFECTS,
    passes::POST,
];

impl Renderer {
    /// A renderer drawing into `output_format` at `size`.
    pub fn new(
        gpu: &Gpu,
        output_format: wgpu::TextureFormat,
        size: [u32; 2],
        environment: Environment,
    ) -> Self {
        let device = &gpu.device;
        let queue = &gpu.queue;
        let quality = Quality::default();
        let graph = graph::world_frame(crate::post::features(&environment.bloom, &quality));
        let frame_layout = frame::layout(device);
        let uniform = |label| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: std::mem::size_of::<FrameUniform>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let frame_buffer = uniform("frame");
        let shadow_frame_buffer = uniform("shadow frame");
        let shadow_far_frame_buffer = uniform("far shadow frame");
        let light_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("point lights"),
            size: frame::LIGHTS_BYTES as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let shadow_resolution = shadow_resolution(&environment, &Quality::default());
        let (shadow_view, shadow_layers) = shadow_map(device, "sun shadow", shadow_resolution, 2);
        let dummy_shadow = shadow_map(device, "no shadow", 1, 1).0;
        let shadow_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("shadow"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            compare: Some(wgpu::CompareFunction::LessEqual),
            ..Default::default()
        });
        let repeat_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("repeat"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let clamp_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("clamp"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let fog = FogGpu::new(device, queue);
        let cutaway_texture = crate::cutaway::texture(device);
        let bindings = FrameBindings {
            shadow_sampler,
            repeat_sampler,
            clamp_sampler,
            dummy_shadow,
            cutaway_view: cutaway_texture.create_view(&Default::default()),
            shade: crate::shade::ShadeGpu::none(device, queue),
        };
        let frame_group = bindings.group(
            device,
            &frame_layout,
            "frame",
            &frame_buffer,
            &light_buffer,
            &shadow_view,
            &fog.view,
        );
        let shadow_frame_group = bindings.group(
            device,
            &frame_layout,
            "shadow frame",
            &shadow_frame_buffer,
            &light_buffer,
            &bindings.dummy_shadow,
            &fog.view,
        );
        let shadow_far_frame_group = bindings.group(
            device,
            &frame_layout,
            "far shadow frame",
            &shadow_far_frame_buffer,
            &light_buffer,
            &bindings.dummy_shadow,
            &fog.view,
        );
        let targets = Targets::new(device, quality.scene_size(size));
        let post = PostStack::new(
            device,
            queue,
            output_format,
            &frame_layout,
            &targets,
            &environment.grade,
        );
        let mut effects = EffectsGpu::new(device, queue, gpu.features, &frame_layout);
        effects.bind_depth(
            device,
            &targets.linear,
            &targets.linear_copy,
            &targets.scene_copy,
        );
        let world_ui = WorldUiGpu::new(device, queue, &frame_layout);
        let mut renderer = Self {
            graph,
            frame_layout,
            frame_buffer,
            shadow_frame_buffer,
            shadow_far_frame_buffer,
            shadow_far_frame_group,
            frame_group,
            shadow_frame_group,
            light_buffer,
            point_lights: 0,
            map_lights: Vec::new(),
            light_scratch: Vec::new(),
            scenery_lights_shown: 0,
            uploaded_lights: None,
            gathered_lights: Vec::new(),
            lights_dirty: false,
            effects,
            effect_frame: EffectFrame::default(),
            effect_frame_rendered: true,
            fog,
            cutaway: Default::default(),
            cutaway_texture,
            cutaway_subjects: Vec::new(),
            bindings,
            world_ui,
            world_ui_frame: WorldUiFrame::default(),
            minimap: None,
            minimap_frame: MinimapFrame::default(),
            portrait: None,
            portrait_subject: None,
            baking: false,
            shadow_view,
            shadow_layers,
            shadow_resolution,
            targets,
            post,
            output_format,
            output_size: size,
            quality,
            environment,
            terrain: None,
            landscape: None,
            ground_picture: [[0.0; 4]; 2],
            occlusion: None,
            statics: None,
            actors: None,
            model_textures: None,
            water: None,
            motes: None,
            blockout: None,
            dressing: None,
            details: None,
            ui: None,
            timer: None,
            belt: None,
            finisher: Default::default(),
            command_buffers: Vec::new(),
            timestamps: gpu.features.timestamps,
            pass_timing: false,
            isolate_passes: false,
            sample_gpu_time: false,
            shadows: true,
            without: 0,
            world_bytes: 0,
            bake_source: None,
            bake_key: 0,
            bake_pending: false,
            own_bake: false,
            baked_sun: None,
            bake_after: None,
            auto_bake: true,
            sliced_bake: false,
            bake_job: None,
            bakes: Vec::new(),
        };
        renderer.rebuild(gpu);
        renderer
    }

    /// Rebuilds the frame graph and the post targets for the current world, biome and
    /// quality.
    fn rebuild(&mut self, gpu: &Gpu) {
        let mut features = crate::post::features(&self.environment.bloom, &self.quality);
        features.minimap = self.minimap.is_some() && !self.baking;
        features.portrait = self.portrait.is_some() && !self.baking;
        self.graph = graph::world_frame(features);
        self.timer = self
            .timestamps
            .then(|| GpuTimer::new(&gpu.device, &gpu.queue, self.graph.passes().len()));
        // The finishing passes: at the scene's size, then up to the output's.
        self.post
            .set_finish(self.environment.lighting.finish.is_some() && !self.baking);
        self.post
            .configure(&gpu.device, &self.targets, features, self.output_size);
    }

    /// Times every pass with timestamp queries (`FrameReport::gpu_ms`, a few frames
    /// late) while on: tools and the debug overlay. Off by default, so a frame that is not
    /// sampled records no queries and resolves nothing, and no frame opens a pass that
    /// has nothing to draw.
    pub fn set_pass_timing(&mut self, _gpu: &Gpu, on: bool) {
        self.pass_timing = on;
    }

    pub fn quality(&self) -> Quality {
        self.quality
    }

    /// Changes the quality settings: render scale, levels of detail and post effects.
    pub fn set_quality(&mut self, gpu: &Gpu, quality: Quality) {
        self.quality = quality;
        let scene = quality.scene_size(self.output_size);
        if scene != self.targets.size {
            self.targets = Targets::new(&gpu.device, scene);
            self.bind_water_behind(&gpu.device);
            self.effects.bind_depth(
                &gpu.device,
                &self.targets.linear,
                &self.targets.linear_copy,
                &self.targets.scene_copy,
            );
        }
        self.fit_shadow_map(gpu);
        self.rebuild(gpu);
    }

    /// Remakes the shadow map when the environment asks for another size.
    fn fit_shadow_map(&mut self, gpu: &Gpu) {
        let resolution = shadow_resolution(&self.environment, &self.quality);
        if resolution != self.shadow_resolution {
            self.shadow_resolution = resolution;
            (self.shadow_view, self.shadow_layers) =
                shadow_map(&gpu.device, "sun shadow", resolution, 2);
            self.frame_group = self.bindings.group(
                &gpu.device,
                &self.frame_layout,
                "frame",
                &self.frame_buffer,
                &self.light_buffer,
                &self.shadow_view,
                &self.fog.view,
            );
        }
    }

    /// The game UI pass, created on first use for this renderer's output format.
    pub fn ui_mut(&mut self, gpu: &Gpu) -> &mut crate::ui::UiLayer {
        let format = self.output_format;
        self.ui
            .get_or_insert_with(|| crate::ui::UiLayer::new(gpu, format))
    }

    /// Replaces the lighting environment.
    pub fn set_environment(&mut self, gpu: &Gpu, environment: Environment) {
        self.post
            .set_grade(&gpu.device, &gpu.queue, &environment.grade);
        self.environment = environment;
        // Our bake's bounce follows the sun: a moved or changed sun bakes again once it has
        // rested a moment (an atmosphere's sun dragged in the editor bakes once, at the end).
        let l = &self.environment.lighting;
        if self.own_bake && self.baked_sun != Some([l.sun_direction, l.sun]) {
            self.bake_pending = true;
            self.bake_after = Some(Instant::now() + SUN_REST);
        }
        self.fit_shadow_map(gpu);
        self.rebuild(gpu);
    }

    pub fn environment(&self) -> &Environment {
        &self.environment
    }

    /// What the forward pass draws after the water: blended models, the world UI on the
    /// ground and the weather.
    fn draw_after_water<'a>(&'a self, rp: &mut wgpu::RenderPass<'a>) -> u32 {
        let mut draws = 0;
        if let Some(statics) = &self.statics {
            draws += statics.draw_transparent(rp, &self.frame_group);
        }
        if let Some(actors) = &self.actors {
            draws += actors.draw_transparent(rp, &self.frame_group);
        }
        draws += self.world_ui.draw_ground(rp, &self.frame_group);
        if let Some(motes) = &self.motes {
            draws += motes.draw_weather(rp, &self.frame_group);
        }
        draws
    }

    /// Hands the water, and the drops (D227), the scene and depth copies they read.
    fn bind_water_behind(&mut self, device: &wgpu::Device) {
        if let Some(water) = &mut self.water {
            water.set_behind(device, &self.targets.scene_copy, &self.targets.linear_copy);
        }
        if let Some(statics) = &mut self.statics {
            statics.set_behind(device, &self.targets.scene_copy, &self.targets.linear_copy);
        }
    }

    /// Uploads a world, replacing the previous one.
    pub fn load_world(
        &mut self,
        gpu: &Gpu,
        pack: &canopy_assets::Pack,
        world: &World,
    ) -> Result<()> {
        let _span = tracing::info_span!("load_world").entered();
        // The old world goes first, so the two are never in memory at once.
        self.drop_world();
        let upload = self.uploader(gpu).build(pack, world, &self.environment)?;
        self.install_world(gpu, upload);
        Ok(())
    }

    /// What builds a world's GPU resources on another thread ([`WorldUploader::build`]),
    /// for [`Renderer::install_world`]: a match uploads its world while the loading screen
    /// still shows.
    pub fn uploader(&self, gpu: &Gpu) -> WorldUploader {
        WorldUploader {
            device: gpu.device.clone(),
            queue: gpu.queue.clone(),
            features: gpu.features,
            frame_layout: self.frame_layout.clone(),
            kept: gpu.kept.clone(),
            effects: self.effects_loader(gpu),
        }
    }

    fn drop_world(&mut self) {
        self.terrain = None;
        self.landscape = None;
        self.ground_picture = [[0.0; 4]; 2];
        self.statics = None;
        self.water = None;
        self.motes = None;
        self.blockout = None;
        self.dressing = None;
        self.details = None;
        self.actors = None;
        self.model_textures = None;
        self.bake_source = None;
        self.bake_pending = false;
        self.own_bake = false;
        self.baked_sun = None;
        self.bake_after = None;
        self.bake_job = None;
    }

    /// Shows a world built by [`WorldUploader::build`], replacing the previous one; the
    /// renderer's environment should be the one it was built with.
    pub fn install_world(&mut self, gpu: &Gpu, upload: WorldUpload) {
        let _span = tracing::info_span!("install_world").entered();
        // The editor's world made again: the light the last one had, while its own follows.
        let last_bake = self
            .bakes
            .last()
            .map(|(_, b)| b.clone())
            .filter(|_| self.sliced_bake);
        self.drop_world();
        self.bindings.shade = upload.shade;
        self.rebind_frame(gpu);
        self.terrain = upload.terrain;
        self.landscape = upload.landscape;
        self.water = upload.water;
        self.motes = upload.motes;
        self.dressing = upload.dressing;
        self.details = upload.details;
        self.blockout = upload.blockout;
        self.statics = Some(upload.statics);
        self.bind_water_behind(&gpu.device);
        self.actors = Some(upload.actors);
        self.model_textures = Some(upload.textures);
        self.world_bytes = upload.bytes;
        self.map_lights = upload.map_lights;
        self.lights_dirty = true;
        self.effect_frame.clear();
        // A world without an imported bake is baked before its first frame (D186).
        self.bake_pending = upload.bake_source.is_some() && !upload.imported_bake;
        self.bake_source = upload.bake_source;
        self.bake_key = upload.bake_key;
        // The editor: the bake kept for this world, else the light the last one had while
        // its own follows.
        if self.sliced_bake && self.bake_pending {
            let key = self.light_bake_key();
            let kept = self.bakes.iter().position(|(k, _)| Some(*k) == key);
            match (kept, last_bake) {
                (Some(i), _) => {
                    let entry = self.bakes.remove(i);
                    self.set_light_bake(gpu, &entry.1);
                    self.bakes.push(entry);
                }
                (None, Some(bake)) => {
                    self.bindings.shade.set_baked(&gpu.device, Some(&bake));
                    self.own_bake = true;
                    let l = &self.environment.lighting;
                    self.baked_sun = Some([l.sun_direction, l.sun]);
                    self.bake_after = Some(Instant::now() + EDIT_REST);
                    self.rebind_frame(gpu);
                }
                (None, None) => {}
            }
        }
        self.rebuild(gpu);
    }

    /// Whether the installed world still needs its light bake (D186).
    pub fn light_bake_pending(&self) -> bool {
        self.bake_pending
    }

    /// What the installed world's bake depends on ([`crate::bake::bake_key`]): a cache's key
    /// for it, with the sun it was made under (its bounce follows the sun). `None` without a
    /// ground to bake.
    pub fn light_bake_key(&self) -> Option<u64> {
        self.bake_source.as_ref()?;
        let l = &self.environment.lighting;
        let sun = [l.sun_direction.to_array(), l.sun.to_array()];
        let mut key = self.bake_key;
        for v in sun.iter().flatten() {
            key = (key ^ u64::from(v.to_bits())).wrapping_mul(0x0100_0000_01b3);
        }
        Some(key)
    }

    /// Lights the installed world with `bake` (one made for it, from a cache): its ground
    /// light and probe volume, in place of any imported bake.
    pub fn set_light_bake(&mut self, gpu: &Gpu, bake: &crate::bake::LightBake) {
        self.bindings.shade.set_baked(&gpu.device, Some(bake));
        self.own_bake = true;
        self.bake_after = None;
        self.bake_pending = false;
        self.baked_sun = Some([
            self.environment.lighting.sun_direction,
            self.environment.lighting.sun,
        ]);
        self.rebind_frame(gpu);
    }

    /// Bakes the installed world's light now (D186) and lights it with it, in place of any
    /// imported bake; the bake for a cache. `None` without a ground to bake.
    pub fn bake_light(&mut self, gpu: &Gpu) -> Option<crate::bake::LightBake> {
        let source = self.bake_source.clone()?;
        let started = Instant::now();
        let bake = match self.draw_bake(gpu, &source) {
            Ok(bake) => bake,
            Err(error) => {
                tracing::warn!(%error, "light bake failed");
                self.bake_pending = false;
                return None;
            }
        };
        tracing::info!(
            ms = started.elapsed().as_secs_f32() * 1000.0,
            ground = ?bake.ground.size,
            probes = ?bake.volume.size,
            "light baked"
        );
        self.set_light_bake(gpu, &bake);
        Some(bake)
    }

    /// The light bake's drawing (D186): the static scene's depth from every sky direction,
    /// a batch of maps at a time, each read by every ground texel and probe.
    fn draw_bake(
        &mut self,
        gpu: &Gpu,
        source: &crate::bake::GroundSource,
    ) -> Result<crate::bake::LightBake> {
        let _span = tracing::info_span!("light_bake").entered();
        let clock = Instant::now();
        let job = self.bake_begin(gpu, source);
        for index in 0..job.batches {
            self.bake_batch(gpu, &job, index, index == 0);
        }
        let encoded_ms = clock.elapsed().as_secs_f32() * 1000.0;
        // (the sky's part measured apart: the GPU's work waited for)
        let started = Instant::now();
        gpu.device.poll(wgpu::PollType::wait_indefinitely())?;
        let sky_ms = started.elapsed().as_secs_f32() * 1000.0;
        let started = Instant::now();
        self.bake_bounce(gpu, &job, false);
        gpu.device.poll(wgpu::PollType::wait_indefinitely())?;
        tracing::info!(
            plan_and_encode_ms = encoded_ms,
            sky_wait_ms = sky_ms,
            bounce_ms = started.elapsed().as_secs_f32() * 1000.0,
            "light bake parts"
        );
        let [ground, probes, ground_bounce, probe_bounce] =
            job.baker.read(&gpu.device, &gpu.queue)?;
        Ok(job
            .plan
            .finish(&ground, &probes, &ground_bounce, &probe_bounce))
    }

    /// A bake's plan, its GPU half and the frames its directions are drawn with.
    fn bake_begin(&mut self, gpu: &Gpu, source: &crate::bake::GroundSource) -> BakeJob {
        let device = &gpu.device;
        let lighting = &self.environment.lighting;
        let plan = crate::bake::Plan::new(source, lighting.sun_direction, lighting.sun);
        // the ground's albedo for the bounce: the terrain's own (a landscape takes a plain one)
        let picture = self.landscape.is_none() && self.terrain.is_some();
        let baker = crate::bake::BakeGpu::new(device, &gpu.queue, &plan, picture);
        let frames: Vec<(wgpu::Buffer, wgpu::BindGroup)> = baker
            .layers
            .iter()
            .map(|_| {
                let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("light bake frame"),
                    size: std::mem::size_of::<FrameUniform>() as u64,
                    usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                let group = self.bindings.group(
                    device,
                    &self.frame_layout,
                    "light bake frame",
                    &buffer,
                    &self.light_buffer,
                    &self.bindings.dummy_shadow,
                    &self.fog.view,
                );
                (buffer, group)
            })
            .collect();
        BakeJob {
            batches: plan.batches().count(),
            plan,
            baker,
            frames,
            picture,
            next: 0,
            bounced: false,
        }
    }

    /// The static scene made ready to be drawn whole for a bake: no culling; the ground at
    /// full detail, placed models at their coarsest level (measured on the study's Canyon:
    /// the sky seen differs by 0.0006 on average from their full detail, at a ninth of the
    /// drawing).
    fn bake_prepare(&mut self, gpu: &Gpu, plan: &crate::bake::Plan) {
        let queue = &gpu.queue;
        let all = crate::bake::ALL_PLANES;
        let casters = crate::bake::all_casters();
        let overhead = plan.overhead();
        if let Some(terrain) = &mut self.terrain {
            terrain.prepare_bake(queue);
        }
        if let Some(landscape) = &mut self.landscape {
            landscape.prepare(&all, Some(&casters));
        }
        if let Some(dressing) = &mut self.dressing {
            dressing.prepare(Some((&all, &casters)));
        }
        if let Some(statics) = &mut self.statics {
            statics.prepare(
                queue, overhead, overhead, &casters, None, false, plan.lo, 0.0, None,
            );
        }
    }

    /// The static scene's depth into `view` from the frame `group` holds.
    fn bake_draw(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        view: &wgpu::TextureView,
        group: &wgpu::BindGroup,
    ) {
        let ceiling = self.environment.lighting.shadow_ceiling;
        let mut rp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("light bake depth"),
            color_attachments: &[],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        if let Some(dressing) = &self.dressing {
            dressing.draw_shadow(&mut rp, group);
        }
        if let Some(landscape) = &self.landscape {
            landscape.draw_shadow(&mut rp, group);
        }
        if let Some(terrain) = self.terrain.as_ref().filter(|_| self.landscape.is_none()) {
            terrain.draw_shadow(&mut rp, group);
        }
        if let Some(statics) = &self.statics {
            statics.draw_shadow(&mut rp, group, ceiling, false);
        }
    }

    /// The placed models culled for a bake as prepared: all of them.
    fn bake_cull(&self, encoder: &mut wgpu::CommandEncoder) {
        if let Some(statics) = &self.statics {
            statics.clear(encoder);
            let mut compute = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("light bake cull"),
                timestamp_writes: None,
            });
            statics.cull(&mut compute);
        }
    }

    /// What a bake frame holds: a cascade's frame with the shadow ceiling.
    fn bake_frame(&self) -> FrameUniform {
        FrameUniform {
            shadow: [0.0, self.environment.lighting.shadow_ceiling, 0.0, 0.0],
            ..bytemuck::Zeroable::zeroed()
        }
    }

    /// Batch `index` of the bake's directions drawn and counted, submitted (not waited
    /// for). `prepare`: the scene is made ready for the bake first (the first batch; every
    /// batch of a bake spread over frames, as the frames between prepare it for their own
    /// views).
    fn bake_batch(&mut self, gpu: &Gpu, job: &BakeJob, index: usize, prepare: bool) {
        let _span = tracing::trace_span!("light_bake_batch").entered();
        let queue = &gpu.queue;
        if prepare {
            self.bake_prepare(gpu, &job.plan);
        }
        let first = index * crate::bake::BATCH;
        let count = crate::bake::BATCH.min(job.plan.directions.len() - first);
        let base = self.bake_frame();
        for (i, view) in job.plan.views[first..first + count].iter().enumerate() {
            queue.write_buffer(
                &job.frames[i].0,
                0,
                bytemuck::bytes_of(&base.for_shadow(*view)),
            );
        }
        job.baker.set_batch(queue, &job.plan, first, count);
        let mut encoder = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("light bake"),
            });
        if prepare {
            self.bake_cull(&mut encoder);
        }
        for (layer, (_, group)) in job.baker.layers.iter().zip(&job.frames).take(count) {
            self.bake_draw(&mut encoder, layer, group);
        }
        job.baker.read_maps(&mut encoder);
        queue.submit([encoder.finish()]);
    }

    /// The bake's bounce: the scene from straight above and along the sun, the ground's
    /// albedo; submitted (not waited for).
    fn bake_bounce(&mut self, gpu: &Gpu, job: &BakeJob, prepare: bool) {
        let _span = tracing::trace_span!("light_bake_bounce").entered();
        if prepare {
            self.bake_prepare(gpu, &job.plan);
        }
        let queue = &gpu.queue;
        let base = self.bake_frame();
        for (i, view) in [job.plan.zenith, job.plan.sun_view].iter().enumerate() {
            queue.write_buffer(
                &job.frames[i].0,
                0,
                bytemuck::bytes_of(&base.for_shadow(*view)),
            );
        }
        let mut encoder = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("light bake bounce"),
            });
        if prepare {
            self.bake_cull(&mut encoder);
        }
        self.bake_draw(&mut encoder, &job.baker.zenith, &job.frames[0].1);
        self.bake_draw(&mut encoder, &job.baker.sun, &job.frames[1].1);
        if job.picture
            && let Some(terrain) = &self.terrain
        {
            terrain.draw_albedo(&mut encoder, &job.baker.albedo);
        }
        job.baker.bounce(&mut encoder);
        queue.submit([encoder.finish()]);
    }

    /// One step of a bake spread over frames (the editor's, [`Self::sliced_bake`]): the
    /// plan, then a batch of directions a frame, the bounce, and the reading back, which
    /// lights the world with it. While it runs the world keeps the light it has.
    fn bake_slice(&mut self, gpu: &Gpu) {
        let _span = tracing::info_span!("light_bake_slice").entered();
        let Some(source) = self.bake_source.clone() else {
            self.bake_pending = false;
            return;
        };
        let Some(mut job) = self.bake_job.take() else {
            self.bake_job = Some(self.bake_begin(gpu, &source));
            return;
        };
        if job.next < job.batches {
            self.bake_batch(gpu, &job, job.next, true);
            job.next += 1;
            self.bake_job = Some(job);
            return;
        }
        if !job.bounced {
            self.bake_bounce(gpu, &job, true);
            job.bounced = true;
            self.bake_job = Some(job);
            return;
        }
        match job.baker.read(&gpu.device, &gpu.queue) {
            Ok([ground, probes, ground_bounce, probe_bounce]) => {
                let bake = job
                    .plan
                    .finish(&ground, &probes, &ground_bounce, &probe_bounce);
                self.set_light_bake(gpu, &bake);
                self.keep_bake(bake);
            }
            Err(error) => {
                tracing::warn!(%error, "light bake failed");
                self.bake_pending = false;
            }
        }
    }

    /// Keeps `bake` for the installed world's key ([`Self::sliced_bake`]): a world made
    /// again the same (an undo, a mode switched back) takes it at once.
    fn keep_bake(&mut self, bake: crate::bake::LightBake) {
        if !self.sliced_bake {
            return;
        }
        let Some(key) = self.light_bake_key() else {
            return;
        };
        self.bakes.retain(|(k, _)| *k != key);
        self.bakes.push((key, std::sync::Arc::new(bake)));
        if self.bakes.len() > KEPT_BAKES {
            self.bakes.remove(0);
        }
    }

    /// Forgets the bakes kept for worlds made again ([`Self::sliced_bake`]): another map
    /// follows.
    pub fn forget_bakes(&mut self) {
        self.bakes.clear();
    }

    /// Replaces the blockout alone, the rest of the world staying as loaded: the editor's
    /// block view while its blocks are edited (a whole [`Renderer::load_world`] costs
    /// tens of milliseconds a stroke on a large map).
    pub fn set_blockout(&mut self, gpu: &Gpu, mesh: Option<&crate::blockout::BlockoutMesh>) {
        let before = self.blockout.as_ref().map_or(0, |b| b.bytes);
        // The pipeline stays; the buffers too when the mesh fits them.
        let kept = match (&mut self.blockout, mesh) {
            (Some(blockout), Some(mesh)) => blockout.replace(&gpu.device, &gpu.queue, mesh),
            _ => false,
        };
        if !kept {
            self.blockout = mesh.and_then(|mesh| {
                crate::blockout::BlockoutGpu::new(&gpu.device, mesh, &self.frame_layout, &gpu.kept)
            });
        }
        let after = self.blockout.as_ref().map_or(0, |b| b.bytes);
        self.world_bytes = self.world_bytes - before.min(self.world_bytes) + after;
    }

    /// Replaces the ground details alone, the rest of the world staying as loaded: the
    /// editor's detail brush lays them again every step of a stroke. The textures of the
    /// sets still in use stay.
    pub fn set_details(
        &mut self,
        gpu: &Gpu,
        pack: &canopy_assets::Pack,
        desc: Option<&crate::details::DetailsDesc>,
    ) -> Result<()> {
        let before = self.details.as_ref().map_or(0, |d| d.bytes);
        match (&mut self.details, desc.filter(|d| !d.is_empty())) {
            (Some(details), Some(desc)) => {
                details.replace(&gpu.device, &gpu.queue, gpu.features, pack, desc)?
            }
            (_, None) => self.details = None,
            (None, Some(desc)) => {
                self.details = crate::details::DetailsGpu::new(
                    &gpu.device,
                    &gpu.queue,
                    gpu.features,
                    pack,
                    desc,
                    &self.frame_layout,
                    &gpu.kept,
                )?
            }
        }
        let after = self.details.as_ref().map_or(0, |d| d.bytes);
        self.world_bytes = self.world_bytes - before.min(self.world_bytes) + after;
        Ok(())
    }

    /// Loads the textures effect draws refer to by position (pack entry names).
    pub fn load_effect_textures(
        &mut self,
        gpu: &Gpu,
        pack: &canopy_assets::Pack,
        names: &[String],
    ) {
        let _ = gpu;
        let before = self.effects.bytes;
        self.effects.load_textures(pack, names);
        self.world_bytes = self.world_bytes + self.effects.bytes - before.min(self.effects.bytes);
    }

    /// Loads the effect textures of `names` (by position) that `wanted` marks and are not
    /// loaded yet, taking those an [`EffectsLoader`] loaded; the others draw white until
    /// they are loaded.
    pub fn load_effect_textures_of(
        &mut self,
        pack: &canopy_assets::Pack,
        names: &[String],
        wanted: &[bool],
    ) {
        let before = self.effects.bytes;
        self.effects.load_textures_of(pack, names, wanted);
        self.world_bytes = self.world_bytes + self.effects.bytes - before.min(self.effects.bytes);
    }

    /// Compiles the effect graph layers steps refer to by position (D113).
    /// The effect graph programs; each compiles the first time an effect runs it.
    pub fn load_effect_programs(&mut self, wgsl: &[&str]) {
        self.effects.graphs.set_programs(wgsl);
    }

    /// Compiles effect graph programs `programs` now, in parallel, so their effects'
    /// first runs do not stall (a match's spells, at load).
    pub fn prewarm_effect_programs(&mut self, gpu: &Gpu, programs: &[u32]) {
        self.effects.graphs.prewarm(&gpu.device, programs);
    }

    /// What loads effects' textures and compiles their programs on another thread (a
    /// match's loader, [`WorldUploader::load_effects`]).
    pub fn effects_loader(&self, gpu: &Gpu) -> EffectsLoader {
        EffectsLoader {
            textures: self.effects.texture_loader(),
            programs: self.effects.graphs.compiler(&gpu.device),
        }
    }

    /// Loads the effects' curve blocks (see [`EffectsGpu::load_curves`]).
    pub fn load_effect_curves(&mut self, gpu: &Gpu, curves: &[[f32; 4]]) {
        self.effects.load_curves(&gpu.device, &gpu.queue, curves);
    }

    /// Steps the effect graphs of the effects set since the last frame without drawing one.
    /// A capture that simulates many ticks between its pictures sets each tick's effects
    /// and steps them, as the window's frames would: steps left to wait for a frame are
    /// clipped to one frame's budget and lost.
    pub fn simulate_effects(&mut self, gpu: &Gpu) {
        let graph = &mut self.effect_frame.graph;
        if graph.steps.is_empty() && graph.clear_pool.is_empty() && graph.clear_parts.is_empty() {
            return;
        }
        self.effects
            .graphs
            .simulate_now(&gpu.device, &gpu.queue, graph);
        graph.steps.clear();
        graph.clear_pool.clear();
        graph.clear_parts.clear();
        self.effect_frame_rendered = true;
    }

    /// The effects of the next frame (particles, decals, ribbons, lights). Effect meshes
    /// are live models with a tint ([`Renderer::set_actors`]).
    pub fn set_effects(&mut self, frame: &mut EffectFrame) {
        if !frame.lights.is_empty() || !self.effect_frame.lights.is_empty() {
            self.lights_dirty = true;
        }
        if !self.effect_frame_rendered {
            let old = &mut self.effect_frame.graph;
            let new = &mut frame.graph;
            old.clear_pool.append(&mut new.clear_pool);
            old.clear_parts.append(&mut new.clear_parts);
            old.steps.append(&mut new.steps);
            std::mem::swap(&mut old.clear_pool, &mut new.clear_pool);
            std::mem::swap(&mut old.clear_parts, &mut new.clear_parts);
            std::mem::swap(&mut old.steps, &mut new.steps);
        }
        self.effect_frame_rendered = false;
        std::mem::swap(&mut self.effect_frame, frame);
    }

    /// The effects of the latest frame.
    pub fn effects(&self) -> &EffectsGpu {
        &self.effects
    }

    /// The viewer's fog of war: `size²` cells (0 unexplored, 1 explored, 2 in sight) and,
    /// when known, the cells that changed since the previous call; `None` shows
    /// everything (observers).
    pub fn set_fog(&mut self, gpu: &Gpu, fog: Option<crate::fog::FogCells<'_>>) {
        let _span = tracing::trace_span!("fog_upload").entered();
        if self.fog.update(&gpu.device, &gpu.queue, fog) {
            self.rebind_frame(gpu);
        }
    }

    /// A still sight picture in place of the viewer's fog of war, for captures:
    /// [`crate::fog::FogGpu::picture`].
    pub fn set_fog_picture(&mut self, gpu: &Gpu, size: u32, side: u32, light: &[u8]) {
        self.fog.picture(&gpu.device, &gpu.queue, size, side, light);
        self.rebind_frame(gpu);
    }

    /// The noise at the edge of the fog of war: `size` RGBA8 texels.
    pub fn set_fog_noise(&mut self, gpu: &Gpu, size: [u32; 2], rgba: &[u8]) {
        self.post.set_fog_noise(&gpu.device, &gpu.queue, size, rgba);
        self.rebuild(gpu);
    }

    /// Rebuilds the frame bind groups after a texture they hold changed.
    fn rebind_frame(&mut self, gpu: &Gpu) {
        self.frame_group = self.bindings.group(
            &gpu.device,
            &self.frame_layout,
            "frame",
            &self.frame_buffer,
            &self.light_buffer,
            &self.shadow_view,
            &self.fog.view,
        );
        self.shadow_frame_group = self.bindings.group(
            &gpu.device,
            &self.frame_layout,
            "shadow frame",
            &self.shadow_frame_buffer,
            &self.light_buffer,
            &self.bindings.dummy_shadow,
            &self.fog.view,
        );
        self.shadow_far_frame_group = self.bindings.group(
            &gpu.device,
            &self.frame_layout,
            "far shadow frame",
            &self.shadow_far_frame_buffer,
            &self.light_buffer,
            &self.bindings.dummy_shadow,
            &self.fog.view,
        );
        if let Some(minimap) = &mut self.minimap {
            minimap.rebind(&gpu.device, &self.fog.view);
        }
        if let Some((portrait, group)) = &mut self.portrait {
            *group = self.bindings.group(
                &gpu.device,
                &self.frame_layout,
                "portrait frame",
                &portrait.frame_buffer,
                &self.light_buffer,
                &self.bindings.dummy_shadow,
                &self.fog.view,
            );
        }
    }

    /// The fog of war on the GPU.
    pub fn fog(&self) -> &FogGpu {
        &self.fog
    }

    /// Renders the minimap's background: the world seen straight down over `map_size`
    /// cells into a `pixels`-square image. Call after `load_world`, before any live models
    /// or effects are set (they would be baked in). The HUD then shows
    /// [`Renderer::minimap_view`].
    /// Bakes the minimap's overview of `area` (x, z of a square's corner and its side, in
    /// cells: the playable area's square) on a map of `map_size` cells.
    pub fn bake_minimap(&mut self, gpu: &Gpu, map_size: u32, area: [f32; 3], pixels: u32) {
        let _span = tracing::info_span!("bake_minimap").entered();
        let (quality, size, shadows) = (self.quality, self.output_size, self.shadows);
        self.baking = true;
        self.shadows = false;
        self.set_quality(
            gpu,
            Quality {
                render_scale: 1.0,
                bloom: false,
                ..quality
            },
        );
        self.resize(gpu, [pixels, pixels]);
        let base = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("minimap base"),
            size: wgpu::Extent3d {
                width: pixels,
                height: pixels,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.output_format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let view = base.create_view(&Default::default());
        let half = area[2] * 0.5;
        let centre = Vec3::new(area[0] + half, 0.0, area[1] + half);
        let camera = crate::portrait::orthographic(
            centre + Vec3::Y * 2000.0,
            centre,
            Vec3::NEG_Z,
            half,
            half,
            4000.0,
        );
        self.render(gpu, &camera, 12.0, &view, None);
        self.shadows = shadows;
        self.baking = false;
        self.resize(gpu, size);
        let mut minimap = MinimapGpu::new(&gpu.device, pixels, view, &self.fog.view);
        let size = map_size.max(1) as f32;
        minimap.area = [area[0] / size, area[1] / size, area[2] / size];
        self.minimap = Some(minimap);
        self.world_bytes += u64::from(pixels) * u64::from(pixels) * 8;
        self.set_quality(gpu, quality);
    }

    /// The minimap's markers and camera footprint of the next frame.
    pub fn set_minimap(&mut self, frame: &mut MinimapFrame) {
        std::mem::swap(&mut self.minimap_frame, frame);
    }

    /// The minimap image (sRGB, premultiplied alpha) once baked.
    pub fn minimap_view(&self) -> Option<&wgpu::TextureView> {
        self.minimap.as_ref().map(|m| &m.view)
    }

    pub fn minimap_texture(&self) -> Option<&wgpu::Texture> {
        self.minimap.as_ref().map(MinimapGpu::texture)
    }

    /// The model the portrait shows from the next frame (`None`: no portrait drawn; the
    /// image keeps its last picture). The portrait image is `pixels` square and exists
    /// from the first call.
    pub fn set_portrait(&mut self, gpu: &Gpu, subject: Option<PortraitSubject>, pixels: u32) {
        if self.portrait.as_ref().is_none_or(|(p, _)| p.size != pixels) {
            let portrait = PortraitGpu::new(&gpu.device, pixels);
            let group = self.bindings.group(
                &gpu.device,
                &self.frame_layout,
                "portrait frame",
                &portrait.frame_buffer,
                &self.light_buffer,
                &self.bindings.dummy_shadow,
                &self.fog.view,
            );
            self.portrait = Some((portrait, group));
            self.rebuild(gpu);
        }
        self.portrait_subject = subject;
    }

    /// The portrait image (sRGB, premultiplied alpha) once a subject was set.
    pub fn portrait_view(&self) -> Option<&wgpu::TextureView> {
        self.portrait.as_ref().map(|(p, _)| &p.view)
    }

    pub fn portrait_texture(&self) -> Option<&wgpu::Texture> {
        self.portrait.as_ref().map(|(p, _)| p.texture())
    }

    /// The world UI of the next frame (ground marks and the overlay).
    /// The units giant canopy models open around this frame (old `cutawaySubjects`):
    /// the viewer's observed, living units; none during a saved-camera shot.
    pub fn set_cutaway(
        &mut self,
        subjects: impl IntoIterator<Item = crate::cutaway::CutawaySubject>,
    ) {
        self.cutaway_subjects.clear();
        self.cutaway_subjects.extend(subjects);
    }

    pub fn set_world_ui(&mut self, frame: &mut WorldUiFrame) {
        if !frame.lights.is_empty() || !self.world_ui_frame.lights.is_empty() {
            self.lights_dirty = true;
        }
        std::mem::swap(&mut self.world_ui_frame, frame);
    }

    /// The world UI's label glyphs (R8) and badge icons (sRGB RGBA8).
    pub fn set_world_ui_atlases(&mut self, gpu: &Gpu, glyphs: &AtlasImage, icons: &AtlasImage) {
        self.world_ui
            .set_atlases(&gpu.device, &gpu.queue, glyphs, icons);
    }

    pub fn water(&self) -> Option<&WaterGpu> {
        self.water.as_ref()
    }

    pub fn statics(&self) -> Option<&StaticsGpu> {
        self.statics.as_ref()
    }

    pub fn statics_mut(&mut self) -> Option<&mut StaticsGpu> {
        self.statics.as_mut()
    }

    pub fn actors(&self) -> Option<&ActorsGpu> {
        self.actors.as_ref()
    }

    /// Loads live models listed after those already loaded (the list only grows).
    pub fn sync_actor_models(&mut self, gpu: &Gpu, pack: &canopy_assets::Pack, names: &[String]) {
        if let Some(actors) = &mut self.actors {
            let before = actors.bytes;
            actors.sync_models(&gpu.device, &gpu.queue, pack, names);
            self.world_bytes = self.world_bytes + actors.bytes - before.min(actors.bytes);
        }
    }

    /// The live models of the next frame.
    pub fn set_actors(&mut self, instances: &[ActorInstance]) {
        if let Some(actors) = &mut self.actors {
            actors.set_instances(instances);
        }
    }

    /// The joint palettes posed instances point into (ragdolls, D114).
    pub fn set_posed(&mut self, matrices: &[canopy_assets::Matrix3x4]) {
        if let Some(actors) = &mut self.actors {
            actors.set_posed(matrices);
        }
    }

    /// The building foundations of the live scene (D44); only a changed list costs
    /// anything.
    pub fn set_foundations(&mut self, gpu: &Gpu, list: &[crate::terrain::foundations::Foundation]) {
        if let Some(terrain) = &mut self.terrain {
            terrain.set_foundations(&gpu.device, list);
        }
    }

    /// Draws the terrain's biome layers by `looks` without loading the world again (the
    /// editor's ground textures, D171); nothing without a terrain.
    pub fn set_ground(
        &mut self,
        gpu: &Gpu,
        pack: &canopy_assets::Pack,
        looks: &[crate::terrain::GroundLayerLook],
    ) -> anyhow::Result<()> {
        match &mut self.terrain {
            Some(terrain) => terrain.set_ground(&gpu.device, &gpu.queue, gpu.features, pack, looks),
            None => Ok(()),
        }
    }

    pub fn terrain(&self) -> Option<&TerrainGpu> {
        self.terrain.as_ref()
    }

    pub fn graph(&self) -> &FrameGraph {
        &self.graph
    }

    /// Bytes of GPU memory in use: world, targets, post effects and the shadow map.
    pub fn gpu_bytes(&self) -> u64 {
        let shadow = u64::from(self.shadow_resolution).pow(2) * 4;
        self.world_bytes
            + self.model_texture_stats().1
            + self.targets.bytes()
            + self.post.bytes
            + shadow
    }

    /// The world's model textures: how many are resident and their bytes (each once,
    /// however many models and materials share it).
    pub fn model_texture_stats(&self) -> (usize, u64) {
        self.model_textures
            .as_ref()
            .map_or((0, 0), |t| (t.len(), t.bytes()))
    }

    pub fn resize(&mut self, gpu: &Gpu, size: [u32; 2]) {
        if size == self.output_size || size[0] == 0 || size[1] == 0 {
            return;
        }
        self.output_size = size;
        self.targets = Targets::new(&gpu.device, self.quality.scene_size(size));
        self.bind_water_behind(&gpu.device);
        self.effects.bind_depth(
            &gpu.device,
            &self.targets.linear,
            &self.targets.linear_copy,
            &self.targets.scene_copy,
        );
        self.rebuild(gpu);
    }

    /// The output size.
    pub fn size(&self) -> [u32; 2] {
        self.output_size
    }

    /// The size the scene renders at (output × render scale).
    pub fn scene_size(&self) -> [u32; 2] {
        self.targets.size
    }

    /// Renders one frame of `camera` at `seconds` (wind, canopy drift, water) into
    /// `output`.
    pub fn render(
        &mut self,
        gpu: &Gpu,
        camera: &CameraView,
        seconds: f32,
        output: &wgpu::TextureView,
        before_submit: Option<&dyn Fn(&mut wgpu::CommandEncoder)>,
    ) -> FrameReport {
        let mut report = FrameReport::default();
        self.render_into(gpu, camera, seconds, output, before_submit, &mut report);
        report
    }

    /// [`Self::render`] reporting into `report`, whose lists it keeps (a steady frame
    /// allocates no report).
    pub fn render_into(
        &mut self,
        gpu: &Gpu,
        camera: &CameraView,
        seconds: f32,
        output: &wgpu::TextureView,
        before_submit: Option<&dyn Fn(&mut wgpu::CommandEncoder)>,
        report: &mut FrameReport,
    ) {
        let _span = tracing::trace_span!("render").entered();
        // A world that needs its light bake (D186) gets it before its first frame.
        if self.bake_pending
            && self.auto_bake
            && !self.baking
            && self.bake_after.is_none_or(|after| Instant::now() >= after)
        {
            // The editor's (after an edit, with a light shown meanwhile) a batch a frame;
            // a world's first bake before its first frame.
            if self.sliced_bake && (self.own_bake || self.bake_job.is_some()) {
                self.bake_slice(gpu);
            } else {
                let bake = self.bake_light(gpu);
                if let Some(bake) = bake {
                    self.keep_bake(bake);
                }
            }
        }
        let start = Instant::now();
        let device = &gpu.device;
        // Buffer writes go through the reused staging belt (upload.rs).
        let mut belt = self
            .belt
            .take()
            .unwrap_or_else(|| wgpu::util::StagingBelt::new(device.clone(), crate::upload::CHUNK));
        let uploads = crate::upload::Uploads::new(device, &gpu.queue, &mut belt);
        let queue = &uploads;
        // The fog of war eases towards the latest sight.
        self.fog.advance(queue, seconds);
        // A sampled frame is measured by timestamps when the device has them (results a
        // few frames late, never waited for), else from submit to idle.
        let sample = std::mem::take(&mut self.sample_gpu_time);
        if let Some(timer) = &mut self.timer {
            timer.begin_frame(self.pass_timing || sample);
        }
        // Unreal's screen-space ambient occlusion: its targets at the scene's size and its
        // place in the volume buffer, made (or dropped) when either changes.
        let occlusion_size = self
            .environment
            .lighting
            .occlusion
            .filter(|_| !self.baking && (self.landscape.is_some() || self.statics.is_some()))
            .map(|_| self.targets.size);
        let moved = self.bindings.shade.set_occlusion(device, occlusion_size);
        // (Unreal's quality above 70 builds the quarter level too)
        let three_levels = self
            .environment
            .lighting
            .occlusion
            .is_some_and(|o| o.quality > 70.0);
        if moved
            || self.occlusion.as_ref().map(|o| o.size) != occlusion_size
            || self
                .occlusion
                .as_ref()
                .is_some_and(|o| o.three_levels != three_levels)
        {
            self.occlusion = occlusion_size.map(|size| {
                crate::occlusion::OcclusionGpu::new(
                    device,
                    size,
                    &self.bindings.shade.volume_buffer,
                    three_levels,
                )
            });
            self.rebind_frame(gpu);
        }
        let lighting = &self.environment.lighting;
        // Unreal's cascades: the far one holds every caster the near one does, so it is what
        // the casters are culled against.
        let cascades = shadow::cascades(
            camera,
            lighting.sun_direction,
            lighting.dynamic_shadow_distance,
            &lighting.cascades,
        );
        let near_shadow_matrix = cascades.near.view_projection;
        let shadow_matrix = cascades.far.view_projection;
        let shadow_texel = cascades.far.texel;
        // Scenery lights follow the camera (and may flicker): gathered every frame, and
        // uploaded when they changed.
        if self.lights_dirty || !self.map_lights.is_empty() {
            let mut lights = std::mem::take(&mut self.gathered_lights);
            lights.clear();
            if !self.map_lights.is_empty() {
                let budget = self.quality.scenery_lights.min(MAX_SCENERY_LIGHTS) as usize;
                crate::scenery_lights::select(
                    &self.map_lights,
                    &frustum_planes(camera.view_projection),
                    camera.target,
                    budget,
                    seconds,
                    &mut self.light_scratch,
                    &mut lights,
                );
            }
            self.scenery_lights_shown = lights.len() as u32;
            lights.extend(
                self.world_ui_frame
                    .lights
                    .iter()
                    .take(MAX_MARK_LIGHTS)
                    .copied(),
            );
            lights.extend(
                self.effect_frame
                    .lights
                    .iter()
                    .take(MAX_EFFECT_LIGHTS)
                    .copied(),
            );
            // The same lights as the buffer holds (heroes standing still) need no upload;
            // lights that only changed colour (flickering) need only the list.
            let placed_alike = |old: &Vec<PointLight>| {
                old.len() == lights.len()
                    && old
                        .iter()
                        .zip(&lights)
                        .all(|(a, b)| a.position == b.position && a.range == b.range)
            };
            match &self.uploaded_lights {
                Some(old) if *old == lights => {}
                Some(old) if placed_alike(old) => {
                    queue.write_buffer(&self.light_buffer, 0, bytemuck::cast_slice(&lights));
                }
                _ => queue.write_buffer(
                    &self.light_buffer,
                    0,
                    &frame::light_buffer_contents(&lights),
                ),
            }
            self.point_lights = lights.len() as u32;
            self.lights_dirty = false;
            self.gathered_lights = self.uploaded_lights.replace(lights).unwrap_or_default();
        }
        report.reset();
        report.point_lights = self.point_lights;
        report.scenery_lights = self.scenery_lights_shown;
        report
            .passes
            .extend(self.graph.passes().iter().map(|p| p.name));
        let shadow_planes = frustum_planes(shadow_matrix);
        if let Some(terrain) = &mut self.terrain {
            let stats = terrain.prepare(
                queue,
                camera,
                self.targets.size[1] as f32,
                self.shadows.then_some(&shadow_planes),
            );
            report.terrain_triangles = stats.triangles;
            report.terrain_chunks = stats.chunks;
            report.foundations = stats.foundations;
            report.triangles.terrain = stats.triangles;
            report.triangles.shadow += stats.shadow_triangles;
            if let Some(grass) = terrain.grass_mut() {
                grass.prepare(
                    queue,
                    camera,
                    self.targets.size[1] as f32,
                    self.quality.grass,
                );
                report.grass_patches = grass.shown;
            }
        }
        let casters = crate::shadow::CasterCull::new(
            camera.view_projection,
            shadow_matrix,
            lighting.sun_direction,
            shadow_texel,
            self.terrain.as_ref().map_or(f32::MIN, TerrainGpu::lowest),
        );
        // The scenery cutaway follows this frame's units (none while baking the minimap).
        // Its mask is drawn on a worker thread while the cliffs' shadow runs are culled
        // here: two computations on data of their own.
        let subjects: &[_] = if self.baking {
            &[]
        } else {
            &self.cutaway_subjects
        };
        if let Some(details) = &mut self.details {
            details.prepare(&camera.frustum());
        }
        let (cutaway, dressing, terrain) =
            (&mut self.cutaway, &mut self.dressing, &mut self.terrain);
        let shadows = self.shadows;
        let cutaway_changed = crate::encode::alongside(
            || cutaway.update(camera, subjects),
            || {
                if let Some(dressing) = dressing {
                    dressing.prepare(shadows.then_some((&shadow_planes, &casters)));
                }
                if let Some(rocks) = terrain.as_mut().and_then(|t| t.rocks.as_mut()) {
                    rocks.prepare(
                        &camera.frustum(),
                        shadows.then_some((&shadow_planes, &casters)),
                    );
                }
            },
        );
        if let Some(dressing) = &self.dressing {
            report.triangles.dressing = dressing.triangles;
            report.triangles.shadow += dressing.shadow_triangles;
        }
        if let Some(rocks) = self.terrain.as_ref().and_then(|t| t.rocks.as_ref()) {
            report.triangles.dressing += rocks.triangles;
            report.triangles.shadow += rocks.shadow_triangles;
        }
        if let Some(details) = &self.details {
            report.triangles.dressing += details.triangles;
        }
        if let Some(rows) = cutaway_changed {
            crate::cutaway::upload(queue, &self.cutaway_texture, &self.cutaway, rows);
        }
        // The square of ground the ground's material picture shows this frame, and the
        // landscape's blocks each pass draws.
        let ground_picture = match &mut self.landscape {
            Some(landscape) if !self.baking => landscape.plan_picture(queue, camera.target),
            Some(_) => [[0.0; 4]; 2],
            // a block terrain's is drawn whole, its fine level only
            None => self
                .terrain
                .as_ref()
                .and_then(TerrainGpu::picture_square)
                .map_or([[0.0; 4]; 2], |square| [square, [0.0; 4]]),
        };
        if let Some(landscape) = &mut self.landscape {
            landscape.prepare(
                &frustum_planes(camera.view_projection),
                self.shadows.then_some(&casters),
            );
            report.terrain_triangles += landscape.triangles;
            report.triangles.terrain += landscape.triangles;
            report.triangles.shadow += landscape.shadow_triangles;
        }
        let uniform = FrameUniform::new(&FrameParams {
            camera,
            lighting,
            cascades,
            shadow_texel: 1.0 / self.shadow_resolution as f32,
            shadows: self.shadows,
            without: self.without
                | if self.own_bake {
                    crate::audit::OWN_BAKE
                } else {
                    0
                },
            seconds,
            viewport: self.targets.size,
            point_lights: self.point_lights,
            fog: self.fog.span().filter(|_| !self.baking),
            cutaway: self.cutaway.active,
            shade: self.bindings.shade.placement,
            world_fog: if self.baking {
                Default::default()
            } else {
                lighting.fog
            },
            abyss: self.bindings.shade.abyss,
            volume: self.bindings.shade.volume,
            ground_light: self.bindings.shade.ground,
            fog_volume: self.bindings.shade.fog,
            occlusion: self
                .occlusion
                .as_ref()
                .and(self.bindings.shade.occlusion)
                .map(|(first, size)| (first, size[0])),
            ground_picture,
        });
        queue.write_buffer(&self.frame_buffer, 0, bytemuck::bytes_of(&uniform));
        queue.write_buffer(
            &self.shadow_frame_buffer,
            0,
            bytemuck::bytes_of(&uniform.for_shadow(near_shadow_matrix)),
        );
        queue.write_buffer(
            &self.shadow_far_frame_buffer,
            0,
            bytemuck::bytes_of(&uniform.for_shadow(shadow_matrix)),
        );
        if let Some(statics) = &mut self.statics {
            // A sphere's radius over its distance to the share of the view's height it covers
            // (Unreal's screen size: the projection's larger scale), scaled as the preset's
            // allowed error is; full detail while baking.
            let projection = camera.projection;
            let lod_scale = if self.baking || self.quality.lod_pixels <= 0.0 {
                1.0e30
            } else {
                projection.x_axis.x.abs().max(projection.y_axis.y.abs())
                    * crate::quality::DEFAULT_LOD_PIXELS
                    / self.quality.lod_pixels
            };
            statics.prepare(
                queue,
                camera.view_projection,
                shadow_matrix,
                &casters,
                self.cutaway.active.then_some(&self.cutaway),
                cutaway_changed.is_some(),
                camera.eye,
                lod_scale,
                Some(near_shadow_matrix),
            );
        }
        if let Some(actors) = &mut self.actors {
            let subject = self
                .portrait_subject
                .as_ref()
                .filter(|_| self.portrait.is_some());
            let portrait = subject.and_then(|s| {
                let (min, max) = actors.rest_bounds(s.instance.model)?;
                let framing = s.framing.filter(|_| s.close);
                let turn = framing.and_then(|f| f.turn).unwrap_or(PORTRAIT_TURN);
                let transform = Mat4::from_rotation_y(turn) * s.instance.transform;
                let corners = (0..8).map(|i| {
                    transform.transform_point3(Vec3::new(
                        if i & 1 == 0 { min.x } else { max.x },
                        if i & 2 == 0 { min.y } else { max.y },
                        if i & 4 == 0 { min.z } else { max.z },
                    ))
                });
                let (mut lo, mut hi) = corners.fold(
                    (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)),
                    |(lo, hi), c| (lo.min(c), hi.max(c)),
                );
                let head = actors.head(s.instance.model).filter(|_| s.close);
                if let Some(f) = framing {
                    // The model says what its portrait shows.
                    let centre = transform.transform_point3(f.focus);
                    let half = Vec3::splat(f.size * s.instance.transform.x_axis.length() * 0.5);
                    lo = centre - half;
                    hi = centre + half;
                } else if let Some((neck, top)) = head {
                    // A humanoid: head and shoulders round its head, whatever its staff,
                    // wings or train span.
                    let (neck, top) = (
                        transform.transform_point3(neck),
                        transform.transform_point3(top),
                    );
                    // The head's length, not its rise: an ant's head juts forward.
                    let head = (top - neck).length();
                    let (x, z) = ((neck.x + top.x) * 0.5, (neck.z + top.z) * 0.5);
                    let (bottom, roof) = (
                        neck.y - head * PORTRAIT_SHOULDERS,
                        top.y + head * PORTRAIT_CROWN,
                    );
                    let half = (roof - bottom) * 0.5;
                    lo = Vec3::new(x - half, bottom, z - head * 0.5);
                    hi = Vec3::new(x + half, roof, z + head * 0.5);
                } else if s.close {
                    // The top of the model, narrowed round its middle.
                    let middle = (lo + hi) * 0.5;
                    lo = middle + (lo - middle) * CLOSE_PORTRAIT;
                    hi = middle + (hi - middle) * CLOSE_PORTRAIT;
                    let height = hi.y - lo.y;
                    hi.y = middle.y + (hi.y - middle.y) / CLOSE_PORTRAIT;
                    lo.y = hi.y - height;
                }
                Some((
                    crate::actors::ActorInstance {
                        transform,
                        ..s.instance
                    },
                    crate::portrait::frame(lo, hi, s.building, 1.0),
                ))
            });
            actors.set_portrait(portrait.as_ref().map(|p| p.0));
            if let (Some((_, camera)), Some((gpu_portrait, _))) = (&portrait, &self.portrait) {
                gpu_portrait.prepare(queue, camera);
            }
            let lod = crate::actors::LodView {
                view: camera.view,
                pixels_per_unit: self.targets.size[1] as f32 / (2.0 * (camera.fov_y * 0.5).tan()),
                max_pixels: if self.baking {
                    0.0
                } else {
                    self.quality.lod_pixels
                },
                view_height: self.targets.size[1] as f32,
                shadow_texel,
            };
            actors.prepare(
                device,
                queue,
                camera.view_projection,
                self.shadows.then_some((shadow_matrix, &casters)),
                Some(&lod),
            );
            report.actors = actors.stats;
            report.triangles.actors = actors.stats.triangles;
            report.triangles.shadow += actors.stats.shadow_triangles;
        }
        self.effects
            .prepare(device, queue, &self.effect_frame, camera);
        // Steps simulate once; drawn again, the frame only draws.
        self.effect_frame.graph.steps.clear();
        self.effect_frame.graph.clear_pool.clear();
        self.effect_frame.graph.clear_parts.clear();
        self.effect_frame_rendered = true;
        if let Some(minimap) = &mut self.minimap {
            minimap.prepare(queue, &self.minimap_frame, self.fog.enabled());
        }
        self.world_ui.prepare(
            queue,
            &self.world_ui_frame,
            self.output_size,
            self.output_format.is_srgb(),
        );
        report.effects = self.effects.stats;
        report.triangles.effects =
            2 * u64::from(self.effects.stats.parts + self.effects.stats.ribbons);
        if let Some(water) = &mut self.water {
            report.water = water.prepare(camera);
            report.triangles.water = water.triangles();
        }
        if let Some(motes) = &mut self.motes {
            motes.prepare(
                queue,
                camera,
                seconds,
                // Snow and rain take the sky light and a little of the sun's, as the scene
                // takes them (the light per unit of colour, before the exposure).
                (lighting.sky + lighting.lower) * 0.5
                    + lighting.sun * (0.25 / std::f32::consts::PI),
            );
        }
        self.post.prepare(
            queue,
            camera,
            seconds,
            self.targets.size,
            self.output_size,
            self.output_format.is_srgb(),
            &self.environment.bloom,
            if self.baking { 0.0 } else { lighting.vignette },
            &self.quality,
            lighting.exposure,
            lighting.fog_of_war.filter(|_| self.fog.enabled()),
            lighting.finish,
            self.fog.side(),
        );

        // Outside benchmarks the frame records on after the uploads' copies, in their
        // encoder: writes from here on go to the queue, which submits them first too.
        let mut encoder = (!self.isolate_passes)
            .then(|| uploads.take_encoder())
            .flatten()
            .unwrap_or_else(|| {
                device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("frame"),
                })
            });
        // The ground's material picture, when the view has moved to another square.
        if let Some(landscape) = &self.landscape {
            landscape.draw_picture(&mut encoder, &self.frame_group);
        }
        self.ground_picture = ground_picture;
        // The sky takes the world fog at its farthest.
        let background = if self.baking {
            lighting.background
        } else {
            lighting.fog.sky(lighting.background)
        };
        // Skinning recorded in the culling's compute pass (one pass begun, not two).
        let mut skinned = false;
        // The world UI overlay drawn in the final pass (the output stored once, not loaded
        // and stored again).
        let mut overlaid = false;
        for (index, pass) in self.graph.passes().iter().enumerate() {
            // The frame is recorded into five encoders of similar cost, finished in
            // parallel ([`crate::encode`]): the uploads' copies and the culling, the
            // shadows, the forward pass, the effects and post effects,
            // and the final pass with what follows it.
            // Each goes to a worker as soon as it is recorded, but the forward pass's: the
            // render thread finishes that one at the end.
            if !self.isolate_passes && FRAME_SPLITS.contains(&pass.name) {
                let recorded = std::mem::replace(
                    &mut encoder,
                    device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                        label: Some("frame"),
                    }),
                );
                if self.graph.passes()[index - 1].name == passes::FORWARD {
                    self.finisher.keep(recorded);
                } else {
                    self.finisher.send(recorded);
                }
            }
            let pass_start = Instant::now();
            let _span = tracing::trace_span!("pass", name = pass.name).entered();
            // `stamps` time this pass when the frame is measured; `writes` only while
            // passes are timed, when each pass is recorded alone (and empty ones too).
            let timestamps = self.timer.as_ref();
            let stamps = timestamps.and_then(|t| t.render_writes(index));
            let compute_stamps = || timestamps.and_then(|t| t.compute_writes(index));
            let writes = stamps.clone().filter(|_| self.pass_timing);
            match (pass.name, pass.kind) {
                (passes::CULL, PassKind::Compute) => {
                    if let Some(statics) = &self.statics {
                        statics.clear(&mut encoder);
                    }
                    let mut compute = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                        label: Some(passes::CULL),
                        timestamp_writes: compute_stamps(),
                    });
                    if let Some(statics) = &self.statics {
                        statics.cull(&mut compute);
                    }
                    // The grass's blades in view (D127).
                    if let Some(grass) = self.terrain.as_ref().and_then(TerrainGpu::grass) {
                        grass.place(&mut compute);
                    }
                    // Unless the passes are timed apart, the skinning follows in the same
                    // pass: the two dispatches share nothing.
                    let next = self.graph.passes().get(index + 1).map(|p| p.name);
                    if next == Some(passes::SKIN) && writes.is_none() && !self.isolate_passes {
                        if let Some(actors) = &self.actors {
                            actors.skin(&mut compute);
                        }
                        skinned = true;
                    }
                }
                (passes::SKIN, PassKind::Compute) if skinned => {}
                (passes::SKIN, PassKind::Compute) => {
                    let mut compute = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                        label: Some(passes::SKIN),
                        timestamp_writes: compute_stamps(),
                    });
                    if let Some(actors) = &self.actors {
                        actors.skin(&mut compute);
                    }
                }
                (passes::SHADOW, PassKind::Render) => {
                    // A pass a layer: Unreal's near and far cascades (the same casters into
                    // both).
                    let mut stamps = stamps;
                    let groups = [&self.shadow_frame_group, &self.shadow_far_frame_group];
                    for (layer_index, (layer, group)) in
                        self.shadow_layers.iter().zip(groups).enumerate()
                    {
                        let mut rp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                            label: Some(passes::SHADOW),
                            color_attachments: &[],
                            depth_stencil_attachment: Some(
                                wgpu::RenderPassDepthStencilAttachment {
                                    view: layer,
                                    depth_ops: Some(wgpu::Operations {
                                        load: wgpu::LoadOp::Clear(1.0),
                                        store: wgpu::StoreOp::Store,
                                    }),
                                    stencil_ops: None,
                                },
                            ),
                            timestamp_writes: stamps.take(),
                            occlusion_query_set: None,
                            multiview_mask: None,
                        });
                        if self.shadows {
                            if let Some(dressing) = &self.dressing {
                                report.draws += dressing.draw_shadow(&mut rp, group);
                            }
                            if let Some(landscape) = &self.landscape {
                                report.draws += landscape.draw_shadow(&mut rp, group);
                            }
                            if let Some(terrain) =
                                self.terrain.as_ref().filter(|_| self.landscape.is_none())
                            {
                                report.draws += terrain.draw_shadow(&mut rp, group);
                            }
                            if let Some(statics) = &self.statics {
                                report.draws += statics.draw_shadow(
                                    &mut rp,
                                    group,
                                    self.environment.lighting.shadow_ceiling,
                                    layer_index == 0,
                                );
                            }
                            if let Some(actors) = &self.actors {
                                report.draws += actors.draw_shadow(&mut rp, group);
                            }
                        }
                    }
                }
                (passes::FORWARD, PassKind::Render) => {
                    // Unreal's ambient occlusion comes first: a prepass of the ground and the
                    // placed models (normal and depth), then its steps; the lighting below
                    // reads the result. It draws the scene's own depth, which the forward pass
                    // keeps (Unreal's prepass): the ground and the models are then shaded once
                    // a pixel.
                    let mut prepassed = false;
                    if let (Some(occlusion), Some(settings), Some((first, _))) = (
                        &self.occlusion,
                        lighting.occlusion,
                        self.bindings.shade.occlusion,
                    ) {
                        prepassed = true;
                        {
                            let mut pre = occlusion.prepass(&mut encoder, &self.targets.depth);
                            if let Some(landscape) = &self.landscape {
                                report.draws +=
                                    landscape.draw_occlusion(&mut pre, &self.frame_group);
                            }
                            if let Some(statics) = &self.statics {
                                report.draws += statics.draw_occlusion(
                                    &mut pre,
                                    &self.frame_group,
                                    self.cutaway.active,
                                );
                            }
                            // the blocks' terrain where no landscape is, its cliffs, the units
                            // and buildings: everything opaque the forward pass shades
                            if let Some(terrain) =
                                self.terrain.as_ref().filter(|_| self.landscape.is_none())
                            {
                                report.draws += terrain.draw_occlusion(&mut pre, &self.frame_group);
                            }
                            if let Some(dressing) = &self.dressing {
                                report.draws +=
                                    dressing.draw_occlusion(&mut pre, &self.frame_group);
                            }
                            if let Some(actors) = &self.actors {
                                report.draws += actors.draw_occlusion(&mut pre, &self.frame_group);
                            }
                        }
                        occlusion.compute(&mut encoder, &gpu.queue, camera, &settings, first);
                    }
                    // The water (Unreal's Single Layer Water) reads the scene and its depth as
                    // the opaque pass leaves them: the pass ends before the water, they are
                    // copied, and a second pass draws the water and what comes after it.
                    // Water drops (D227) look through the same copies.
                    let show_water =
                        self.without & crate::audit::NO_WATER == 0 && self.water.is_some();
                    let split_water =
                        show_water || self.statics.as_ref().is_some_and(StaticsGpu::has_drops);
                    let mut rp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some(passes::FORWARD),
                        color_attachments: &[
                            Some(wgpu::RenderPassColorAttachment {
                                view: &self.targets.color,
                                depth_slice: None,
                                resolve_target: None,
                                ops: wgpu::Operations {
                                    load: wgpu::LoadOp::Clear(wgpu::Color {
                                        r: f64::from(background.x),
                                        g: f64::from(background.y),
                                        b: f64::from(background.z),
                                        a: 1.0,
                                    }),
                                    store: wgpu::StoreOp::Store,
                                },
                            }),
                            Some(wgpu::RenderPassColorAttachment {
                                view: &self.targets.linear,
                                depth_slice: None,
                                resolve_target: None,
                                ops: wgpu::Operations {
                                    load: wgpu::LoadOp::Clear(wgpu::Color {
                                        r: FAR_DEPTH,
                                        g: 0.0,
                                        b: 0.0,
                                        a: 0.0,
                                    }),
                                    store: wgpu::StoreOp::Store,
                                },
                            }),
                        ],
                        depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                            view: &self.targets.depth,
                            depth_ops: Some(wgpu::Operations {
                                load: if prepassed {
                                    wgpu::LoadOp::Load
                                } else {
                                    wgpu::LoadOp::Clear(0.0)
                                },
                                store: if split_water {
                                    wgpu::StoreOp::Store
                                } else {
                                    wgpu::StoreOp::Discard
                                },
                            }),
                            stencil_ops: None,
                        }),
                        timestamp_writes: stamps,
                        occlusion_query_set: None,
                        multiview_mask: None,
                    });
                    if let Some(statics) = &self.statics {
                        report.draws +=
                            statics.draw_prepass(&mut rp, &self.frame_group, self.cutaway.active);
                    }
                    if let Some(landscape) = &self.landscape {
                        report.draws += landscape.draw_forward(&mut rp, &self.frame_group);
                    }
                    // A landscape is the drawn ground: the blocks' terrain then only serves
                    // the rules (pathing, water) and is not drawn.
                    if let Some(terrain) =
                        self.terrain.as_ref().filter(|_| self.landscape.is_none())
                    {
                        report.draws += terrain.draw_forward(&mut rp, &self.frame_group);
                        if let Some(grass) = terrain.grass() {
                            report.draws += grass.draw(&mut rp, &self.frame_group);
                        }
                    }
                    if let Some(blockout) = &self.blockout {
                        report.draws += blockout.draw(&mut rp, &self.frame_group);
                    }
                    if let Some(dressing) = &self.dressing {
                        report.draws += dressing.draw_cliffs(&mut rp, &self.frame_group);
                    }
                    if let Some(details) = &self.details {
                        report.draws += details.draw(&mut rp, &self.frame_group);
                    }
                    if let Some(statics) = &self.statics {
                        report.draws +=
                            statics.draw_forward(&mut rp, &self.frame_group, self.cutaway.active);
                    }
                    if let Some(actors) = &self.actors {
                        report.draws += actors.draw_forward(&mut rp, &self.frame_group);
                    }
                    if !split_water {
                        report.draws += self.draw_after_water(&mut rp);
                    } else {
                        drop(rp);
                        let size = self.targets.color_texture.size();
                        encoder.copy_texture_to_texture(
                            self.targets.color_texture.as_image_copy(),
                            self.targets.scene_copy_texture.as_image_copy(),
                            size,
                        );
                        encoder.copy_texture_to_texture(
                            self.targets.linear_texture.as_image_copy(),
                            self.targets.linear_copy_texture.as_image_copy(),
                            size,
                        );
                        let kept = wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Store,
                        };
                        let mut rp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                            label: Some("forward after water"),
                            color_attachments: &[
                                Some(wgpu::RenderPassColorAttachment {
                                    view: &self.targets.color,
                                    depth_slice: None,
                                    resolve_target: None,
                                    ops: kept,
                                }),
                                Some(wgpu::RenderPassColorAttachment {
                                    view: &self.targets.linear,
                                    depth_slice: None,
                                    resolve_target: None,
                                    ops: kept,
                                }),
                            ],
                            depth_stencil_attachment: Some(
                                wgpu::RenderPassDepthStencilAttachment {
                                    view: &self.targets.depth,
                                    depth_ops: Some(wgpu::Operations {
                                        load: wgpu::LoadOp::Load,
                                        store: wgpu::StoreOp::Discard,
                                    }),
                                    stencil_ops: None,
                                },
                            ),
                            timestamp_writes: None,
                            occlusion_query_set: None,
                            multiview_mask: None,
                        });
                        if let Some(water) = self.water.as_ref().filter(|_| show_water) {
                            report.draws += water.draw(&mut rp, &self.frame_group);
                        }
                        report.draws += self.draw_after_water(&mut rp);
                    }
                }
                (passes::EFFECTS, PassKind::Render) => {
                    // Effect graph particles step first (D113).
                    self.effects.graphs.simulate(&mut encoder);
                    // Distortion bends a copy of the scene taken before any effect draws.
                    if self.effects.graphs.has_distortion() {
                        encoder.copy_texture_to_texture(
                            self.targets.color_texture.as_image_copy(),
                            self.targets.scene_copy_texture.as_image_copy(),
                            self.targets.color_texture.size(),
                        );
                    }
                    // Over the resolved scene, reading its depth (soft particles); nothing
                    // to load or store when no effect shows.
                    if self.effects.has_draws() || writes.is_some() {
                        let mut rp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                            label: Some(passes::EFFECTS),
                            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                                view: &self.targets.color,
                                depth_slice: None,
                                resolve_target: None,
                                ops: wgpu::Operations {
                                    load: wgpu::LoadOp::Load,
                                    store: wgpu::StoreOp::Store,
                                },
                            })],
                            depth_stencil_attachment: None,
                            timestamp_writes: stamps,
                            occlusion_query_set: None,
                            multiview_mask: None,
                        });
                        // The forward pass kept the depth under the water when it drew any.
                        let water =
                            self.without & crate::audit::NO_WATER == 0 && self.water.is_some();
                        report.draws += self.effects.draw(&mut rp, &self.frame_group, water);
                    }
                }
                (passes::BLOOM, PassKind::Render) => {
                    report.draws += self
                        .post
                        .encode_bloom(&mut encoder, &self.frame_group, stamps);
                }
                (passes::POST, PassKind::Render) => {
                    // Unless the passes are timed apart, the world UI overlay follows in the
                    // same pass: it blends over the finished frame in the same view.
                    let next = self.graph.passes().get(index + 1).map(|p| p.name);
                    overlaid =
                        next == Some(passes::WORLD_UI) && writes.is_none() && !self.isolate_passes;
                    let overlay = overlaid && !self.baking && self.world_ui.has_overlay();
                    if overlay {
                        self.world_ui.prepare_overlay(device, self.output_format);
                    }
                    let world_ui = &self.world_ui;
                    if self.environment.lighting.fog_of_war.is_some() && self.fog.enabled() {
                        self.post.encode_sight(&mut encoder, &self.frame_group);
                        report.draws += 1;
                    }
                    report.draws += self.post.encode_final(
                        &mut encoder,
                        &self.frame_group,
                        output,
                        stamps,
                        |rp| {
                            if overlay {
                                world_ui.draw_overlay(rp)
                            } else {
                                0
                            }
                        },
                    );
                }
                (passes::WORLD_UI, PassKind::Render) if overlaid => {}
                (passes::MINIMAP, PassKind::Render) => {
                    if let Some(minimap) = &self.minimap {
                        report.draws += minimap.encode(&mut encoder, stamps);
                    }
                }
                (passes::PORTRAIT, PassKind::Render) => {
                    if let (Some((portrait, group)), Some(actors)) = (&self.portrait, &self.actors)
                        && actors.has_portrait()
                    {
                        report.draws += portrait
                            .encode(&mut encoder, stamps, |rp| actors.draw_portrait(rp, group));
                    }
                }
                (passes::WORLD_UI, PassKind::Render) => {
                    // The minimap bake shows the world alone.
                    if !self.baking && (self.world_ui.has_overlay() || writes.is_some()) {
                        report.draws += self.world_ui.encode_overlay(
                            device,
                            &mut encoder,
                            output,
                            self.output_format,
                            stamps,
                        );
                    }
                }
                // The minimap bake leaves the UI's list and target for the next frame.
                (passes::UI, PassKind::Render) => match self.ui.as_mut().filter(|_| !self.baking) {
                    Some(ui) => report.draws += ui.encode(&mut encoder, output, stamps),
                    // Without a UI only a timed frame records the (empty) pass.
                    None if writes.is_none() => {}
                    None => drop(encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some(passes::UI),
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                            view: output,
                            depth_slice: None,
                            resolve_target: None,
                            ops: wgpu::Operations {
                                load: wgpu::LoadOp::Load,
                                store: wgpu::StoreOp::Store,
                            },
                        })],
                        depth_stencil_attachment: None,
                        timestamp_writes: stamps,
                        occlusion_query_set: None,
                        multiview_mask: None,
                    })),
                },
                (name, _) => unreachable!("no recorder for pass {name}"),
            }
            report
                .cpu_ms
                .push(pass_start.elapsed().as_secs_f32() * 1000.0);
            if self.isolate_passes {
                let recorded = std::mem::replace(
                    &mut encoder,
                    device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                        label: Some("frame"),
                    }),
                );
                let submitted = Instant::now();
                gpu.queue
                    .submit(uploads.take().into_iter().chain([recorded.finish()]));
                let _ = device.poll(wgpu::PollType::wait_indefinitely());
                report
                    .isolated_ms
                    .push(submitted.elapsed().as_secs_f32() * 1000.0);
            }
        }
        if let Some(timer) = &self.timer {
            timer.resolve(&mut encoder);
        }
        if let Some(extra) = before_submit {
            extra(&mut encoder);
        }
        // Without timestamps a sampled frame waits: the queue drained before it, the frame
        // after its submit.
        let wait = sample && self.timer.is_none();
        let drained = wait.then(|| {
            // Drain earlier frames, so the wait below measures this frame alone.
            let drain = Instant::now();
            let _ = device.poll(wgpu::PollType::wait_indefinitely());
            drain.elapsed()
        });
        let submitted = Instant::now();
        {
            let _span = tracing::trace_span!("submit").entered();
            // The uploads' copies first (apart only while passes are timed alone), then the
            // frame's encoders in recording order.
            if let Some(copies) = uploads.take_encoder() {
                self.command_buffers.push(copies.finish());
            }
            self.finisher.send(encoder);
            self.finisher.finish(&mut self.command_buffers);
            let _span = tracing::trace_span!("queue_submit").entered();
            gpu.queue.submit(self.command_buffers.drain(..));
        }
        uploads.recall();
        self.belt = Some(belt);
        // Lets the recalled chunks' mapping finish without waiting.
        let _ = device.poll(wgpu::PollType::Poll);
        let recorded = start.elapsed();
        if wait {
            let _ = device.poll(wgpu::PollType::wait_indefinitely());
            report.gpu_frame_ms = Some(submitted.elapsed().as_secs_f32() * 1000.0);
        }
        if let Some(timer) = &mut self.timer {
            timer.end_frame();
            report.gpu_frame_ms = timer.take_frame_ms();
            match (
                timer.latest().filter(|_| self.pass_timing),
                &mut report.gpu_ms,
            ) {
                (Some(ms), Some(kept)) => {
                    kept.clear();
                    kept.extend_from_slice(ms);
                }
                (latest, kept) => *kept = latest.map(<[f32]>::to_vec),
            }
        }
        // Recording and submitting, without a sampled frame's waits (the drain before its
        // submit, the wait after it): they wait for the GPU, they do no work.
        let recorded = recorded.saturating_sub(drained.unwrap_or_default());
        report.cpu_total_ms = recorded.as_secs_f32() * 1000.0;
    }
}
