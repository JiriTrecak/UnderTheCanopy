//! The world the renderer draws: its plain description ([`World`]), the GPU parts built from
//! it on any thread ([`WorldUploader`]) and installed whole ([`WorldGpu`]), and the one table
//! of which part draws in which stage of the frame, in which order ([`Stage::parts`]).
//!
//! A part (the terrain, the cliffs, the placed models…) answers every stage through
//! [`WorldPart::draw`]; a new kind of world geometry is a field of [`World`] and of
//! [`WorldGpu`], its build in [`WorldUploader::build`], a [`Part`] and its place in the
//! stages it draws in. What a part prepares each frame differs too much between parts to
//! share a signature and stays in the renderer's frame preparation.

use super::Environment;
use crate::{
    actors::ActorsGpu,
    blockout::{BlockoutGpu, BlockoutMesh},
    details::{DetailsDesc, DetailsGpu},
    dressing::{DressingDesc, DressingGpu},
    material::TextureTable,
    motes::MotesGpu,
    scenery_lights::MapLight,
    statics::{StaticInstance, StaticsGpu},
    terrain::{TerrainDesc, gpu::TerrainGpu},
    water::{WaterDesc, gpu::WaterGpu},
};
use anyhow::Result;
use std::sync::Arc;

/// What is drawn.
#[derive(Debug, Clone, Default)]
pub struct World {
    pub terrain: Option<TerrainDesc>,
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
    pub blockout: Option<BlockoutMesh>,
    /// What the blocks are dressed with: the generated cliffs (D80).
    pub dressing: Option<DressingDesc>,
    /// The ground details the map lays (D133).
    pub details: Option<DetailsDesc>,
}

/// A world's parts on the GPU, installed and dropped whole.
#[derive(Default)]
pub(crate) struct WorldGpu {
    pub terrain: Option<TerrainGpu>,
    pub water: Option<WaterGpu>,
    pub motes: Option<MotesGpu>,
    pub dressing: Option<DressingGpu>,
    pub details: Option<DetailsGpu>,
    pub blockout: Option<BlockoutGpu>,
    pub statics: Option<StaticsGpu>,
    pub actors: Option<ActorsGpu>,
    /// The model textures statics and actors share.
    pub textures: Option<Arc<TextureTable>>,
    /// The world's lights: those in view lead each frame's ([`crate::scenery_lights`]).
    pub map_lights: Vec<MapLight>,
}

/// A part of the world.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Part {
    /// The ground, its wall tops, cliff kit rock, grass and foundations.
    Terrain,
    Blockout,
    /// The generated cliffs (D80).
    Dressing,
    Details,
    /// Placed models.
    Statics,
    /// Live models.
    Actors,
    Water,
    /// The weather.
    Motes,
}

impl Part {
    const ALL: [Self; 8] = [
        Self::Terrain,
        Self::Blockout,
        Self::Dressing,
        Self::Details,
        Self::Statics,
        Self::Actors,
        Self::Water,
        Self::Motes,
    ];
}

/// Where in a frame the world's parts draw.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Stage {
    /// Into the sun's shadow map (a cascade a pass).
    Shadow,
    /// The static scene's depth from the sky for the light bake (D186): no live models.
    Sky,
    /// Into the occlusion prepass (normals and depth), everything opaque the forward pass
    /// shades.
    Occlusion,
    /// The placed models' depth at the start of the forward pass (their sections the
    /// cutaway may open, for its depth-equal shading).
    Prepass,
    /// The opaque scene.
    Opaque,
    /// The water, over the copied scene.
    Water,
    /// Blended models over the scene and the water.
    Blended,
    /// The weather, last.
    Weather,
}

impl Stage {
    /// The parts that draw in this stage, in their order: the forward pass tests depth for
    /// equality against the prepass, and what blends covers what was drawn before it.
    pub fn parts(self) -> &'static [Part] {
        use Part::*;
        match self {
            Self::Shadow => &[Dressing, Terrain, Statics, Actors],
            Self::Sky => &[Dressing, Terrain, Statics],
            Self::Occlusion => &[Statics, Terrain, Dressing, Actors],
            Self::Prepass => &[Statics],
            Self::Opaque => &[Terrain, Blockout, Dressing, Details, Statics, Actors],
            Self::Water => &[Water],
            Self::Blended => &[Statics, Actors],
            Self::Weather => &[Motes],
        }
    }
}

/// What a part's draws take besides their render pass.
pub(crate) struct DrawCtx<'a> {
    /// The frame's group 0.
    pub frame: &'a wgpu::BindGroup,
    /// Some unit opens the canopy scenery this frame ([`crate::cutaway`]).
    pub cutaway: bool,
    /// Metres over a giant's base above which it casts no shadow (D64).
    pub shadow_ceiling: f32,
    /// Drawing the near shadow cascade (only what can reach it).
    pub near_cascade: bool,
}

/// A part of the world as every stage of the frame sees it.
pub(crate) trait WorldPart {
    /// Bytes of GPU memory it holds (model textures apart).
    fn bytes(&self) -> u64;
    /// Records the part's draws of `stage` (none where it does not draw); returns the draw
    /// calls.
    fn draw(&self, stage: Stage, pass: &mut wgpu::RenderPass<'_>, ctx: &DrawCtx<'_>) -> u32;
}

impl WorldGpu {
    fn part(&self, part: Part) -> Option<&dyn WorldPart> {
        match part {
            Part::Terrain => self.terrain.as_ref().map(|p| p as &dyn WorldPart),
            Part::Blockout => self.blockout.as_ref().map(|p| p as &dyn WorldPart),
            Part::Dressing => self.dressing.as_ref().map(|p| p as &dyn WorldPart),
            Part::Details => self.details.as_ref().map(|p| p as &dyn WorldPart),
            Part::Statics => self.statics.as_ref().map(|p| p as &dyn WorldPart),
            Part::Actors => self.actors.as_ref().map(|p| p as &dyn WorldPart),
            Part::Water => self.water.as_ref().map(|p| p as &dyn WorldPart),
            Part::Motes => self.motes.as_ref().map(|p| p as &dyn WorldPart),
        }
    }

    /// Records every part's draws of `stage`, in the stage's order; returns the draw calls.
    pub fn draw(&self, stage: Stage, pass: &mut wgpu::RenderPass<'_>, ctx: &DrawCtx<'_>) -> u32 {
        stage
            .parts()
            .iter()
            .filter_map(|&p| self.part(p))
            .map(|p| p.draw(stage, pass, ctx))
            .sum()
    }

    /// Bytes of GPU memory the parts hold, the model textures apart.
    pub fn bytes(&self) -> u64 {
        Part::ALL
            .iter()
            .filter_map(|&p| self.part(p))
            .map(WorldPart::bytes)
            .sum()
    }
}

impl WorldPart for TerrainGpu {
    fn bytes(&self) -> u64 {
        self.bytes
    }

    fn draw(&self, stage: Stage, pass: &mut wgpu::RenderPass<'_>, ctx: &DrawCtx<'_>) -> u32 {
        match stage {
            Stage::Shadow | Stage::Sky => self.draw_shadow(pass, ctx.frame),
            Stage::Occlusion => self.draw_occlusion(pass, ctx.frame),
            Stage::Opaque => {
                self.draw_forward(pass, ctx.frame)
                    + self.grass().map_or(0, |g| g.draw(pass, ctx.frame))
            }
            Stage::Prepass | Stage::Water | Stage::Blended | Stage::Weather => 0,
        }
    }
}

impl WorldPart for BlockoutGpu {
    fn bytes(&self) -> u64 {
        self.bytes
    }

    fn draw(&self, stage: Stage, pass: &mut wgpu::RenderPass<'_>, ctx: &DrawCtx<'_>) -> u32 {
        match stage {
            Stage::Opaque => BlockoutGpu::draw(self, pass, ctx.frame),
            _ => 0,
        }
    }
}

impl WorldPart for DressingGpu {
    fn bytes(&self) -> u64 {
        self.bytes
    }

    fn draw(&self, stage: Stage, pass: &mut wgpu::RenderPass<'_>, ctx: &DrawCtx<'_>) -> u32 {
        match stage {
            Stage::Shadow | Stage::Sky => self.draw_shadow(pass, ctx.frame),
            Stage::Occlusion => self.draw_occlusion(pass, ctx.frame),
            Stage::Opaque => self.draw_cliffs(pass, ctx.frame),
            Stage::Prepass | Stage::Water | Stage::Blended | Stage::Weather => 0,
        }
    }
}

impl WorldPart for DetailsGpu {
    fn bytes(&self) -> u64 {
        self.bytes
    }

    fn draw(&self, stage: Stage, pass: &mut wgpu::RenderPass<'_>, ctx: &DrawCtx<'_>) -> u32 {
        match stage {
            Stage::Opaque => DetailsGpu::draw(self, pass, ctx.frame),
            _ => 0,
        }
    }
}

impl WorldPart for StaticsGpu {
    fn bytes(&self) -> u64 {
        self.bytes
    }

    fn draw(&self, stage: Stage, pass: &mut wgpu::RenderPass<'_>, ctx: &DrawCtx<'_>) -> u32 {
        match stage {
            Stage::Shadow => {
                self.draw_shadow(pass, ctx.frame, ctx.shadow_ceiling, ctx.near_cascade)
            }
            Stage::Sky => self.draw_shadow(pass, ctx.frame, ctx.shadow_ceiling, false),
            Stage::Occlusion => self.draw_occlusion(pass, ctx.frame, ctx.cutaway),
            Stage::Prepass => self.draw_prepass(pass, ctx.frame, ctx.cutaway),
            Stage::Opaque => self.draw_forward(pass, ctx.frame, ctx.cutaway),
            Stage::Blended => self.draw_transparent(pass, ctx.frame),
            Stage::Water | Stage::Weather => 0,
        }
    }
}

impl WorldPart for ActorsGpu {
    fn bytes(&self) -> u64 {
        self.bytes
    }

    fn draw(&self, stage: Stage, pass: &mut wgpu::RenderPass<'_>, ctx: &DrawCtx<'_>) -> u32 {
        match stage {
            Stage::Shadow => self.draw_shadow(pass, ctx.frame),
            Stage::Occlusion => self.draw_occlusion(pass, ctx.frame),
            Stage::Opaque => self.draw_forward(pass, ctx.frame),
            Stage::Blended => self.draw_transparent(pass, ctx.frame),
            Stage::Sky | Stage::Prepass | Stage::Water | Stage::Weather => 0,
        }
    }
}

impl WorldPart for WaterGpu {
    fn bytes(&self) -> u64 {
        self.bytes
    }

    fn draw(&self, stage: Stage, pass: &mut wgpu::RenderPass<'_>, ctx: &DrawCtx<'_>) -> u32 {
        match stage {
            Stage::Water => WaterGpu::draw(self, pass, ctx.frame),
            _ => 0,
        }
    }
}

impl WorldPart for MotesGpu {
    fn bytes(&self) -> u64 {
        self.bytes
    }

    fn draw(&self, stage: Stage, pass: &mut wgpu::RenderPass<'_>, ctx: &DrawCtx<'_>) -> u32 {
        match stage {
            Stage::Weather => self.draw_weather(pass, ctx.frame),
            _ => 0,
        }
    }
}

/// A world's GPU resources ([`WorldUploader::build`]), for [`super::Renderer::install_world`].
pub struct WorldUpload {
    pub(super) world: WorldGpu,
    pub(super) data: crate::world_data::WorldData,
    /// The ground the light bake lights (D186) and what its bake depends on
    /// ([`crate::bake::bake_key`]).
    pub(super) bake: Option<(Arc<crate::bake::GroundSource>, u64)>,
}

/// Builds worlds' GPU resources on any thread (see [`super::Renderer::uploader`]).
#[derive(Clone)]
pub struct WorldUploader {
    pub(super) device: wgpu::Device,
    pub(super) queue: wgpu::Queue,
    pub(super) features: crate::device::GpuFeatures,
    pub(super) frame_layout: wgpu::BindGroupLayout,
    pub(super) kept: crate::kept::Kept,
    pub(super) effects: EffectsLoader,
}

/// Loads effects' textures and compiles their graph programs on any thread (see
/// [`super::Renderer::effects_loader`]); the renderer takes them when it next loads effects.
#[derive(Clone)]
pub struct EffectsLoader {
    pub(super) textures: crate::effects::EffectTextureLoader,
    pub(super) programs: crate::graph_fx::ProgramCompiler,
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
        let textures = Arc::new(TextureTable::default());
        let data = match &world.terrain {
            Some(desc) => crate::world_data::WorldData::new(
                device,
                queue,
                desc.origin,
                desc.vertices(),
                desc.abyss.as_ref(),
            ),
            None => crate::world_data::WorldData::none(device, queue),
        };
        type Ground = (Option<TerrainGpu>, Option<WaterGpu>, Option<MotesGpu>);
        // The ground's material picture: a block terrain whose rock takes the ground draws
        // it; the scenery's rock reads it.
        let ground_picture = crate::ground_picture::GroundPicture::for_terrain(
            device,
            world
                .terrain
                .as_ref()
                .and_then(|t| t.picture.then_some(t.span)),
        );
        let (ground, dressing, statics, actors) = std::thread::scope(|scope| {
            let ground = scope.spawn(|| -> Result<Ground> {
                let Some(desc) = &world.terrain else {
                    return Ok((None, None, None));
                };
                let terrain =
                    TerrainGpu::new(device, queue, features, pack, desc, layout, &ground_picture)?;
                let water = match &world.water {
                    Some(water) => {
                        WaterGpu::new(device, queue, features, pack, desc, water, layout)?
                    }
                    None => None,
                };
                let motes = environment
                    .motes
                    .as_ref()
                    .map(|motes| MotesGpu::new(device, motes, layout));
                Ok((Some(terrain), water, motes))
            });
            let dressing = scope.spawn(|| {
                world
                    .dressing
                    .as_ref()
                    .map(|desc| DressingGpu::new(device, queue, features, pack, desc, layout))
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
        let details = match &world.details {
            Some(desc) => DetailsGpu::new(device, queue, features, pack, desc, layout, &self.kept)?,
            None => None,
        };
        let blockout = world
            .blockout
            .as_ref()
            .and_then(|mesh| BlockoutGpu::new(device, mesh, layout, &self.kept));
        tracing::info!(
            textures = textures.len(),
            texture_mib = textures.bytes() as f64 / f64::from(1 << 20),
            "world model textures resident"
        );
        // The ground the light bake lights: the terrain as it stands (its walls' tops are
        // ground too).
        let bake = world.terrain.as_ref().map(|t| {
            let source = crate::bake::GroundSource {
                origin: t.origin,
                span: t.span,
                heights: t.lit.clone().unwrap_or_else(|| t.heights.clone()),
            };
            let key = crate::bake::bake_key(world, environment.lighting.shadow_ceiling);
            (Arc::new(source), key)
        });
        Ok(WorldUpload {
            world: WorldGpu {
                terrain,
                water,
                motes,
                dressing: dressing??,
                details,
                blockout,
                statics: Some(statics??),
                actors: Some(actors),
                textures: Some(textures),
                map_lights: world.point_lights.clone(),
            },
            data,
            bake,
        })
    }
}
