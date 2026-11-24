//! The map editor (docs/editor.md, M3): an open map is a [`Session`] over the map
//! package's documents and grids in the store. The viewport draws an editor [`Scene`]
//! built from the map (terrain, water, trees and props, mines,
//! creeps and start halls); brushes change the grids directly, and a stroke becomes one
//! undo step of grid patches when it ends.

pub mod convert;
pub mod picture;
pub mod preview;
pub mod tools;
pub mod view;

use canopy_assets::Pack;
use canopy_content::{Content, map::UtcMap, placement::Owner};
use canopy_render::{World, actors::ActorInstance, statics::StaticInstance};
use canopy_scene::Look;
use canopy_sim::terrain::field::HeightField;
use glam::{Mat4, Quat, Vec3};
use std::collections::BTreeMap;
use std::sync::Arc;

/// The folder under `maps/` a new map goes in when none is named.
pub const DEFAULT_MAP_FOLDER: &str = "skirmish";

/// What the viewport draws of a map: its world, made only when what it is made from
/// changes (on another thread when it costs), and the models standing in it, placed
/// again with every change (cheap).
pub struct Scene {
    pub built: Arc<Built>,
    /// The live models `actors` and `ghost` name by index.
    pub models: Vec<String>,
    /// Mines, creeps, start halls (drawn as models; `models` lists them).
    pub actors: Vec<ActorInstance>,
    /// What each actor is on the map (a start by its player, an entity by its id), so the
    /// view can move them while a drag is under way.
    pub keys: Vec<(tools::Picked, String)>,
    /// The model of what Place holds, loaded for its ghost: model index and scale.
    pub ghost: Option<(u32, f64)>,
    /// The team colours by slot, linear: the player colours with mission players' own.
    pub colors: Vec<[f32; 3]>,
    /// The player colours themselves, linear, in `COLOR_NAMES` order.
    pub palette: Vec<[f32; 3]>,
    /// The map's light: its biome under its atmosphere and its own overrides (D118).
    pub light: Arc<crate::stage::SceneLight>,
    pub hour: f32,
    /// The map's weather.
    pub weather: canopy_render::environment::Weather,
    /// The model box of everything drawn that Select picks (scenery, entities, starts'
    /// halls), where it stands: the pointer's ray picks by them.
    pub bounds: Vec<crate::world::picking::Bounds>,
}

/// What a map's world is made from as a view shows it: the map without what only stands
/// in it (entities, starts, camps), its ground details (laid again by themselves) and its
/// words, and when the package's other documents last changed (the biome, scenery and
/// atmospheres the world is made with). A world is made again only when this changes:
/// a tool, a selection or a placement never makes it again.
pub struct WorldKey {
    view: crate::world::View,
    map: UtcMap,
    outside: u64,
    /// The biome the world is made in, without what its terrain draws by itself
    /// ([`world_biome`]).
    biome: canopy_render::environment::BiomeConfig,
}

/// `biome` without its ground layers' numbers and tiles (tiling, blend, edge, breakup,
/// tint, rotation, offset, albedo and normal): the terrain takes those without being made again (the
/// Ground textures window, D171), so a world made in one serves the other.
pub fn world_biome(
    biome: &canopy_render::environment::BiomeConfig,
) -> canopy_render::environment::BiomeConfig {
    let mut out = biome.clone();
    let t = &mut out.terrain;
    for layer in [
        &mut t.soil,
        &mut t.grass,
        &mut t.dirt,
        &mut t.waterbed,
        &mut t.stones,
        &mut t.rock,
    ]
    .into_iter()
    .chain(t.extra.iter_mut())
    {
        layer.tiling = 1.0;
        layer.blend = 0.0;
        layer.edge = 0.0;
        layer.breakup = 0.0;
        layer.tint = canopy_render::environment::Hex([255; 3]);
        layer.rotation = 0.0;
        layer.offset = [0.0; 2];
        layer.albedo.clear();
        layer.normal.clear();
    }
    out
}

impl WorldKey {
    pub fn of(
        map: &UtcMap,
        view: crate::world::View,
        outside: u64,
        biome: &canopy_render::environment::BiomeConfig,
    ) -> Self {
        let mut map = map.clone();
        // What `fits` ignores.
        map.name.clear();
        map.description = None;
        map.music = None;
        map.bases.clear();
        map.authoring.details.clear();
        map.authoring.patches.clear();
        if view != crate::world::View::Pathing {
            map.entities.clear();
            map.player_starts.clear();
            map.camps.clear();
            map.mission = None;
        }
        Self {
            view,
            map,
            outside,
            biome: world_biome(biome),
        }
    }

    /// Whether the world of this key is the world of `map` as `view` shows it (what
    /// [`WorldKey::of`] keeps, compared in place).
    pub fn fits(
        &self,
        map: &UtcMap,
        view: crate::world::View,
        outside: u64,
        biome_config: &canopy_render::environment::BiomeConfig,
    ) -> bool {
        let _span = tracing::info_span!("world_key").entered();
        // Every field is either compared or ignored here, so a new one fails to compile
        // until it is classed.
        let UtcMap {
            size,
            biome,
            sandbox,
            initial_exploration,
            landscape,
            playable,
            authoring,
            // Where ground units can walk depends on what stands there too.
            mission,
            player_starts,
            entities,
            camps,
            // Names and music change no world; bases draw their decals by themselves.
            name: _,
            description: _,
            music: _,
            bases: _,
        } = map;
        let canopy_content::map::SavedScene {
            terrain,
            objects,
            // Details are laid again by themselves; patches made scenery, compared above.
            details: _,
            patches: _,
        } = authoring;
        let a = &self.map;
        self.view == view
            && self.outside == outside
            && self.biome == world_biome(biome_config)
            && a.size == *size
            && a.biome == *biome
            && a.sandbox == *sandbox
            && a.initial_exploration == *initial_exploration
            && a.landscape == *landscape
            && a.playable == *playable
            && a.authoring.objects == *objects
            && a.authoring.terrain == *terrain
            && (view != crate::world::View::Pathing
                || (a.entities == *entities
                    && a.player_starts == *player_starts
                    && a.camps == *camps
                    && a.mission == *mission))
    }
}

/// A map's world as a view shows it, and what its models stand on.
pub struct Built {
    /// Which world this is (the stage loads a world once per id).
    pub id: u64,
    pub key: WorldKey,
    /// Its live models are the scene's ([`Scene::models`]): none listed here.
    pub world: World,
    field: HeightField,
    surface: canopy_scene::surface::GroundSurface,
    /// The scenery's boxes, for picking.
    bounds: Vec<crate::world::picking::Bounds>,
    /// Where the sockets its scenery's lights start from stand in their models (the
    /// light layer's markers, `crate::world::lights`).
    pub light_sockets: crate::world::lights::Sockets,
    /// The dressed ground per vertex (none on blocks, or when the map has no shape): what
    /// a Detail stroke lays its details on while the world waits to be made again.
    pub standing: Option<Vec<f32>>,
}

impl Built {
    /// The ground height at world (x, z) as the world shows it: the generated surface, or
    /// the block view's sculpted one.
    pub(crate) fn ground(&self, map: &UtcMap, x: f64, z: f64) -> f64 {
        self.field.sample(x, z)
            + if self.surface.shaped() {
                self.surface.lift(x, z)
            } else {
                f64::from(tools::shape_at(map, x as f32, z as f32))
            }
    }
}

/// The look (model file and scale) of definition `id` as the game draws it.
pub fn look_of(content: &Content, id: &str) -> Option<(String, f64)> {
    let definition = content.definition(id)?;
    let render = content.render_of(definition, definition.model.as_str())?;
    let scale = render.scale.unwrap_or(1.0) * definition.model_scale.unwrap_or(1.0);
    Some((render.file.clone()?, scale))
}

/// The player colours of `look`, linear.
fn colors(look: &Look) -> Vec<[f32; 3]> {
    look.players
        .colors
        .iter()
        .map(|c| c.linear().to_array())
        .collect()
}

/// Builds the world of `map` as `key`'s view shows it: its blocks (D80, when it has
/// them), the world generated from them (or its terrain, water and scenery), or where
/// ground units can walk, cell by cell. The costly half of a scene, made again only when
/// its key changes, on another thread where it costs.
pub fn build_world(
    map: &UtcMap,
    content: &Content,
    pack: &Pack,
    look: &Look,
    key: WorldKey,
    mesh: &mut crate::world::mesh::MeshCache,
) -> Result<Built, String> {
    use crate::world::View;
    let _span = tracing::info_span!("map_build").entered();
    let view = key.view;
    let blocks_span = tracing::info_span!("map_build_blocks").entered();
    let blockout = match view {
        View::Blocks | View::Split | View::Tech => {
            canopy_content::map::blocks::Blocks::of(&map.authoring.terrain)
                .and_then(Result::ok)
                .map(|b| {
                    let mut out = crate::world::mesh::mesh_cached(&b, mesh);
                    crate::world::mesh::sculpt(&mut out, &b);
                    out
                })
        }
        View::Generated => None,
        View::Pathing => {
            let terrain = canopy_sim::terrain::Terrain::compile(map, content)
                .map_err(|e| format!("{e:?}"))?;
            Some(crate::world::mesh::pathing(&terrain))
        }
    };
    drop(blocks_span);
    // Otherwise the world generated from the blocks, as the game builds it (D80).
    let generated = blockout
        .is_none()
        .then(|| canopy_scene::generate::generate(map, &look.biome))
        .flatten();
    let ground_map = generated.as_ref().map_or(map, |g| &g.map);
    let (terrain, water) = if blockout.is_some() {
        (None, None)
    } else {
        let (mut terrain, water) = canopy_scene::terrain::build(
            ground_map,
            &content.landscape,
            &look.biome,
            generated.as_ref().map(|g| g.standing.as_slice()),
        )?;
        terrain.caps = generated.as_ref().map(|g| g.caps.clone());
        terrain.rocks = generated.as_ref().and_then(|g| g.rocks.clone());
        terrain.grass = canopy_scene::terrain::grass(
            ground_map,
            generated.as_ref().map(|g| g.standing.as_slice()),
            generated.as_ref().map_or(&[][..], |g| g.lips.as_slice()),
            &look.biome,
        );
        (Some(terrain), Some(water))
    };
    let field = HeightField::decode(&map.authoring.terrain).map_err(|e| format!("{e:?}"))?;
    // On the sculpted ground (D122): the generated surface, or the block view's.
    let surface = canopy_scene::surface::GroundSurface::from_offsets(
        map.authoring.terrain.vertices() as usize,
        generated.as_ref().and_then(|g| g.surface.clone()),
    );
    let ground = |x: f64, z: f64| {
        field.sample(x, z)
            + if surface.shaped() {
                surface.lift(x, z)
            } else {
                f64::from(tools::shape_at(map, x as f32, z as f32))
            }
    };
    let scenery_span = tracing::info_span!("map_build_scenery").entered();
    let scenery: BTreeMap<String, canopy_assets::SceneryPrototype> = pack
        .scenery()
        .map_err(|e| e.to_string())?
        .prototypes
        .into_iter()
        .map(|p| (p.id.clone(), p))
        .collect();
    drop(scenery_span);
    // Scenery is named by its id or its model asset's (the catalogue keys both).
    let by_model: BTreeMap<String, String> = content
        .landscape
        .iter()
        .filter_map(|a| Some((a.id.to_string(), a.scenery.as_ref()?.to_string())))
        .collect();
    let mut statics = Vec::new();
    let mut bounds = Vec::new();
    // A model's box, standing at `transform`, for picking.
    let boxed = |key: (tools::Picked, String), file: &str, transform: Mat4| {
        let info = canopy_scene::models::read_kept(pack, file);
        (!info.missing).then(|| {
            crate::world::picking::Bounds::new(key, transform, info.rest_min, info.rest_max)
        })
    };
    // The scenery's lights light the generated world as in the game (D118).
    let mut point_lights = Vec::new();
    let entries: BTreeMap<&str, &canopy_content::assets::package::SceneryDefinition> =
        content.scenery.iter().map(|e| (e.id.as_str(), e)).collect();
    let mut sockets = canopy_scene::socket_finder(pack);
    let lookup = crate::world::lights::Lookup::new(content);
    let light_sockets = crate::world::lights::sockets(
        map,
        &lookup,
        |id| scenery.get(id).map(|p| p.model.clone()),
        &mut sockets,
    );
    for (k, object) in map
        .authoring
        .objects
        .iter()
        .enumerate()
        .filter(|(_, o)| o.visible && blockout.is_none())
    {
        let id = by_model.get(&object.asset).unwrap_or(&object.asset);
        let Some(prototype) = scenery.get(id) else {
            continue;
        };
        let y = match object.height_mode {
            canopy_content::map::HeightMode::Absolute => object.elevation,
            _ => ground(object.x, object.z) + object.elevation,
        };
        // Leaning and tinted as the game shows it (D118).
        let transform = Mat4::from_scale_rotation_translation(
            Vec3::splat(object.scale as f32),
            Quat::from_euler(
                glam::EulerRot::ZXY,
                object.roll as f32,
                object.pitch as f32,
                object.yaw as f32,
            ),
            Vec3::new(object.x as f32, y as f32, object.z as f32),
        );
        if let Some(light) = canopy_scene::statics::scenery_light(
            prototype.light.as_ref(),
            entries.get(id.as_str()).copied(),
            Some(object),
            &prototype.model,
            &transform,
            canopy_scene::statics::seed_of(&object.id, k as u32),
            &mut sockets,
        ) {
            point_lights.push(light);
        }
        bounds.extend(boxed(
            (tools::Picked::Object, object.id.clone()),
            &prototype.model,
            transform,
        ));
        statics.push(StaticInstance {
            model: prototype.model.clone(),
            transform,
            owner_color: None,
            tint: object
                .tint
                .as_deref()
                .and_then(canopy_content::assets::scenery_look::linear_color)
                .filter(|c| *c != [1.0; 3]),
            baked: object.baked.map(|b| canopy_render::statics::BakedLight {
                entry: b.entry,
                lightmap: b.lightmap,
                shadow: b.shadow,
            }),
            ground: None,
        });
    }
    // The ground's details lie on the dressed world, not on the blocks.
    let details = blockout
        .is_none()
        .then(|| {
            canopy_scene::details::of_map(
                map,
                generated.as_ref().map(|g| g.standing.as_slice()),
                &look.biome.details,
            )
        })
        .flatten();
    let standing = blockout
        .is_none()
        .then(|| generated.as_ref().map(|g| g.standing.clone()))
        .flatten();
    let world = World {
        terrain,
        landscape: None,
        statics,
        glows: look.glows.by_model(content).map_err(|e| e.to_string())?,
        point_lights,
        actor_models: Vec::new(),
        water,
        blockout,
        dressing: generated.map(|g| g.dressing),
        details,
    };
    Ok(Built {
        id: 0,
        key,
        world,
        field,
        surface,
        bounds,
        light_sockets,
        standing,
    })
}

/// The scene of `map` in the world `built`: what stands in it (entities, start halls,
/// the ghost of what Place holds), placed on its ground, and the map's light. Cheap: it
/// is made again with every change.
pub fn place(
    map: &UtcMap,
    content: &Content,
    pack: &Pack,
    look: &Look,
    built: &Arc<Built>,
    ghost: Option<(String, f64)>,
) -> Scene {
    let _span = tracing::info_span!("map_place").entered();
    let ground = |x: f64, z: f64| built.ground(map, x, z);
    let boxed = |key: (tools::Picked, String), file: &str, transform: Mat4| {
        let info = canopy_scene::models::read_kept(pack, file);
        (!info.missing).then(|| {
            crate::world::picking::Bounds::new(key, transform, info.rest_min, info.rest_max)
        })
    };
    let mut bounds = built.bounds.clone();
    let palette = colors(look);
    let colors = canopy_scene::player_colors(&look.players, map);
    let mut models: Vec<String> = Vec::new();
    let mut model_index = |file: &str| -> u32 {
        match models.iter().position(|m| m == file) {
            Some(i) => i as u32,
            None => {
                models.push(file.to_string());
                (models.len() - 1) as u32
            }
        }
    };
    let mut actors = Vec::new();
    let mut keys = Vec::new();
    let mut place = |file: &str, scale: f64, x: f64, z: f64, degrees: f64, owner: Option<usize>| {
        let mut actor = ActorInstance::rest(
            model_index(file),
            Mat4::from_scale_rotation_translation(
                Vec3::splat(scale as f32),
                Quat::from_rotation_y((degrees as f32).to_radians()),
                Vec3::new(x as f32, ground(x, z) as f32, z as f32),
            ),
        );
        actor.owner_color = owner.and_then(|o| colors.get(o).copied());
        actors.push(actor);
    };
    for entity in &map.entities {
        let Some(definition) = content.definition(entity.definition.as_str()) else {
            continue;
        };
        let asset = entity
            .appearance
            .as_ref()
            .and_then(|a| a.asset.as_ref())
            .unwrap_or(&definition.model);
        let Some(render) = content.render_of(definition, asset.as_str()) else {
            continue;
        };
        let Some(file) = &render.file else {
            continue;
        };
        // As the game draws it: the look's scale, the placement's and the definition's.
        let scale = render.scale.unwrap_or(1.0)
            * entity
                .appearance
                .as_ref()
                .and_then(|a| a.scale)
                .unwrap_or(1.0)
            * definition.model_scale.unwrap_or(1.0);
        let owner = match entity.owner {
            Owner::Player(slot) => Some(slot as usize),
            Owner::Nobody => None,
        };
        place(
            file,
            scale,
            entity.position.x,
            entity.position.y,
            entity.rotation,
            owner,
        );
        // A base's fruit picks the base (D167).
        keys.push(match map.base_of(&entity.id) {
            Some(base) => (tools::Picked::Base, base.id.clone()),
            None => (tools::Picked::Entity, entity.id.clone()),
        });
    }
    // Each start shows the hall its setup places.
    for start in &map.player_starts {
        let setup = content
            .rules
            .races
            .values()
            .filter_map(|r| r.starting_setup.as_ref())
            .find(|s| s.id.as_str() == start.setup)
            .unwrap_or(&content.rules.starting_setup);
        let (Some(look), Some(fort)) =
            (content.look(setup.hall()), content.definition(setup.hall()))
        else {
            continue;
        };
        let Some(file) = &look.file else {
            continue;
        };
        let degrees = f64::from(start.rotation.unwrap_or(0));
        let owner = Some(usize::from(start.player.saturating_sub(1)));
        let scale = look.scale.unwrap_or(1.0) * fort.model_scale.unwrap_or(1.0);
        place(file, scale, start.x, start.z, degrees, owner);
        // A main base's hall picks the base.
        keys.push(
            match map.bases.iter().find(|b| b.player == Some(start.player)) {
                Some(base) => (tools::Picked::Base, base.id.clone()),
                None => (tools::Picked::Start, start.player.to_string()),
            },
        );
    }
    let ghost = ghost.map(|(file, scale)| (model_index(&file), scale));
    for (actor, key) in actors.iter().zip(&keys) {
        if let Some(file) = models.get(actor.model as usize) {
            bounds.extend(boxed(key.clone(), file, actor.transform));
        }
    }
    let hour = map
        .landscape
        .as_ref()
        .map_or(12.0, |l| l.environment.hour as f32);
    Scene {
        built: built.clone(),
        models,
        actors,
        keys,
        ghost,
        colors,
        palette,
        light: Arc::new(crate::stage::SceneLight {
            biome: look.biome.clone(),
        }),
        weather: look.weather(map),
        hour,
        bounds,
    }
}

/// An orbiting camera over the map: what it looks at, how far and from which side.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera {
    pub focus: [f32; 2],
    pub distance: f32,
    pub yaw: f32,
    pub pitch: f32,
    /// The game's lens (`canopy shot --fov`: vertical degrees at 16:9, widened on narrower
    /// views as the game's camera is), when a view preset set one; `None` keeps the
    /// editor's own field of view ([`view::FOV`] at every aspect).
    pub lens: Option<f32>,
}

impl Camera {
    pub fn over(size: u32) -> Self {
        Self {
            focus: [size as f32 / 2.0, size as f32 / 2.0],
            distance: size as f32 * 0.55,
            yaw: 0.0,
            pitch: 0.95,
            lens: None,
        }
    }

    /// The vertical field of view for a view of `aspect`, radians: the editor's own, or
    /// the game's lens as `canopy_render::camera::RtsCamera::fov_y` widens and limits it.
    pub fn fov_y(&self, aspect: f32) -> f32 {
        let Some(degrees) = self.lens else {
            return view::FOV;
        };
        let half = (degrees.to_radians() / 2.0).tan();
        let game = canopy_render::camera::GAME_ASPECT;
        let widened = 2.0 * (half * (game / aspect.max(0.1)).max(1.0)).atan();
        let limit = 75.0f32
            .min(self.pitch.to_degrees() * 2.0 - 10.0)
            .to_radians();
        widened.min(limit)
    }

    /// Eye and target in the world, the target on the ground below the focus.
    pub fn eye_target(&self, ground: f32) -> (Vec3, Vec3) {
        let target = Vec3::new(self.focus[0], ground, self.focus[1]);
        let d = self.distance;
        let eye = target
            + d * Vec3::new(
                self.yaw.sin() * self.pitch.cos(),
                self.pitch.sin(),
                self.yaw.cos() * self.pitch.cos(),
            );
        (eye, target)
    }
}

/// One open map.
pub struct Session {
    /// The map package's folder in the base package (`maps/test/test-match.utcm`).
    pub root: String,
    /// The map as last loaded from the store, and the store generation it matches.
    pub map: Option<UtcMap>,
    pub loaded_at: Option<u64>,
    pub scene: Option<Arc<Scene>>,
    /// Bumped whenever `scene` is placed again (its world is made again only when
    /// what it is made from changed, [`WorldKey`]).
    pub version: u64,
    /// The terrain changed in `map` since `scene` was built (a stroke in progress).
    pub stale: bool,
    pub last_build: Option<std::time::Instant>,
    pub error: Option<String>,
    pub camera: Camera,
    pub tools: tools::Tools,
    /// The last step came from this session's own stroke: its map already shows it.
    pub own: bool,
    /// The block editor's state (D80, D81).
    pub blocks: crate::world::State,
    /// The split view's generated world, and since when it waits to follow
    /// the blocks (rebuilt [`GENERATE_AFTER`] after the last change, not while a drag
    /// is under way).
    pub scene_generated: Option<Arc<Scene>>,
    /// The ghost model the scene was built with (what Place held).
    pub scene_ghost: Option<(String, f64)>,
    /// What the view draws over the scene this frame: actors moved by a drag, and the
    /// ghost of what Place would put down.
    pub overlay: crate::stage::Overlay,
    /// The simulation's view of the map's terrain (walkable cells, heights), for checking
    /// placements as the game would: the store generation it was made at.
    pub sim_terrain: Option<(Option<u64>, Arc<canopy_sim::terrain::Terrain>)>,
    pub generated_due: Option<std::time::Instant>,
    /// When the map is a campaign's mission: its campaign and step (the Tech view and
    /// the Players section), set by its tab every frame.
    pub mission: Option<crate::campaign::MissionLink>,
    /// The Tech view's state (`crate::campaign::tech`).
    pub tech: crate::campaign::tech::View,
    /// The ground details of `map` where they are newer than the scene's (a Detail stroke,
    /// its undo): drawn in the scene's place, by their own version, until it is rebuilt.
    pub details: Option<crate::stage::Details>,
    pub details_version: u64,
    /// Worlds being made on other threads (the view's and the split view's generated
    /// one): the world shown stays until one is ready, and a newer change waits for it.
    pub jobs: Vec<WorldJob>,
    /// Worlds made since the scenes were last placed: the view's, the generated one's.
    pub made: Option<Arc<Built>>,
    pub made_generated: Option<Arc<Built>>,
    /// A world waits for the drag under way to end.
    pub after_drag: bool,
    /// The content the worlds are made with (its address), and the revision of the
    /// package's documents outside the map when it came ([`WorldKey`]).
    pub outside: (usize, u64),
    /// The revision of the biomes' documents the scene was last placed for.
    pub biome_seen: u64,
    /// The last world's id.
    pub worlds: u64,
    /// The last world made on another thread failed: made again with the next change.
    pub failed: bool,
    /// The map's documents as the view last read them, and the revisions they were read
    /// at (cloned again only when one changes).
    pub docs: Option<(Vec<u64>, Option<Arc<view::Docs>>)>,
}

/// A world being made on another thread.
pub struct WorldJob {
    /// The split view's generated world, else the view's.
    pub generated: bool,
    pub done: std::sync::mpsc::Receiver<Result<Built, String>>,
}

impl WorldJob {
    /// Makes the world of `map` for `key` on another thread.
    pub fn start(
        generated: bool,
        map: UtcMap,
        content: Arc<Content>,
        pack: Arc<Pack>,
        look: Look,
        key: WorldKey,
    ) -> Self {
        let (send, done) = std::sync::mpsc::channel();
        let failed = send.clone();
        let spawned = std::thread::Builder::new()
            .name("editor-world".into())
            .spawn(move || {
                let mut mesh = crate::world::mesh::MeshCache::default();
                let _ = send.send(build_world(&map, &content, &pack, &look, key, &mut mesh));
            });
        if let Err(error) = spawned {
            let _ = failed.send(Err(error.to_string()));
        }
        Self { generated, done }
    }
}

/// How long the split view's generated world waits after the last change before it is
/// made again: making it costs far more than the blocks.
pub const GENERATE_AFTER: std::time::Duration = std::time::Duration::from_secs(2);

impl Session {
    pub fn new(root: &str) -> Self {
        Self {
            root: root.to_string(),
            map: None,
            loaded_at: None,
            scene: None,
            version: 0,
            stale: false,
            last_build: None,
            error: None,
            camera: Camera::over(640),
            tools: tools::Tools::default(),
            own: false,
            blocks: Default::default(),
            scene_generated: None,
            scene_ghost: None,
            overlay: Default::default(),
            sim_terrain: None,
            generated_due: None,
            mission: None,
            tech: Default::default(),
            details: None,
            details_version: 0,
            jobs: Vec::new(),
            made: None,
            made_generated: None,
            after_drag: false,
            outside: (0, 0),
            biome_seen: 0,
            worlds: 0,
            failed: false,
            docs: None,
        }
    }

    /// Shows the map's ground details as they are now, without making the world again:
    /// they are laid on the dressed scene's ground (the Generated view's, or the split
    /// view's generated half). Views that show no details have nothing to refresh.
    pub fn refresh_details(&mut self) {
        let scene = match self.blocks.view {
            crate::world::View::Generated => self.scene.as_ref(),
            crate::world::View::Split => self.scene_generated.as_ref(),
            _ => None,
        };
        let (Some(scene), Some(map)) = (scene, &self.map) else {
            return;
        };
        let details = canopy_scene::details::of_map(
            map,
            scene.built.standing.as_deref(),
            &scene.light.biome.details,
        );
        self.details_version += 1;
        self.details = Some((self.details_version, Arc::new(details)));
    }

    /// The document of a map package's file (`terrain/heights.grid`, `map.json`).
    pub fn path(&self, file: &str) -> String {
        format!("{}/{file}", self.root)
    }
}

/// The map package folder of `document` (a map's `map.json`), if it is one.
pub fn root_of(document: &str) -> Option<&str> {
    let root = document.strip_suffix("/map.json")?;
    root.ends_with(".utcm").then_some(root)
}

/// The map document of the package `document` belongs to (its scenery, a grid, its
/// manifest): `maps/<group>/<id>.utcm/map.json`.
pub fn map_document_of(document: &str) -> Option<String> {
    let end = document.find(".utcm/")? + ".utcm".len();
    Some(format!("{}/map.json", &document[..end]))
}

/// The commands that create a new map package `maps/<group>/<id>.utcm`: its manifest, a
/// map of `size` in `biome` with players 1 and 2's main bases (D167) in opposite corners
/// (a map has two at least; Place moves them), made of flat blocks (D80).
pub fn new_map(
    content: &Content,
    base_version: &str,
    group: &str,
    id: &str,
    name: &str,
    size: u32,
    biome: &str,
) -> Result<Vec<crate::document::Command>, String> {
    let root = format!("maps/{group}/{id}.utcm");
    new_map_at(content, base_version, &root, id, name, size, biome)
}

/// [`new_map`] at the package folder `root` (a campaign's mission map:
/// `campaigns/<c>.utcc/missions/<id>.utcm`).
pub fn new_map_at(
    content: &Content,
    base_version: &str,
    root: &str,
    id: &str,
    name: &str,
    size: u32,
    biome: &str,
) -> Result<Vec<crate::document::Command>, String> {
    if !canopy_content::map::valid_size(size) {
        return Err(format!(
            "a map is a multiple of 32 cells from 128 to {}, not {size}",
            canopy_content::map::MAX_MAP_SIZE
        ));
    }
    // Two main bases (D167) in opposite corners, as `map_place` lays them; content
    // without a fruit kind (tests) takes bare starts.
    let starts = match canopy_content::map::bases::fruit_kinds(content).first() {
        Some(fruit) => NewStarts::Bases(fruit.id.to_string()),
        None => NewStarts::Setup(setup_of(content)),
    };
    new_map_of(&starts, base_version, root, id, name, size, biome)
}

/// The starting setup new maps' starts take: the first race's, else the rules' own.
fn setup_of(content: &Content) -> String {
    content
        .rules
        .races
        .values()
        .filter_map(|r| r.starting_setup.as_ref())
        .next()
        .map_or(content.rules.starting_setup.id.to_string(), |s| {
            s.id.to_string()
        })
}

/// What a new map's two players start from.
enum NewStarts {
    /// Main bases of this fruit kind (D167).
    Bases(String),
    /// Starts without a base, of this starting setup.
    Setup(String),
}

/// [`new_map`] with its starts given.
fn new_map_of(
    starts: &NewStarts,
    base_version: &str,
    root: &str,
    id: &str,
    name: &str,
    size: u32,
    biome: &str,
) -> Result<Vec<crate::document::Command>, String> {
    use crate::document::{Command, Sample};
    use canopy_content::map::blocks::Blocks;
    use serde_json::json;
    canopy_content::Id::new(id)?;
    let corners = [(1u8, 48.0), (2, f64::from(size) - 48.0)];
    let mut document = json!({
        "biome": biome,
        "camps": [],
        "entities": [],
        "size": size,
    });
    match starts {
        NewStarts::Bases(fruit) => {
            let mut bases = Vec::new();
            for (player, at) in corners {
                let (x, z) = canopy_content::map::bases::snap(at, at);
                let base = canopy_content::map::bases::Base {
                    id: format!("base.{player}"),
                    kind: canopy_content::map::bases::BaseKind::Main,
                    player: Some(player),
                    x,
                    z,
                    turn: crate::world::bases::towards_middle_of(size, x, z),
                    fruit: canopy_content::Id::new(fruit)?,
                    nectar: None,
                    decal: None,
                    locked: None,
                    team: None,
                };
                bases.push(crate::world::bases::json_of(&base));
            }
            document["bases"] = json!(bases);
        }
        NewStarts::Setup(setup) => {
            let starts: Vec<serde_json::Value> = corners
                .iter()
                .map(|&(player, at)| {
                    let (x, z) = tools::start_position(at, at);
                    json!({"mainFort": format!("start.player.{player}/main-fort"), "player": player, "setup": setup, "x": x, "z": z})
                })
                .collect();
            document["playerStarts"] = json!(starts);
        }
    }
    let terrain = Blocks::flat(size).terrain(size);
    let (span, vertices) = (terrain.span(), terrain.vertices());
    let grid = |file: &str, element: Sample, side: u32, bytes: &[u8]| Command::Grid {
        document: format!("{root}/terrain/{file}.grid"),
        element,
        width: side,
        height: side,
        bytes: bytes.to_vec(),
    };
    let mut commands = vec![
        Command::Create {
            document: format!("{root}/package.json"),
            value: json!({
                "format": 1,
                "id": id,
                "kind": "map",
                "name": name,
                "version": "1.0.0",
                "dependencies": {"base": format!(">={base_version}")},
            }),
        },
        Command::Create {
            document: format!("{root}/map.json"),
            value: document,
        },
        Command::Create {
            document: format!("{root}/scenery.json"),
            value: json!({"objects": []}),
        },
        grid("heights", Sample::F32, vertices, &terrain.heights.0),
        grid(
            "water-heights",
            Sample::F32,
            vertices,
            &terrain.water_heights.0,
        ),
        grid("water-flow", Sample::Rgba8, span, &terrain.water_flow.0),
    ];
    if let Some(blocks) = &terrain.blocks {
        commands.push(grid("blocks", Sample::Rgba8, span, &blocks.0));
    }
    if let Some(blocked) = &terrain.blocked {
        commands.push(grid("blocked", Sample::U8, span, &blocked.0));
    }
    Ok(commands)
}

/// Writes the map package at `source` with `overlay` laid over it (its unsaved documents
/// and grids, paths relative to the package) to the folder `target`.
pub fn write_overlaid(
    source: &std::path::Path,
    overlay: &canopy_content::package::Overlay,
    target: &std::path::Path,
) -> std::io::Result<()> {
    fn walk(dir: &std::path::Path, prefix: &str, out: &mut Vec<String>) -> std::io::Result<()> {
        if !dir.is_dir() {
            return Ok(());
        }
        for entry in std::fs::read_dir(dir)? {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().into_owned();
            let path = if prefix.is_empty() {
                name.clone()
            } else {
                format!("{prefix}/{name}")
            };
            if entry.file_type()?.is_dir() {
                walk(&entry.path(), &path, out)?;
            } else {
                out.push(path);
            }
        }
        Ok(())
    }
    let mut files = Vec::new();
    walk(source, "", &mut files)?;
    for (path, bytes) in &overlay.0 {
        if bytes.is_some() && !files.contains(path) {
            files.push(path.clone());
        }
    }
    for path in files {
        let bytes = match overlay.0.get(&path) {
            Some(Some(bytes)) => bytes.clone(),
            Some(None) => continue,
            None => std::fs::read(source.join(&path))?,
        };
        let file = target.join(&path);
        if let Some(parent) = file.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(file, bytes)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::{Context, Store};
    use crate::library::Kind;
    use canopy_content::package::Package;
    use std::sync::Arc;

    #[test]
    fn a_new_map_loads_before_and_after_it_is_saved() {
        let root = std::env::temp_dir().join(format!("canopy-new-map-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(
            root.join("package.json"),
            r#"{"format": 1, "id": "base", "kind": "base", "name": "Test", "version": "1.0.0"}"#,
        )
        .unwrap();
        let mut store = Store::new(&root);
        let commands = new_map_of(
            &NewStarts::Setup("setup.test".into()),
            "1.0.0",
            "maps/skirmish/flat.utcm",
            "flat",
            "Flat",
            256,
            "test-biome",
        )
        .unwrap();
        let map_root = "maps/skirmish/flat.utcm";
        let context = Context {
            editor: Kind::Maps,
            document: format!("{map_root}/map.json"),
            pointer: None,
        };
        store.run("Create map", context, commands).unwrap();
        let check = |package: Package| {
            let map = canopy_content::map::package::load_package(&package).unwrap();
            assert_eq!(map.size, 256);
            assert!(map.authoring.terrain.blocks.is_some());
            let terrain = map.authoring.terrain.decode().unwrap();
            let first = terrain.heights[0];
            assert!(terrain.heights.iter().all(|h| *h == first));
        };
        let overlay = Arc::new(store.overlay().below(map_root));
        check(Package::open_overlaid(&root.join(map_root), Some(overlay.clone())).unwrap());
        // A mission's autoplay plan beside the documents (written by hand, never by the
        // editor) goes with the copy Test in game plays and outlives saving.
        let plan = canopy_content::map::package::AUTOPLAY_SCRIPT;
        std::fs::create_dir_all(root.join(map_root)).unwrap();
        std::fs::write(root.join(map_root).join(plan), "wait(1)\n").unwrap();
        let copy = root.join("copy/flat.utcm");
        write_overlaid(&root.join(map_root), &overlay, &copy).unwrap();
        check(Package::open(&copy).unwrap());
        assert!(copy.join(plan).is_file());
        store.save().unwrap();
        check(Package::open(&root.join(map_root)).unwrap());
        assert_eq!(
            std::fs::read_to_string(root.join(map_root).join(plan)).unwrap(),
            "wait(1)\n"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A new map's players start from main bases (D167), as `map_place` lays them: each
    /// may stand where it does as the game checks it, and armies walk between them.
    #[test]
    fn a_new_map_has_two_playable_main_bases() {
        let data = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
        let content = Content::load(data).unwrap_or_else(|e| panic!("{e}"));
        let root = std::env::temp_dir().join(format!("canopy-new-bases-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(
            root.join("package.json"),
            r#"{"format": 1, "id": "base", "kind": "base", "name": "Test", "version": "1.0.0"}"#,
        )
        .unwrap();
        let mut store = Store::new(&root);
        let map_root = "maps/test/fresh.utcm";
        let commands = new_map_at(
            &content,
            "1.0.0",
            map_root,
            "fresh",
            "Fresh",
            256,
            "wood-grave",
        )
        .unwrap();
        let context = Context {
            editor: Kind::Maps,
            document: format!("{map_root}/map.json"),
            pointer: None,
        };
        store.run("Create map", context, commands).unwrap();
        let overlay = Arc::new(store.overlay().below(map_root));
        let package = Package::open_overlaid(&root.join(map_root), Some(overlay)).unwrap();
        let map = canopy_content::map::package::load_package(&package).unwrap();
        assert_eq!(map.bases.len(), 2);
        assert_eq!(
            map.player_starts
                .iter()
                .map(|s| s.player)
                .collect::<Vec<_>>(),
            [1, 2]
        );
        let terrain = canopy_sim::terrain::Terrain::compile(&map, &content).unwrap();
        for base in &map.bases {
            assert_eq!(
                crate::world::bases::problem(&map, &content, &terrain, base),
                None,
                "{base:?}"
            );
        }
        canopy_sim::mapcheck::connected(&map, &terrain).unwrap();
        let _ = std::fs::remove_dir_all(&root);
    }
}
