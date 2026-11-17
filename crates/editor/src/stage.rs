//! The viewport (docs/editor.md): the game renderer draws a scene into a texture sized to
//! the panel, and egui shows it. One renderer serves whichever viewport shows: one model on
//! the zinc stage (the open element's look) turned with an orbit camera, a map's scene, or
//! an ability encounter's live scene (its presentations interpolated, effects and health
//! bars as the game draws them).

use canopy_assets::Pack;
use canopy_render::{CameraView, Gpu, Renderer, World, actors::ActorInstance};
use canopy_scene::effects::frame::EffectEvaluator;
use glam::{Mat4, Vec3};
use std::path::Path;
use std::sync::Arc;

/// The zinc stage behind previews (`#18181b`, linear).
const STAGE: Vec3 = Vec3::new(0.0091, 0.0091, 0.0109);
const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;
/// The same texels as egui samples them (gamma-encoded, not decoded).
const SHOWN: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
/// The map cameras' far plane reaches at least this far (the game's close cameras' own),
/// so the forest's painted backdrop stands where it would in the game.
const STAGE_FAR: f32 = 1600.0;

/// What a viewport wants drawn this frame.
#[derive(Debug, Clone, PartialEq)]
pub struct Shot {
    /// The model's pack entry.
    pub model: String,
    /// Its uniform scale (the element's look).
    pub scale: f32,
    /// Physical pixels.
    pub size: [u32; 2],
    pub orbit: Orbit,
    /// The animation clip playing (its index in the model and its length), or the rest
    /// pose.
    pub clip: Option<(u16, f32)>,
}

/// An orbit camera around the model: angles in radians, distance in model heights.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Orbit {
    pub yaw: f32,
    pub pitch: f32,
    pub distance: f32,
}

impl Default for Orbit {
    fn default() -> Self {
        Self {
            yaw: 0.6,
            pitch: 0.45,
            distance: 2.4,
        }
    }
}

/// Models a model viewport keeps loaded: those shown before load again for nothing.
const MODELS_KEPT: usize = 24;

/// What the stage has loaded: models (each with its height), a map's scene (its map and
/// version), or an encounter's ground (its version).
#[derive(Debug, Clone, PartialEq)]
enum Loaded {
    Models(Vec<(String, f32)>),
    Scene(String, u64),
    Encounter(u64),
}

/// An ability encounter to draw this frame (`crate::encounter`).
#[derive(Clone)]
pub struct EncounterShot {
    /// The ground and the version it was built at.
    pub scene: Arc<canopy_scene::MapScene>,
    pub version: u64,
    /// The light: `None` for the zinc stage's, else a biome's.
    pub biome: Option<String>,
    pub effects: Arc<canopy_assets::EffectTable>,
    /// The encounter's content (the health bars' badge icons).
    pub content: Arc<canopy_content::Content>,
    /// The two presentations around the shown moment, `a` older; `t` blends them.
    pub a: Option<Arc<canopy_scene::live::Presentation>>,
    pub b: Arc<canopy_scene::live::Presentation>,
    pub t: f32,
    pub eye: Vec3,
    pub target: Vec3,
    /// Health bars, the selected caster, the aim while choosing a target.
    pub ui: canopy_scene::world_ui::WorldUiInput,
    pub size: [u32; 2],
}

/// The encounter's live drawing state (the game's `LiveScene`, cut down).
#[derive(Default)]
struct Live {
    /// The effect table the evaluator reads, and the evaluator.
    evaluator: Option<(Arc<canopy_assets::EffectTable>, EffectEvaluator)>,
    effects: canopy_render::effects::EffectFrame,
    instances: Vec<ActorInstance>,
    /// Joint palettes of falling bodies (D114).
    posed: Vec<canopy_assets::Matrix3x4>,
    /// The models the renderer has, in the presenter's order.
    models: Arc<Vec<String>>,
    world_ui: Option<canopy_scene::world_ui::WorldUi>,
    world_ui_frame: canopy_render::world_ui::WorldUiFrame,
}

/// What the view draws over a map's scene this frame.
#[derive(Debug, Clone, Default)]
pub struct Overlay {
    /// Actors (by their index in the scene) standing elsewhere: a drag under way.
    pub moved: Vec<(usize, glam::Vec3)>,
    /// The ghost of what Place would put down: where (model space to world), its owner's
    /// colour, and whether it may stand there.
    pub ghost: Option<(glam::Mat4, Option<[f32; 3]>, bool)>,
    /// The walk's stand-in (D180).
    pub walker: Option<Walker>,
}

/// The walk's stand-in as drawn: its model (pack entry), where it stands, its owner's
/// colour and its blended clips.
#[derive(Debug, Clone)]
pub struct Walker {
    pub model: String,
    pub transform: glam::Mat4,
    pub owner: Option<[f32; 3]>,
    pub poses: canopy_scene::animation::Poses,
}

/// One picture of a scene in a light of its own (the atmosphere workbench, D124).
#[derive(Debug, Clone, PartialEq)]
pub struct Pane {
    pub light: Arc<SceneLight>,
    pub hour: f32,
    pub weather: canopy_render::environment::Weather,
}

/// A map's ground details newer than its scene's (a Detail stroke under way), by a
/// version of their own: the stage swaps them alone.
pub type Details = (u64, Arc<Option<canopy_render::details::DetailsDesc>>);

/// A map's scene to draw this frame.
#[derive(Clone)]
pub struct SceneShot {
    pub root: String,
    pub scene: Arc<crate::map::Scene>,
    pub camera: crate::map::Camera,
    /// Ground height under the camera's focus.
    pub ground: f32,
    /// Physical pixels (of each pane when there are panes).
    pub size: [u32; 2],
    pub overlay: Overlay,
    /// Pictures in lights of their own, each `size`: the first into the stage's texture,
    /// the others into [`Stage::pane_textures`]. None: one picture in the map's light.
    pub panes: Vec<Pane>,
    /// Read the first pane back for the scopes and the eyedropper.
    pub read: bool,
    /// A reference picture laid over the picture (one pane only).
    pub reference: Option<crate::reference_overlay::Overlay>,
    /// The ground details to draw in the scene's place.
    pub details: Option<Details>,
    /// The biome's ground layers as the Ground textures window has them (D171).
    pub ground_look: Option<Arc<crate::ground::Shot>>,
    /// Look through this camera instead of `camera`: the walk's (D180).
    pub close: Option<CameraView>,
}

/// A pane's picture read back: RGBA8, display values.
#[derive(Debug, Clone, Default)]
pub struct Readback {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

/// A look to light a stage with: the lighting configuration and a composed biome.
#[derive(Debug, Clone, PartialEq)]
pub struct SceneLight {
    pub lighting: canopy_render::environment::LightingConfig,
    pub biome: canopy_render::environment::BiomeConfig,
}

/// Which light a stage draws in.
#[derive(Clone, Copy)]
pub enum Light<'a> {
    /// The zinc stage's.
    Stage,
    /// A biome's under its default atmosphere.
    Biome(&'a str),
    /// A look as given (a map's, an atmosphere being edited).
    Look(&'a Arc<SceneLight>),
}

pub struct Stage {
    renderer: Renderer,
    pack: Arc<Pack>,
    data: std::path::PathBuf,
    /// The zinc stage's lighting, and which lighting the renderer has ("stage" or a biome).
    stage_environment: canopy_render::Environment,
    environment: String,
    /// The look last lit by [`Light::Look`], with its hour and weather.
    lit: Option<(Arc<SceneLight>, f32, canopy_render::environment::Weather)>,
    /// Targets of the panes after the first, with their egui textures.
    panes: Vec<(
        wgpu::Texture,
        wgpu::TextureView,
        wgpu::TextureView,
        egui::TextureId,
    )>,
    /// What the first pane showed when it was last read back.
    pub readback: Option<Readback>,
    target: wgpu::Texture,
    /// The renderer draws through the sRGB view; egui samples the same texels through
    /// `shown`, a plain `Rgba8Unorm` view, as egui-wgpu expects of native textures (it
    /// treats what it samples as gamma-encoded: through the sRGB view the picture showed
    /// decoded, far too dark).
    view: wgpu::TextureView,
    shown: wgpu::TextureView,
    size: [u32; 2],
    loaded: Option<Loaded>,
    /// The map world last loaded (`Loaded::Scene`): a new one that differs in its
    /// blockout alone swaps just that.
    world: Option<Arc<crate::map::Built>>,
    /// A map world uploading on another thread (its rock bake costs seconds on a large
    /// map), the one loaded drawn until it is in.
    uploading: Option<Upload>,
    /// The live models loaded for a map scene, in the order the renderer has them: a
    /// scene's own indices are mapped to these, so a new model only joins them.
    models: Vec<String>,
    /// The scene's actors with their models mapped (reused frame to frame).
    actors: Vec<ActorInstance>,
    /// The version of the details drawn in the loaded scene's place ([`Details`]).
    details_shown: Option<u64>,
    /// The world and the version of the ground layers last given its terrain (D171).
    ground_shown: Option<(Option<Loaded>, u64)>,
    texture: Option<egui::TextureId>,
    started: std::time::Instant,
    live: Live,
    /// The reference overlay's pass, made when first needed.
    composite: Option<crate::reference_overlay::Composite>,
}

/// A map world uploading on another thread.
struct Upload {
    loaded: Loaded,
    world: Arc<crate::map::Built>,
    done: std::sync::mpsc::Receiver<Result<canopy_render::WorldUpload, String>>,
}

/// Whether `next` differs from `last` in its blockout alone (a map's block view while its
/// blocks are edited): neither has terrain, water, forest or dressing, and their statics,
/// glows, lights and models are the same.
fn blockout_only(last: &World, next: &World) -> bool {
    let bare = |w: &World| {
        w.terrain.is_none() && w.water.is_none() && w.forest.is_none() && w.dressing.is_none()
    };
    bare(last)
        && bare(next)
        && last.statics == next.statics
        && last.glows == next.glows
        && last.point_lights == next.point_lights
        && last.actor_models == next.actor_models
}

fn target(gpu: &Gpu, size: [u32; 2]) -> (wgpu::Texture, wgpu::TextureView, wgpu::TextureView) {
    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("editor viewport"),
        size: wgpu::Extent3d {
            width: size[0],
            height: size[1],
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[SHOWN],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let shown = texture.create_view(&wgpu::TextureViewDescriptor {
        format: Some(SHOWN),
        ..Default::default()
    });
    (texture, view, shown)
}

impl Stage {
    /// A stage for the data folder `data` (its cooked pack and lighting).
    pub fn new(gpu: &Gpu, data: &Path) -> Result<Self, String> {
        let pack_path =
            canopy_assets::find_pack(data).ok_or("no cooked asset pack (run `just cook`)")?;
        let pack = Arc::new(Pack::open(&pack_path).map_err(|e| e.to_string())?);
        let look = canopy_scene::Look::load(data, canopy_content::map::BIOMES[0])
            .map_err(|e| e.to_string())?;
        let mut environment = canopy_render::Environment::new(&look.lighting, &look.biome, 12.0);
        environment.lighting.background = STAGE;
        let size = [256, 256];
        let renderer = Renderer::new(gpu, FORMAT, size, environment.clone());
        let (target, view, shown) = target(gpu, size);
        Ok(Self {
            renderer,
            pack,
            data: data.to_path_buf(),
            stage_environment: environment,
            environment: "stage".into(),
            lit: None,
            panes: Vec::new(),
            readback: None,
            target,
            view,
            shown,
            size,
            loaded: None,
            world: None,
            uploading: None,
            models: Vec::new(),
            actors: Vec::new(),
            details_shown: None,
            ground_shown: None,
            texture: None,
            started: std::time::Instant::now(),
            live: Live::default(),
            composite: None,
        })
    }

    /// The picture of the last [`Stage::draw`], for egui.
    pub fn texture(&self) -> Option<egui::TextureId> {
        self.texture
    }

    /// The pictures of the panes after the first, for egui.
    pub fn pane_textures(&self) -> Vec<egui::TextureId> {
        self.panes.iter().map(|p| p.3).collect()
    }

    /// Keeps `count` pane targets of the stage's size.
    fn fit_panes(&mut self, gpu: &Gpu, egui: &mut egui_wgpu::Renderer, count: usize) {
        let size = self.size;
        let stale = self.panes.first().is_some_and(|p| {
            let s = p.0.size();
            [s.width, s.height] != size
        });
        if stale {
            for (_, _, _, id) in self.panes.drain(..) {
                egui.free_texture(&id);
            }
        }
        while self.panes.len() > count {
            if let Some((_, _, _, id)) = self.panes.pop() {
                egui.free_texture(&id);
            }
        }
        while self.panes.len() < count {
            let (texture, view, shown) = target(gpu, size);
            let id = egui.register_native_texture(&gpu.device, &shown, wgpu::FilterMode::Linear);
            self.panes.push((texture, view, shown, id));
        }
    }

    /// Reads the stage's own target back (the first pane).
    fn read_back(&mut self, gpu: &Gpu) {
        let capture = canopy_render::capture::Capture::new(&gpu.device, self.size[0], self.size[1]);
        let mut encoder = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("editor pane readback"),
            });
        capture.copy_from(&mut encoder, &self.target);
        gpu.queue.submit([encoder.finish()]);
        match capture.read(&gpu.device) {
            Ok(pixels) => {
                self.readback = Some(Readback {
                    width: self.size[0],
                    height: self.size[1],
                    pixels,
                })
            }
            Err(error) => tracing::warn!(%error, "editor: pane readback"),
        }
    }

    /// Sizes the target and the egui texture to `size`.
    fn fit(&mut self, gpu: &Gpu, egui: &mut egui_wgpu::Renderer, size: [u32; 2]) -> [u32; 2] {
        let size = [size[0].clamp(16, 4096), size[1].clamp(16, 4096)];
        if size != self.size || self.texture.is_none() {
            self.size = size;
            (self.target, self.view, self.shown) = target(gpu, size);
            self.renderer.resize(gpu, size);
            match self.texture {
                Some(id) => egui.update_egui_texture_from_wgpu_texture(
                    &gpu.device,
                    &self.shown,
                    wgpu::FilterMode::Linear,
                    id,
                ),
                None => {
                    self.texture = Some(egui.register_native_texture(
                        &gpu.device,
                        &self.shown,
                        wgpu::FilterMode::Linear,
                    ))
                }
            }
        }
        size
    }

    /// Draws a map's scene in its biome's light.
    pub fn draw_scene(&mut self, gpu: &Gpu, egui: &mut egui_wgpu::Renderer, shot: &SceneShot) {
        let size = self.fit(gpu, egui, shot.size);
        self.leave_encounter();
        let scene = &shot.scene;
        if shot.panes.is_empty() {
            self.light(gpu, Light::Look(&scene.light), scene.hour, scene.weather);
        }
        self.load_scene(gpu, shot);
        // The biome's ground layers as the Ground textures window has them (D171): given
        // the terrain shown whenever they or the world change.
        if let Some(ground) = &shot.ground_look {
            let key = (self.loaded.clone(), ground.version);
            if self.ground_shown.as_ref() != Some(&key) {
                if let Err(error) = self.renderer.set_ground(gpu, &self.pack, &ground.looks) {
                    tracing::warn!(%error, map = %shot.root, "editor: ground textures");
                }
                self.ground_shown = Some(key);
            }
        }
        if let Some((version, details)) = &shot.details
            && self.details_shown != Some(*version)
        {
            let details = details.as_ref().as_ref();
            if let Err(error) = self.renderer.set_details(gpu, &self.pack, details) {
                tracing::warn!(%error, map = %shot.root, "editor: ground details");
            }
            self.details_shown = Some(*version);
        }
        // The scene's models, mapped to those loaded (a new one joins them).
        let mut joined = false;
        let mapped: Vec<u32> = scene
            .models
            .iter()
            .map(|m| match self.models.iter().position(|l| l == m) {
                Some(i) => i as u32,
                None => {
                    self.models.push(m.clone());
                    joined = true;
                    (self.models.len() - 1) as u32
                }
            })
            .collect();
        let walker = shot.overlay.walker.as_ref().map(|w| {
            let index = match self.models.iter().position(|l| *l == w.model) {
                Some(i) => i as u32,
                None => {
                    self.models.push(w.model.clone());
                    joined = true;
                    (self.models.len() - 1) as u32
                }
            };
            (index, w)
        });
        if joined {
            self.renderer
                .sync_actor_models(gpu, &self.pack, &self.models);
        }
        let model = |i: u32| mapped.get(i as usize).copied().unwrap_or(0);
        self.actors.clear();
        self.actors
            .extend(scene.actors.iter().map(|&a| ActorInstance {
                model: model(a.model),
                ..a
            }));
        for &(i, at) in &shot.overlay.moved {
            if let Some(actor) = self.actors.get_mut(i) {
                actor.transform.w_axis = at.extend(1.0);
            }
        }
        if let (Some((ghost_model, _)), Some((transform, owner, fits))) =
            (scene.ghost, shot.overlay.ghost)
        {
            let mut ghost =
                canopy_render::actors::ActorInstance::rest(model(ghost_model), transform);
            ghost.owner_color = owner;
            ghost.opacity = 0.6;
            // Red where it may not stand.
            if !fits {
                ghost.tint = [1.0, 0.35, 0.3, 1.0];
            }
            self.actors.push(ghost);
        }
        // The walk's stand-in, posed by its clips (D180).
        if let Some((index, w)) = walker {
            let mut actor = ActorInstance::rest(index, w.transform);
            actor.owner_color = w.owner;
            actor.poses = w.poses.poses;
            actor.pose_count = w.poses.count;
            self.actors.push(actor);
        }
        self.renderer.set_actors(&self.actors);
        let (eye, target) = shot.camera.eye_target(shot.ground);
        let distance = shot.camera.distance.max(1.0);
        let aspect = size[0] as f32 / size[1].max(1) as f32;
        let camera = shot.close.unwrap_or_else(|| {
            CameraView::look_at(
                eye,
                target,
                shot.camera.fov_y(aspect),
                aspect,
                distance * 0.02,
                (distance * 6.0).max(STAGE_FAR),
            )
        });
        let seconds = self.started.elapsed().as_secs_f32();
        if shot.panes.is_empty() {
            self.fit_panes(gpu, egui, 0);
            self.renderer
                .render(gpu, &camera, seconds, &self.view, None);
            if let Some(overlay) = &shot.reference {
                self.composite
                    .get_or_insert_with(|| {
                        crate::reference_overlay::Composite::new(&gpu.device, SHOWN)
                    })
                    .apply(gpu, &self.target, &self.shown, self.size, overlay);
            }
            return;
        }
        self.fit_panes(gpu, egui, shot.panes.len() - 1);
        for (i, pane) in shot.panes.iter().enumerate() {
            self.light(gpu, Light::Look(&pane.light), pane.hour, pane.weather);
            let view = if i == 0 {
                &self.view
            } else {
                &self.panes[i - 1].1
            };
            self.renderer.render(gpu, &camera, seconds, view, None);
        }
        if shot.read {
            self.read_back(gpu);
        }
    }

    /// Loads the scene's world when it is not the one loaded: its blockout alone when only
    /// that changed, a world without ground here (it is cheap), else on another thread,
    /// the world loaded drawn until the new one is in.
    fn load_scene(&mut self, gpu: &Gpu, shot: &SceneShot) {
        let built = &shot.scene.built;
        let wanted = Loaded::Scene(shot.root.clone(), built.id);
        if let Some(upload) = &self.uploading {
            match upload.done.try_recv() {
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
                done => {
                    let upload = self.uploading.take().expect("an upload in flight");
                    match done {
                        Ok(Ok(world)) => {
                            self.renderer.install_world(gpu, world);
                            self.loaded = Some(upload.loaded);
                            self.world = Some(upload.world);
                            self.models.clear();
                            self.details_shown = None;
                        }
                        Ok(Err(error)) => {
                            tracing::warn!(%error, map = %shot.root, "editor: map scene")
                        }
                        Err(_) => {
                            tracing::warn!(map = %shot.root, "editor: map scene upload stopped")
                        }
                    }
                }
            }
        }
        if self.loaded.as_ref() == Some(&wanted) {
            return;
        }
        let same_map = matches!(&self.loaded, Some(Loaded::Scene(root, _)) if *root == shot.root);
        if same_map
            && let Some(last) = &self.world
            && blockout_only(&last.world, &built.world)
        {
            self.renderer
                .set_blockout(gpu, built.world.blockout.as_ref());
        } else if built.world.terrain.is_some() {
            // One upload at a time: a newer world follows the one in flight.
            if self.uploading.is_none() {
                let uploader = self.renderer.uploader(gpu);
                let environment = self.renderer.environment().clone();
                let (pack, world) = (self.pack.clone(), built.clone());
                let (send, done) = std::sync::mpsc::channel();
                let failed = send.clone();
                let spawned = std::thread::Builder::new()
                    .name("editor-upload".into())
                    .spawn(move || {
                        let built = uploader.build(&pack, &world.world, &environment);
                        let _ = send.send(built.map_err(|e| format!("{e:#}")));
                    });
                if let Err(error) = spawned {
                    let _ = failed.send(Err(error.to_string()));
                }
                self.uploading = Some(Upload {
                    loaded: wanted,
                    world: built.clone(),
                    done,
                });
            }
            return;
        } else {
            if let Err(error) = self.renderer.load_world(gpu, &self.pack, &built.world) {
                tracing::warn!(%error, map = %shot.root, "editor: map scene");
            }
            self.models.clear();
        }
        self.loaded = Some(wanted);
        self.world = Some(built.clone());
        self.details_shown = None;
    }

    /// Whether a map world is uploading.
    pub fn uploading(&self) -> bool {
        self.uploading.is_some()
    }

    /// Clears what only an encounter draws (health bars) when another scene follows it.
    fn leave_encounter(&mut self) {
        if matches!(self.loaded, Some(Loaded::Encounter(_))) {
            self.renderer
                .set_world_ui(&mut canopy_render::world_ui::WorldUiFrame::default());
            self.loaded = None;
        }
    }

    /// Lights the stage with `light` at `hour` under `weather`.
    pub fn light(
        &mut self,
        gpu: &Gpu,
        light: Light,
        hour: f32,
        weather: canopy_render::environment::Weather,
    ) {
        let biome = match light {
            Light::Stage => {
                if self.environment != "stage" {
                    self.renderer
                        .set_environment(gpu, self.stage_environment.clone());
                    self.environment = "stage".into();
                }
                return;
            }
            Light::Look(look) => {
                let lit = self.environment == "look"
                    && self.lit.as_ref().is_some_and(|(l, _, w)| {
                        (Arc::ptr_eq(l, look) || **l == **look) && *w == weather
                    });
                let same = lit && self.lit.as_ref().is_some_and(|(_, h, _)| *h == hour);
                if lit && !same {
                    // The same look at another hour: only the light changes.
                    let mut light = canopy_render::environment::Lighting::resolve(
                        &look.lighting,
                        &look.biome,
                        hour,
                    );
                    weather.light(&mut light);
                    weather.grade(&mut light.grade);
                    self.renderer.set_lighting(light);
                    self.lit = Some((look.clone(), hour, weather));
                } else if !same {
                    let environment =
                        canopy_render::Environment::new(&look.lighting, &look.biome, hour)
                            .with_weather(weather);
                    self.renderer.set_environment(gpu, environment);
                    self.environment = "look".into();
                    self.lit = Some((look.clone(), hour, weather));
                }
                return;
            }
            Light::Biome(biome) => biome,
        };
        let key = format!("{biome}@{hour}@{weather:?}");
        if self.environment == key {
            return;
        }
        match canopy_scene::Look::load(&self.data, biome) {
            Ok(look) => {
                let environment =
                    canopy_render::Environment::new(&look.lighting, &look.biome, hour)
                        .with_weather(weather);
                self.renderer.set_environment(gpu, environment);
                self.environment = key;
            }
            Err(error) => tracing::warn!(%error, %biome, "editor: biome lighting"),
        }
    }

    /// Draws an ability encounter: its ground, its units and effects between the two
    /// presentations, health bars and the aim.
    pub fn draw_encounter(
        &mut self,
        gpu: &Gpu,
        egui: &mut egui_wgpu::Renderer,
        shot: &EncounterShot,
    ) {
        let size = self.fit(gpu, egui, shot.size);
        let hour = shot.scene.hour;
        self.light(
            gpu,
            shot.biome.as_deref().map_or(Light::Stage, Light::Biome),
            hour,
            canopy_render::environment::Weather::Clear,
        );
        let b = &shot.b;
        let live = &mut self.live;
        // A new presenter may list its models in another order: the world loads again. One
        // that lists fewer in the same order (a take starting again) finds them loaded.
        let loaded = Loaded::Encounter(shot.version);
        let fits = b.models.starts_with(&live.models) || live.models.starts_with(&b.models);
        if self.loaded.as_ref() != Some(&loaded) || !fits {
            let mut world = shot.scene.world.clone();
            world.actor_models = b.models.to_vec();
            if let Err(error) = self.renderer.load_world(gpu, &self.pack, &world) {
                tracing::warn!(%error, "editor: encounter scene");
            }
            live.models = b.models.clone();
            self.loaded = Some(loaded);
        } else if b.models.len() > live.models.len() {
            self.renderer.sync_actor_models(gpu, &self.pack, &b.models);
            live.models = b.models.clone();
        }
        if live
            .evaluator
            .as_ref()
            .is_none_or(|(table, _)| !Arc::ptr_eq(table, &shot.effects))
        {
            let evaluator = EffectEvaluator::new(shot.effects.clone());
            self.renderer
                .load_effect_textures(gpu, &self.pack, evaluator.textures());
            self.renderer.load_effect_curves(gpu, evaluator.curves());
            self.renderer
                .load_effect_programs(&evaluator.graph_programs());
            live.evaluator = Some((shot.effects.clone(), evaluator));
        }
        let a = shot.a.as_deref();
        canopy_scene::interpolate::interpolate(a, b, shot.t, &mut live.instances, &mut live.posed);
        let tick = match a {
            Some(a) => f64::from(a.tick) + f64::from(shot.t) * f64::from(b.tick - a.tick),
            None => f64::from(b.tick),
        };
        if let Some((_, evaluator)) = &mut live.evaluator {
            evaluator.frame(
                a.map(|a| &a.effects),
                &b.effects,
                shot.t,
                tick,
                Some(shot.eye),
                &mut live.effects,
                &mut live.instances,
            );
            self.renderer.set_effects(&mut live.effects);
        }
        self.renderer.set_actors(&live.instances);
        self.renderer.set_posed(&live.posed);
        let distance = shot.eye.distance(shot.target).max(1.0);
        let aspect = size[0] as f32 / size[1].max(1) as f32;
        let camera = CameraView::look_at(
            shot.eye,
            shot.target,
            crate::map::view::FOV,
            aspect,
            distance * 0.02,
            (distance * 12.0).max(STAGE_FAR),
        );
        let seconds = self.started.elapsed().as_secs_f32();
        // Health bars and circles where the frame draws the units.
        let ui = live.world_ui.get_or_insert_with(|| {
            canopy_scene::world_ui::WorldUi::new(
                &self.data,
                Some(&self.pack),
                &shot.content,
                shot.scene.colors.clone(),
            )
        });
        if ui.atlases_dirty {
            let (glyphs, icons) = ui.atlases(shot.ui.scale);
            self.renderer.set_world_ui_atlases(gpu, glyphs, icons);
        }
        let instances = &live.instances;
        let position = |key: u64| {
            b.actors
                .binary_search_by_key(&key, |a| a.key)
                .ok()
                .and_then(|i| instances.get(i))
                .map(|x| x.transform.w_axis.truncate())
        };
        ui.build(
            &b.bodies,
            &position,
            &shot.ui,
            &camera,
            self.renderer.size(),
            &shot.scene.water_field(),
            seconds,
            &mut live.world_ui_frame,
        );
        if ui.atlases_dirty {
            let (glyphs, icons) = ui.atlases(shot.ui.scale);
            self.renderer.set_world_ui_atlases(gpu, glyphs, icons);
        }
        self.renderer.set_world_ui(&mut live.world_ui_frame);
        self.renderer
            .render(gpu, &camera, seconds, &self.view, None);
    }

    /// Draws `shot` into the viewport's texture.
    pub fn draw(&mut self, gpu: &Gpu, egui: &mut egui_wgpu::Renderer, shot: &Shot) {
        let size = self.fit(gpu, egui, shot.size);
        self.leave_encounter();
        self.light(
            gpu,
            Light::Stage,
            12.0,
            canopy_render::environment::Weather::Clear,
        );
        let kept = match &self.loaded {
            Some(Loaded::Models(models)) => models.iter().position(|(m, _)| *m == shot.model),
            _ => None,
        };
        // A model not shown yet joins those loaded (its world stays), up to a few.
        let joins = match &mut self.loaded {
            Some(Loaded::Models(models)) if kept.is_none() && models.len() < MODELS_KEPT => {
                let height =
                    canopy_scene::models::ModelInfo::read(&self.pack, &shot.model).height();
                models.push((shot.model.clone(), height.max(0.1)));
                let names: Vec<String> = models.iter().map(|(m, _)| m.clone()).collect();
                self.renderer.sync_actor_models(gpu, &self.pack, &names);
                true
            }
            _ => false,
        };
        if kept.is_none() && !joins {
            let world = World {
                terrain: None,
                statics: Vec::new(),
                glows: Default::default(),
                point_lights: Vec::new(),
                actor_models: vec![shot.model.clone()],
                water: None,
                water_textures: Default::default(),
                forest: None,
                blockout: None,
                dressing: None,
                details: None,
            };
            if let Err(error) = self.renderer.load_world(gpu, &self.pack, &world) {
                tracing::warn!(%error, model = %shot.model, "editor: viewport model");
            }
            let height = canopy_scene::models::ModelInfo::read(&self.pack, &shot.model).height();
            self.loaded = Some(Loaded::Models(vec![(shot.model.clone(), height.max(0.1))]));
        }
        let (index, height) = match &self.loaded {
            Some(Loaded::Models(models)) => models
                .iter()
                .position(|(m, _)| *m == shot.model)
                .map_or((0, 1.0), |i| (i, models[i].1)),
            _ => (0, 1.0),
        };
        let height = height * shot.scale;
        let mut actor =
            ActorInstance::rest(index as u32, Mat4::from_scale(Vec3::splat(shot.scale)));
        if let Some((clip, duration)) = shot.clip {
            actor.poses[0] = canopy_render::actors::Pose {
                clip,
                time: self.started.elapsed().as_secs_f32() % duration.max(0.05),
                weight: 1.0,
            };
            actor.pose_count = 1;
        }
        self.renderer.set_actors(&[actor]);
        let target = Vec3::new(0.0, height * 0.45, 0.0);
        let o = shot.orbit;
        let distance = height.max(0.5) * o.distance;
        let eye = target
            + distance
                * Vec3::new(
                    o.yaw.sin() * o.pitch.cos(),
                    o.pitch.sin(),
                    o.yaw.cos() * o.pitch.cos(),
                );
        let aspect = size[0] as f32 / size[1].max(1) as f32;
        let camera = CameraView::look_at(eye, target, 0.6, aspect, distance * 0.05, distance * 8.0);
        let seconds = self.started.elapsed().as_secs_f32();
        self.renderer
            .render(gpu, &camera, seconds, &self.view, None);
    }
}
