//! The renderer: owns the frame's GPU resources and the installed world, and renders a
//! frame as its frame graph says ([`crate::graph`]).
//!
//! A frame is set, then rendered. Per frame the caller sets what changes (the live models
//! and their poses, the effects, the world UI, the minimap's markers, the portrait's
//! subject, the cutaway's units, the fog of war, the foundations) and calls
//! [`Renderer::render`]; everything set stays until set again. The world, the environment
//! and the quality persist until replaced. A frame is prepared ([`prepare`]), its passes
//! recorded ([`passes`]) and submitted; the light bake runs before it when one is due
//! ([`light_bake`]).

mod bindings;
mod light_bake;
mod passes;
mod prepare;
mod report;
mod world;

pub use report::{FrameReport, Triangles};
pub use world::{EffectsLoader, World, WorldUpload, WorldUploader};

use self::{
    bindings::{FrameBindings, FrameGroups, shadow_map, shadow_resolution},
    light_bake::BakeSchedule,
    world::WorldGpu,
};
use crate::{
    actors::{ActorInstance, ActorsGpu},
    camera::CameraView,
    device::Gpu,
    effects::{EffectFrame, EffectsGpu},
    environment::Lighting,
    fog::FogGpu,
    frame::PointLight,
    graph::{self, FrameGraph},
    minimap::{MinimapFrame, MinimapGpu},
    portrait::{PortraitGpu, PortraitSubject},
    post::PostStack,
    quality::Quality,
    statics::StaticsGpu,
    targets::Targets,
    terrain::gpu::TerrainGpu,
    timing::GpuTimer,
    water::gpu::WaterGpu,
    world_ui::{AtlasImage, WorldUiFrame, WorldUiGpu},
};
use anyhow::Result;
use canopy_content::look::{BiomeConfig, Bloom};
use glam::Vec3;
use std::time::Instant;

/// The lighting environment of a world: its resolved light, grade, bloom and weather.
#[derive(Debug, Clone)]
pub struct Environment {
    pub lighting: Lighting,
    /// The light's look-up table baked, [`crate::environment::GRADE_SIZE`]³ RGBA8.
    pub grade: Vec<u8>,
    /// Bloom of highlights.
    pub bloom: Bloom,
    /// The weather's motes.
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

/// What a frame is drawn for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// The game's view.
    Play,
    /// The minimap's overview of the world alone ([`Renderer::bake_minimap`]): no light
    /// bake, shadows, occlusion, cutaway, fogs, vignette, world UI, HUD or levels of detail.
    Overview,
}

/// The wind's time the minimap's overview is drawn at.
const OVERVIEW_SECONDS: f32 = 12.0;

/// The frame's point lights as last gathered ([`prepare`]).
#[derive(Default)]
struct FrameLights {
    count: u32,
    /// Scratch of the scenery lights' selection, and how many it kept.
    scratch: Vec<(f32, u32)>,
    scenery_shown: u32,
    /// The lights in the light buffer (once written), and the list the next frame's are
    /// gathered in.
    uploaded: Option<Vec<PointLight>>,
    gathered: Vec<PointLight>,
    /// The marks' or the effects' lights changed.
    dirty: bool,
}

pub struct Renderer {
    graph: FrameGraph,
    bindings: FrameBindings,
    frames: FrameGroups,
    lights: FrameLights,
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
    world_ui: WorldUiGpu,
    world_ui_frame: WorldUiFrame,
    minimap: Option<MinimapGpu>,
    minimap_frame: MinimapFrame,
    portrait: Option<(PortraitGpu, wgpu::BindGroup)>,
    portrait_subject: Option<PortraitSubject>,
    mode: Mode,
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
    world: WorldGpu,
    /// Unreal's screen-space ambient occlusion at the scene's size, while the frame has it
    /// ([`crate::occlusion`]).
    occlusion: Option<crate::occlusion::OcclusionGpu>,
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
    without: u32,
    light_bakes: BakeSchedule,
}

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
        let shadow_resolution = shadow_resolution(&environment, &quality);
        let (shadow_view, shadow_layers) = shadow_map(device, "sun shadow", shadow_resolution, 2);
        let fog = FogGpu::new(device, queue);
        let cutaway_texture = crate::cutaway::texture(device);
        let bindings = FrameBindings::new(device, queue, &cutaway_texture);
        let frames = FrameGroups::new(device, &bindings, &shadow_view, &fog.view);
        let targets = Targets::new(device, quality.scene_size(size));
        let post = PostStack::new(
            device,
            queue,
            output_format,
            &bindings.layout,
            &targets,
            &environment.grade,
        );
        let mut effects = EffectsGpu::new(device, queue, gpu.features, &bindings.layout);
        effects.bind_depth(
            device,
            &targets.linear,
            &targets.linear_copy,
            &targets.scene_copy,
        );
        let world_ui = WorldUiGpu::new(device, queue, &bindings.layout);
        let mut renderer = Self {
            graph: graph::world_frame(Default::default()),
            bindings,
            frames,
            lights: FrameLights::default(),
            effects,
            effect_frame: EffectFrame::default(),
            effect_frame_rendered: true,
            fog,
            cutaway: Default::default(),
            cutaway_texture,
            cutaway_subjects: Vec::new(),
            world_ui,
            world_ui_frame: WorldUiFrame::default(),
            minimap: None,
            minimap_frame: MinimapFrame::default(),
            portrait: None,
            portrait_subject: None,
            mode: Mode::Play,
            shadow_view,
            shadow_layers,
            shadow_resolution,
            targets,
            post,
            output_format,
            output_size: size,
            quality,
            environment,
            world: WorldGpu::default(),
            occlusion: None,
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
            light_bakes: BakeSchedule::default(),
        };
        renderer.rebuild(gpu);
        renderer
    }

    /// Rebuilds the frame graph and the post targets for the current world, environment,
    /// quality and mode.
    fn rebuild(&mut self, gpu: &Gpu) {
        let look = self.mode.look();
        let lighting = &self.environment.lighting;
        let statics = self.world.statics.as_ref();
        let features = graph::FrameFeatures {
            bloom: self.quality.bloom && self.environment.bloom.strength > 0.0,
            occlusion: look.occlusion && lighting.occlusion.is_some() && statics.is_some(),
            water: (self.without & crate::audit::NO_WATER == 0 && self.world.water.is_some())
                || statics.is_some_and(StaticsGpu::has_drops),
            sight: lighting.fog_of_war.is_some(),
            minimap: self.minimap.is_some() && look.hud,
            portrait: self.portrait.is_some() && look.hud,
        };
        self.graph = graph::world_frame(features);
        self.timer = self
            .timestamps
            .then(|| GpuTimer::new(&gpu.device, &gpu.queue, self.graph.passes().len()));
        // The finishing passes: at the scene's size, then up to the output's.
        self.post
            .set_finish(self.environment.lighting.finish.is_some() && look.finish);
        self.post
            .configure(&gpu.device, &self.targets, features, self.output_size);
    }

    /// Times every pass with timestamp queries (`FrameReport::gpu_ms`, a few frames
    /// late) while on: tools and the debug overlay. Off by default, so a frame that is not
    /// sampled records no queries and resolves nothing, and no frame opens a pass that
    /// has nothing to draw.
    pub fn set_pass_timing(&mut self, on: bool) {
        self.pass_timing = on;
    }

    /// Lighting and post terms switched off, to measure what each adds ([`crate::audit`];
    /// captures only).
    pub fn set_without(&mut self, gpu: &Gpu, without: u32) {
        self.without = without;
        self.rebuild(gpu);
    }

    pub fn quality(&self) -> Quality {
        self.quality
    }

    /// Changes the quality settings: render scale, levels of detail and post effects.
    pub fn set_quality(&mut self, gpu: &Gpu, quality: Quality) {
        self.quality = quality;
        let scene = quality.scene_size(self.output_size);
        if scene != self.targets.size {
            self.make_targets(gpu, scene);
        }
        self.fit_shadow_map(gpu);
        self.rebuild(gpu);
    }

    /// The scene's targets at `size`, and what reads them.
    fn make_targets(&mut self, gpu: &Gpu, size: [u32; 2]) {
        self.targets = Targets::new(&gpu.device, size);
        self.bind_scene_copies(&gpu.device);
        self.effects.bind_depth(
            &gpu.device,
            &self.targets.linear,
            &self.targets.linear_copy,
            &self.targets.scene_copy,
        );
    }

    /// Remakes the shadow map when the environment asks for another size.
    fn fit_shadow_map(&mut self, gpu: &Gpu) {
        let resolution = shadow_resolution(&self.environment, &self.quality);
        if resolution != self.shadow_resolution {
            self.shadow_resolution = resolution;
            (self.shadow_view, self.shadow_layers) =
                shadow_map(&gpu.device, "sun shadow", resolution, 2);
            self.frames.main.1 = self.bindings.group(
                &gpu.device,
                "frame",
                &self.frames.main.0,
                Some(&self.shadow_view),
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
        self.light_bakes.on_sun(self.bake_sun());
        self.fit_shadow_map(gpu);
        self.rebuild(gpu);
    }

    pub fn environment(&self) -> &Environment {
        &self.environment
    }

    /// Hands the water, and the drops (D227), the scene and depth copies they read.
    fn bind_scene_copies(&mut self, device: &wgpu::Device) {
        if let Some(water) = &mut self.world.water {
            water.set_behind(device, &self.targets.scene_copy, &self.targets.linear_copy);
        }
        if let Some(statics) = &mut self.world.statics {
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
        self.world = WorldGpu::default();
        self.light_bakes.forget_world();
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
            frame_layout: self.bindings.layout.clone(),
            kept: gpu.kept.clone(),
            effects: self.effects_loader(gpu),
        }
    }

    /// Shows a world built by [`WorldUploader::build`], replacing the previous one; the
    /// renderer's environment should be the one it was built with. A world is light-baked
    /// before its first frame (D186).
    pub fn install_world(&mut self, gpu: &Gpu, upload: WorldUpload) {
        let _span = tracing::info_span!("install_world").entered();
        self.world = upload.world;
        self.bindings.data = upload.data;
        self.rebind_frame(gpu);
        self.bind_scene_copies(&gpu.device);
        self.lights.dirty = true;
        self.effect_frame.clear();
        // The editor: the bake kept for this world, else the light the last one had while
        // its own follows.
        match self.light_bakes.on_install(upload.bake, self.bake_sun()) {
            Some((bake, true)) => self.set_light_bake(gpu, &bake),
            Some((bake, false)) => {
                self.bindings.data.set_baked(&gpu.device, Some(&bake));
                self.rebind_frame(gpu);
            }
            None => {}
        }
        self.rebuild(gpu);
    }

    /// Whether the installed world still needs its light bake (D186).
    pub fn light_bake_pending(&self) -> bool {
        self.light_bakes.pending()
    }

    /// What the installed world's bake depends on ([`crate::bake::bake_key`]): a cache's key
    /// for it, with the sun it was made under (its bounce follows the sun). `None` without a
    /// ground to bake.
    pub fn light_bake_key(&self) -> Option<u64> {
        self.light_bakes.key_under(self.bake_sun())
    }

    /// Lights the installed world with `bake` (one made for it, from a cache): its ground
    /// light and probe volume.
    pub fn set_light_bake(&mut self, gpu: &Gpu, bake: &crate::bake::LightBake) {
        self.bindings.data.set_baked(&gpu.device, Some(bake));
        self.light_bakes.on_baked(self.bake_sun());
        self.rebind_frame(gpu);
    }

    /// Bakes the installed world's light now (D186) and lights it with it; the bake for a
    /// cache. `None` without a ground to bake.
    pub fn bake_light(&mut self, gpu: &Gpu) -> Option<crate::bake::LightBake> {
        let source = self.light_bakes.source()?.clone();
        let started = Instant::now();
        let bake = match self.draw_bake(gpu, &source) {
            Ok(bake) => bake,
            Err(error) => {
                tracing::warn!(%error, "light bake failed");
                self.light_bakes.on_failed();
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

    /// Spreads light bakes over frames and keeps the latest by key (the editor's,
    /// [`light_bake`]).
    pub fn set_sliced_bake(&mut self, on: bool) {
        self.light_bakes.sliced = on;
    }

    /// Forgets the bakes kept for worlds made again (sliced bakes): another map follows.
    pub fn forget_bakes(&mut self) {
        self.light_bakes.forget_kept();
    }

    /// Replaces the blockout alone, the rest of the world staying as loaded: the editor's
    /// block view while its blocks are edited (a whole [`Renderer::load_world`] costs
    /// tens of milliseconds a stroke on a large map).
    pub fn set_blockout(&mut self, gpu: &Gpu, mesh: Option<&crate::blockout::BlockoutMesh>) {
        // The pipeline stays; the buffers too when the mesh fits them.
        let kept = match (&mut self.world.blockout, mesh) {
            (Some(blockout), Some(mesh)) => blockout.replace(&gpu.device, &gpu.queue, mesh),
            _ => false,
        };
        if !kept {
            self.world.blockout = mesh.and_then(|mesh| {
                crate::blockout::BlockoutGpu::new(
                    &gpu.device,
                    mesh,
                    &self.bindings.layout,
                    &gpu.kept,
                )
            });
        }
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
        match (&mut self.world.details, desc.filter(|d| !d.is_empty())) {
            (Some(details), Some(desc)) => {
                details.replace(&gpu.device, &gpu.queue, gpu.features, pack, desc)?
            }
            (_, None) => self.world.details = None,
            (None, Some(desc)) => {
                self.world.details = crate::details::DetailsGpu::new(
                    &gpu.device,
                    &gpu.queue,
                    gpu.features,
                    pack,
                    desc,
                    &self.bindings.layout,
                    &gpu.kept,
                )?
            }
        }
        Ok(())
    }

    /// Loads the textures effect draws refer to by position (pack entry names).
    pub fn load_effect_textures(&mut self, pack: &canopy_assets::Pack, names: &[String]) {
        self.effects.load_textures(pack, names);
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
        self.effects.load_textures_of(pack, names, wanted);
    }

    /// The effect graph programs steps refer to by position (D113); each compiles the
    /// first time an effect runs it.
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
            self.lights.dirty = true;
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

    /// Rebuilds the frame bind groups after a texture or buffer they hold changed.
    fn rebind_frame(&mut self, gpu: &Gpu) {
        let device = &gpu.device;
        self.frames
            .rebind(device, &self.bindings, &self.shadow_view, &self.fog.view);
        if let Some(minimap) = &mut self.minimap {
            minimap.rebind(device, &self.fog.view);
        }
        if let Some((portrait, group)) = &mut self.portrait {
            *group = self.bindings.group(
                device,
                "portrait frame",
                &portrait.frame_buffer,
                None,
                &self.fog.view,
            );
        }
    }

    /// The fog of war on the GPU.
    pub fn fog(&self) -> &FogGpu {
        &self.fog
    }

    /// Bakes the minimap's overview of `area` (x, z of a square's corner and its side, in
    /// cells: the playable area's square) on a map of `map_size` cells into a
    /// `pixels`-square image: the world seen straight down. Call after `load_world`, before
    /// any live models or effects are set (they would be baked in). The HUD then shows
    /// [`Renderer::minimap_view`].
    pub fn bake_minimap(&mut self, gpu: &Gpu, map_size: u32, area: [f32; 3], pixels: u32) {
        let _span = tracing::info_span!("bake_minimap").entered();
        let (quality, size) = (self.quality, self.output_size);
        self.mode = Mode::Overview;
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
        self.render(gpu, &camera, OVERVIEW_SECONDS, &view, None);
        self.mode = Mode::Play;
        self.resize(gpu, size);
        let mut minimap = MinimapGpu::new(&gpu.device, pixels, view, &self.fog.view);
        let size = map_size.max(1) as f32;
        minimap.area = [area[0] / size, area[1] / size, area[2] / size];
        self.minimap = Some(minimap);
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

    /// The minimap's texture, once baked (to read back).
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
                "portrait frame",
                &portrait.frame_buffer,
                None,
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

    /// The portrait's texture, once a subject was set (to read back).
    pub fn portrait_texture(&self) -> Option<&wgpu::Texture> {
        self.portrait.as_ref().map(|(p, _)| p.texture())
    }

    /// The units giant canopy models open around this frame (old `cutawaySubjects`):
    /// the viewer's observed, living units; none during a saved-camera shot.
    pub fn set_cutaway(
        &mut self,
        subjects: impl IntoIterator<Item = crate::cutaway::CutawaySubject>,
    ) {
        self.cutaway_subjects.clear();
        self.cutaway_subjects.extend(subjects);
    }

    /// The world UI of the next frame (ground marks and the overlay).
    pub fn set_world_ui(&mut self, frame: &mut WorldUiFrame) {
        if !frame.lights.is_empty() || !self.world_ui_frame.lights.is_empty() {
            self.lights.dirty = true;
        }
        std::mem::swap(&mut self.world_ui_frame, frame);
    }

    /// The world UI's label glyphs (R8) and badge icons (sRGB RGBA8).
    pub fn set_world_ui_atlases(&mut self, gpu: &Gpu, glyphs: &AtlasImage, icons: &AtlasImage) {
        self.world_ui
            .set_atlases(&gpu.device, &gpu.queue, glyphs, icons);
    }

    /// The installed world's water, when it has any.
    pub fn water(&self) -> Option<&WaterGpu> {
        self.world.water.as_ref()
    }

    /// The installed world's placed models.
    pub fn statics(&self) -> Option<&StaticsGpu> {
        self.world.statics.as_ref()
    }

    pub fn statics_mut(&mut self) -> Option<&mut StaticsGpu> {
        self.world.statics.as_mut()
    }

    /// The installed world's live models.
    pub fn actors(&self) -> Option<&ActorsGpu> {
        self.world.actors.as_ref()
    }

    /// Loads live models listed after those already loaded (the list only grows).
    pub fn sync_actor_models(&mut self, gpu: &Gpu, pack: &canopy_assets::Pack, names: &[String]) {
        if let Some(actors) = &mut self.world.actors {
            actors.sync_models(&gpu.device, &gpu.queue, pack, names);
        }
    }

    /// The live models of the next frame.
    pub fn set_actors(&mut self, instances: &[ActorInstance]) {
        if let Some(actors) = &mut self.world.actors {
            actors.set_instances(instances);
        }
    }

    /// The joint palettes posed instances point into (ragdolls, D114).
    pub fn set_posed(&mut self, matrices: &[canopy_assets::Matrix3x4]) {
        if let Some(actors) = &mut self.world.actors {
            actors.set_posed(matrices);
        }
    }

    /// The building foundations of the live scene (D44); only a changed list costs
    /// anything.
    pub fn set_foundations(&mut self, gpu: &Gpu, list: &[crate::terrain::foundations::Foundation]) {
        if let Some(terrain) = &mut self.world.terrain {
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
        match &mut self.world.terrain {
            Some(terrain) => terrain.set_ground(&gpu.device, &gpu.queue, gpu.features, pack, looks),
            None => Ok(()),
        }
    }

    /// The installed world's terrain.
    pub fn terrain(&self) -> Option<&TerrainGpu> {
        self.world.terrain.as_ref()
    }

    /// Bytes of GPU memory in use: world, effects, the minimap, targets, post effects and
    /// the shadow map.
    pub fn gpu_bytes(&self) -> u64 {
        let shadow = u64::from(self.shadow_resolution).pow(2) * 4;
        let minimap = self
            .minimap
            .as_ref()
            .map_or(0, |m| u64::from(m.size).pow(2) * 8);
        self.world.bytes()
            + self.effects.bytes
            + minimap
            + self.model_texture_stats().1
            + self.targets.bytes()
            + self.post.bytes
            + shadow
    }

    /// The world's model textures: how many are resident and their bytes (each once,
    /// however many models and materials share it).
    pub fn model_texture_stats(&self) -> (usize, u64) {
        self.world
            .textures
            .as_ref()
            .map_or((0, 0), |t| (t.len(), t.bytes()))
    }

    pub fn resize(&mut self, gpu: &Gpu, size: [u32; 2]) {
        if size == self.output_size || size[0] == 0 || size[1] == 0 {
            return;
        }
        self.output_size = size;
        self.make_targets(gpu, self.quality.scene_size(size));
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
        if self.mode.look().light_bake {
            self.run_light_bake(gpu);
        }
        let start = Instant::now();
        let device = &gpu.device;
        // Buffer writes go through the reused staging belt (upload.rs).
        let mut belt = self
            .belt
            .take()
            .unwrap_or_else(|| wgpu::util::StagingBelt::new(device.clone(), crate::upload::CHUNK));
        let uploads = crate::upload::Uploads::new(device, &gpu.queue, &mut belt);
        // A sampled frame is measured by timestamps when the device has them (results a
        // few frames late, never waited for), else from submit to idle.
        let sample = std::mem::take(&mut self.sample_gpu_time);
        if let Some(timer) = &mut self.timer {
            timer.begin_frame(self.pass_timing || sample);
        }
        let plan = self.prepare_frame(gpu, &uploads, camera, seconds, report);
        let mut encoder = self.record_passes(gpu, &uploads, camera, output, &plan, report);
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
