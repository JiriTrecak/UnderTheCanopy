//! The presenter: one tick's view in, a [`Presentation`] out. It walks the view's
//! entities once, places each and hands it to its kind ([`super::units`],
//! [`super::buildings`], [`super::items`]); then presents what outlives an entity
//! ([`super::corpses`], [`super::trees`], [`super::flights`]) and gathers the tick's
//! effects, sounds and floating texts. What a tick gathers lives in a [`Frame`]; what
//! carries over to the next tick lives in each kind's own state.

use super::{
    Actor, Body, Counts, Part, Presentation, RallyMark, TELEPORT_DISTANCE, VOID_FALL, affine_point,
    affine_rotation,
    buildings::{self, Buildings},
    cells,
    corpses::Corpses,
    deck_index, densest,
    flights::Flights,
    found,
    hits::Hits,
    items::Items,
    key,
    moments::Moments,
    overhead::{self, Overhead},
    trees::Trees,
    units::Units,
    yaw,
};
use crate::{
    animation::states,
    damage::Damaged,
    effects::{EffectDirector, EffectScene, ModelRef},
    models::{ModelCatalog, ModelInfo},
    sounds::SoundCue,
    surface::{Floors, GroundSurface},
};
use canopy_assets::Pack;
use canopy_content::{
    Content,
    game::{ConstructionPresentation, Creation, Definition, Kind, RenderAsset},
    map::{UtcMap, blocks::Abyss},
    placement::Owner,
};
use canopy_sim::{
    World,
    catalog::Catalog,
    entity::{EntityId, Milli},
    mission::cinema::Animation,
    view::{EntityView, View},
};
use glam::{Quat, Vec3};
use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

/// What a match start tells the presenter.
pub struct Setup {
    /// Player colours (linear) by slot.
    pub colors: Vec<[f32; 3]>,
    /// The static instance index of each tree entity (`statics::build`).
    pub tree_slots: BTreeMap<EntityId, usize>,
    /// The static instance index of each scenery object (D204).
    pub doodad_slots: BTreeMap<String, usize>,
    /// Static instances in all.
    pub statics: usize,
    /// The ground as drawn (D122): what everything stands on.
    pub surface: Arc<GroundSurface>,
}

/// What every kind reads and nothing changes after the match starts: its content, its
/// ground, its players' colours and its placements' looks.
pub(super) struct Shared {
    pub content: Arc<Content>,
    pub floors: Floors,
    pub pack: Option<Arc<Pack>>,
    colors: Vec<[f32; 3]>,
    /// Map placements' appearance (asset and scale) by entity.
    pub appearance: BTreeMap<EntityId, (Option<String>, f64)>,
    /// The race's construction style of each building it builds.
    pub construction: BTreeMap<String, ConstructionPresentation>,
    /// The map's voids over the simulation's ground, when it has any: flyers keep to their
    /// rims and what falls in sinks out of sight.
    abyss: Option<Abyss>,
    /// Icon assets of item definitions.
    item_icons: BTreeMap<canopy_sim::catalog::Def, String>,
    /// Item colours (linear) by item id, from the items' `presentation.color`.
    pub item_colors: BTreeMap<String, [f32; 3]>,
    /// Resource colours (linear) by building id: the deposits a coloured item is harvested
    /// from and the buildings placed on them.
    resource_colors: BTreeMap<String, [f32; 3]>,
}

/// The presenter's tools a kind presents with: what is shared, the model catalogue it
/// loads models into, the effects it plays and the sounds it asks for.
pub(super) struct Stage<'p> {
    pub shared: &'p Shared,
    pub models: &'p mut ModelCatalog,
    pub effects: &'p mut EffectDirector,
    pub sounds: &'p mut Vec<SoundCue>,
}

/// What one tick gathers as it presents.
pub(super) struct Frame<'v> {
    pub tick: u32,
    pub view: &'v View,
    pub catalog: &'v Catalog,
    pub actors: Vec<Actor>,
    pub counts: Counts,
    /// Units shown, in id order.
    pub seen: Vec<EntityId>,
    /// Where units swing: the largest fight.
    pub fighting: Vec<[f32; 2]>,
    /// Looping effects moved onto their sockets.
    pub moves: BTreeMap<u32, Vec3>,
    /// Heroes that gained a level, where they stand.
    pub leveled: Vec<(EntityId, Vec3)>,
    /// Built buildings in sight that burn.
    pub damaged: Vec<Damaged>,
    /// Posed models by entity, in id order (the view's): effect sockets.
    pub posed: Vec<(u32, Posed)>,
    pub bodies: Vec<Body>,
    /// Health shown, in id order.
    pub health: Vec<(EntityId, u32)>,
    /// Buildings under construction (their dust carries on).
    pub sites: BTreeSet<EntityId>,
}

/// A model's pose this tick, for effect sockets.
pub(super) struct Posed {
    pub info: Arc<ModelInfo>,
    pub clip: Option<(u16, f32)>,
    pub position: Vec3,
    pub rotation: Quat,
    pub scale: Vec3,
}

/// An entity as this tick draws it, before its kind adds what it does.
pub(super) struct Shown<'a> {
    pub e: &'a EntityView,
    pub d: &'a Definition,
    /// The render asset it shows now and its look.
    pub asset_id: Cow<'a, str>,
    pub asset: &'a RenderAsset,
    pub model: u32,
    pub info: Arc<ModelInfo>,
    /// Its drawn scale: the asset's, its placement's and its definition's.
    pub scale: f32,
    /// Its definition's model scale.
    pub visual: f32,
}

/// What the entities of a tick share before any is presented.
struct Prelude<'v> {
    /// Animations a mission scene asked for.
    scripted: BTreeMap<EntityId, &'v Animation>,
    towers: BTreeMap<EntityId, buildings::Tower>,
    hits: Hits,
    /// Units killed this tick, deposits drawn as the buildings on them.
    fallen: BTreeSet<EntityId>,
    covered: BTreeSet<EntityId>,
}

/// Lists [`Presenter::update`] fills each tick, kept with their room between ticks.
#[derive(Default)]
struct Scratch {
    previous: Vec<(u64, Vec3)>,
    health: Vec<(EntityId, u32)>,
    seen: Vec<EntityId>,
    posed: Vec<(u32, Posed)>,
    anchors: Vec<(u32, Vec3)>,
    teams: Vec<(u32, [f32; 3])>,
}

/// What effects see of the scene this tick: the tick's entities, each list in id order.
struct EffectWorld<'a> {
    anchors: &'a [(u32, Vec3)],
    teams: &'a [(u32, [f32; 3])],
    posed: &'a [(u32, Posed)],
    floors: &'a Floors,
    missiles: &'a BTreeMap<u32, (Vec3, Vec3)>,
}

impl EffectScene for EffectWorld<'_> {
    fn anchor(&self, entity: u32) -> Option<Vec3> {
        found(self.anchors, entity).copied()
    }

    fn socket(&self, entity: u32, socket: &str) -> Option<(Vec3, Quat)> {
        let p = found(self.posed, entity)?;
        let (clip, time) = p.clip.unwrap_or((0, 0.0));
        let m = p.info.socket(socket, clip, time)?;
        Some((
            p.position + p.rotation * (affine_point(&m, Vec3::ZERO) * p.scale),
            p.rotation * affine_rotation(&m),
        ))
    }

    fn floor(&self, position: Milli, surface: Option<&str>) -> f32 {
        self.floors.floor(position, surface)
    }

    fn missile_pose(&self, cast: u32) -> Option<(Vec3, Vec3)> {
        self.missiles.get(&cast).copied()
    }

    fn team(&self, entity: u32) -> Option<[f32; 3]> {
        found(self.teams, entity).copied()
    }
}

/// Turns each simulation tick's view into posed models (old `SettlementLayer.update`).
pub struct Presenter {
    shared: Shared,
    pub catalog: ModelCatalog,
    pub effects: EffectDirector,
    /// Sounds asked for this tick (D97).
    sounds: Vec<SoundCue>,
    units: Units,
    buildings: Buildings,
    items: Items,
    corpses: Corpses,
    trees: Trees,
    flights: Flights,
    overhead: Overhead,
    moments: Moments,
    /// Health as last presented, for hit sparks (in id order).
    health: Vec<(EntityId, u32)>,
    /// Where each actor stood as last presented, by key (in key order).
    previous: Vec<(u64, Vec3)>,
    /// The tick presented last (melee blows landed since then throw dust).
    last_tick: Option<u32>,
    /// The lists a presentation fills, kept for the next one (no allocations a tick).
    scratch: Scratch,
}

/// The presenter's tools, borrowed from its fields beside the kind being presented.
macro_rules! stage {
    ($presenter:expr) => {
        Stage {
            shared: &$presenter.shared,
            models: &mut $presenter.catalog,
            effects: &mut $presenter.effects,
            sounds: &mut $presenter.sounds,
        }
    };
}

impl Presenter {
    /// A presenter for a match on `map` whose world starts as `world`.
    pub fn new(world: &World, map: &UtcMap, pack: Option<Arc<Pack>>, setup: Setup) -> Self {
        Self::with_effects(world, map, pack, setup, None)
    }

    /// A presenter whose effects come from `effects` instead of the pack's table (the
    /// editor's previews play effects as they are being edited).
    pub fn with_effects(
        world: &World,
        map: &UtcMap,
        pack: Option<Arc<Pack>>,
        setup: Setup,
        effects: Option<Arc<canopy_assets::EffectTable>>,
    ) -> Self {
        let _span = tracing::trace_span!("presenter_new").entered();
        let content = world.catalog().content.clone();
        let mut catalog = ModelCatalog::default();
        let table = effects.unwrap_or_else(|| EffectDirector::table(pack.as_deref()));
        let directing = tracing::trace_span!("presenter_effects").entered();
        let effects = EffectDirector::new(&content, table, |name| {
            let index = catalog.index(pack.as_deref(), name);
            let info = catalog.get(index);
            (!info.missing).then(|| ModelRef {
                index,
                triangles: info.triangles,
                clips: info
                    .clips
                    .iter()
                    .enumerate()
                    .map(|(i, c)| (c.name.clone(), i as u16, c.duration))
                    .collect(),
            })
        });
        drop(directing);
        let terrain = world.terrain().clone();
        let abyss = canopy_content::map::blocks::Blocks::of(&map.authoring.terrain)
            .and_then(Result::ok)
            .and_then(|b| b.abyss(terrain.field().ground()));
        let item_colors = item_colors(&content);
        let shared = Shared {
            resource_colors: resource_colors(&content, &item_colors),
            item_colors,
            item_icons: content
                .definitions
                .iter()
                .filter(|d| d.kind == Kind::Item)
                .filter_map(|d| Some((world.catalog().find(d.id.as_str())?, d.icon.to_string())))
                .collect(),
            appearance: appearance(world, map),
            construction: construction(&content),
            abyss,
            floors: Floors::new(terrain, setup.surface),
            colors: setup.colors,
            pack,
            content: content.clone(),
        };
        let mut presenter = Self {
            buildings: Buildings::new(&content, &effects),
            shared,
            catalog,
            effects,
            sounds: Vec::new(),
            units: Units::default(),
            items: Items::default(),
            corpses: Corpses::default(),
            trees: Trees::new(setup.tree_slots, setup.doodad_slots, setup.statics),
            flights: Flights::default(),
            overhead: Overhead::default(),
            moments: Moments::default(),
            health: Vec::new(),
            previous: Vec::new(),
            last_tick: None,
            scratch: Scratch::default(),
        };
        presenter.preload(world);
        presenter
    }

    /// Models the match will show, loaded up front: everything present at the start, the
    /// rosters of the races playing (with their scaffolds and projectiles), every item
    /// and deposit stage. Anything else (summons) loads when first seen.
    fn preload(&mut self, world: &World) {
        let _span = tracing::trace_span!("presenter_preload").entered();
        let content = self.shared.content.clone();
        let mut stage = stage!(self);
        let mut definitions: BTreeSet<&str> = BTreeSet::new();
        let catalog = world.catalog();
        let mut felling: BTreeSet<String> = BTreeSet::new();
        for e in world.state().entities.iter() {
            definitions.insert(catalog.id(e.definition).as_str());
            if e.resource.as_ref().is_some_and(|r| r.felling.is_some()) {
                let asset = stage
                    .shared
                    .appearance
                    .get(&e.id)
                    .and_then(|a| a.0.clone())
                    .unwrap_or_else(|| catalog.get(e.definition).model.to_string());
                if let Some(file) = content
                    .render_of(catalog.get(e.definition), &asset)
                    .and_then(|a| a.harvest_animation.clone())
                {
                    felling.insert(file);
                }
            }
        }
        // Trees fall in every match: their felling models too.
        for file in felling {
            stage.models.index(stage.shared.pack.as_deref(), &file);
        }
        for slot in &world.setup().slots {
            let race = slot.race.as_deref().unwrap_or(&content.rules.default_race);
            if let Some(race) = content.rules.races.get(race) {
                definitions.extend(race.roster.iter().map(|id| id.as_str()));
                if let Some(style) = &race.construction {
                    stage.asset_model(style.scaffold.as_str());
                }
            }
        }
        for d in &content.definitions {
            if matches!(d.kind, Kind::Item) || d.resource_visuals.is_some() {
                definitions.insert(d.id.as_str());
            }
        }
        for id in definitions {
            let Some(d) = content.definition(id) else {
                continue;
            };
            if matches!(d.kind, Kind::Resource) {
                continue;
            }
            stage.asset_model(d.model.as_str());
            if let Some(visuals) = &d.resource_visuals {
                for stage_asset in &visuals.stages {
                    stage.asset_model(stage_asset.asset.as_str());
                }
                for variant in &visuals.variants {
                    stage.asset_model(variant.as_str());
                }
            }
            if let Some(effect) = content
                .look(d.id.as_str())
                .and_then(|a| a.projectile.clone())
            {
                self.flights.projectile_layers(&mut stage, effect.as_str());
            }
        }
    }

    /// Forgets what the presenter tracked from tick to tick (deaths, corpses, felling trees,
    /// hits, dust, fires, effects in play), keeping its models: the world jumped to another
    /// moment (a replay seek). The next presentation shows that moment afresh.
    pub fn reset(&mut self) {
        self.units.reset();
        self.moments.reset();
        self.buildings.reset();
        self.items.reset();
        self.corpses.reset();
        self.flights.reset();
        self.trees.reset();
        self.previous.clear();
        self.health.clear();
        self.last_tick = None;
        self.overhead.reset();
        self.effects.reset();
    }

    /// Lets the falling bodies take the next tick's step now, on a thread of their own,
    /// while the caller simulates that tick ([`crate::ragdoll::Ragdolls::step_ahead`]). For
    /// a caller whose next [`Presenter::update`] is of a later tick (or follows a reset).
    pub fn step_ahead(&mut self) {
        self.corpses.step_ahead();
    }

    /// Presents one tick. `held(id)` says whether a unit is held inside another entity (a
    /// transport or a garrison, which the view does not mark): it is not drawn.
    pub fn update(
        &mut self,
        world: &World,
        view: &View,
        held: &dyn Fn(EntityId) -> bool,
    ) -> Presentation {
        let _span = tracing::trace_span!("present").entered();
        let tick = view.tick;
        let content = self.shared.content.clone();
        let catalog = world.catalog();
        let mut frame = self.frame(view, catalog);
        let section = tracing::trace_span!("present_prelude").entered();
        let since = self
            .last_tick
            .filter(|&t| t < tick)
            .unwrap_or(tick.saturating_sub(1));
        let prelude = Prelude {
            scripted: view
                .mission
                .iter()
                .flat_map(|m| m.animations.iter().map(|(id, a)| (*id, a)))
                .collect(),
            towers: buildings::towers(view),
            hits: Hits::of(&mut stage!(self), world, view, catalog, since),
            fallen: view.battle.fallen.iter().copied().collect(),
            covered: buildings::covered(&self.shared.construction, view, catalog),
        };
        drop(section);

        let section = tracing::trace_span!("present_entities").entered();
        for e in &view.entities {
            let id = e.id();
            if prelude.fallen.contains(&id) || held(id) || prelude.covered.contains(&id) {
                continue;
            }
            self.entity(&mut frame, &content, &prelude, e);
        }
        drop(section);

        let section = tracing::trace_span!("present_corpses").entered();
        self.buildings.leave(&mut self.effects, tick);
        self.items.leave(&mut self.effects, tick);
        let departed = self.units.leave(&mut self.effects, &frame.seen);
        self.corpses.receive(&stage!(self), world, view, departed);
        // Bodies fall (D114) by the ticks since the last presentation.
        let elapsed = self.last_tick.map_or(0, |last| tick.saturating_sub(last));
        let ragdolls = self.corpses.present(&mut stage!(self), &mut frame, elapsed);
        self.trees.rehide(world);
        drop(section);

        let section = tracing::trace_span!("present_flights").entered();
        self.trees.present(&mut stage!(self), &mut frame);
        self.flights
            .present(&mut stage!(self), &mut frame, &self.units);
        self.flights
            .weapon_effects(&mut stage!(self), &frame, &self.units);
        drop(section);

        let _section = tracing::trace_span!("present_tail").entered();
        self.finish(frame, ragdolls, world, view)
    }

    /// A frame for `view`, its lists taken from the scratch.
    fn frame<'v>(&mut self, view: &'v View, catalog: &'v Catalog) -> Frame<'v> {
        let s = &mut self.scratch;
        let mut seen = std::mem::take(&mut s.seen);
        seen.clear();
        let mut health = std::mem::take(&mut s.health);
        health.clear();
        let mut posed = std::mem::take(&mut s.posed);
        posed.clear();
        Frame {
            tick: view.tick,
            view,
            catalog,
            actors: Vec::with_capacity(view.entities.len() + 64),
            counts: Counts::default(),
            seen,
            fighting: Vec::new(),
            moves: BTreeMap::new(),
            leveled: Vec::new(),
            damaged: Vec::new(),
            posed,
            bodies: Vec::with_capacity(view.entities.len()),
            health,
            sites: BTreeSet::new(),
        }
    }

    /// Presents one entity of the view: where it stands and faces, the hits it took, what
    /// its kind adds, and what the world UI shows of it.
    fn entity<'v: 'a, 'a>(
        &mut self,
        frame: &mut Frame<'v>,
        content: &'a Content,
        prelude: &Prelude<'_>,
        e: &'v EntityView,
    ) {
        let id = e.id();
        let d = frame.catalog.get(e.definition());
        let (asset_id, appearance_scale) = self.shared.look(e, d);
        let Some(asset) = content.render_of(d, &asset_id) else {
            return;
        };
        if asset.scenery_asset.is_some() {
            // Owned trees are rare; they stay in the static scene like neutral ones.
            return;
        }
        let Some(file) = asset.file.as_deref() else {
            return;
        };
        let model = self.catalog.index(self.shared.pack.as_deref(), file);
        let visual_scale = d.model_scale.unwrap_or(1.0);
        let shown = Shown {
            e,
            d,
            asset,
            model,
            info: self.catalog.shared(model),
            scale: (asset.scale.unwrap_or(1.0) * appearance_scale * visual_scale) as f32,
            visual: visual_scale as f32,
            asset_id,
        };
        let rotation_y = yaw(e.public.rotation);
        let mut actor = self.shared.stand(&shown, rotation_y);
        // A confirmed loss of health throws sparks (old `ImpactEffects`).
        if let Some(hp) = e.public.hp.filter(|_| !e.remembered) {
            if found(&self.health, id).is_some_and(|&before| hp < before)
                && matches!(d.kind, Kind::Unit | Kind::Building)
            {
                prelude.hits.strike(
                    &mut self.effects,
                    &shown,
                    actor.position,
                    rotation_y,
                    frame.tick,
                );
            }
            frame.health.push((id, hp));
        }
        let mut stage = stage!(self);
        let shows = match d.kind {
            Kind::Unit => {
                self.units.present(
                    &mut stage,
                    frame,
                    &shown,
                    &mut actor,
                    rotation_y,
                    &prelude.scripted,
                );
                true
            }
            Kind::Building => self.buildings.present(
                &mut stage,
                frame,
                &shown,
                &mut actor,
                prelude.towers.get(&id).copied(),
            ),
            Kind::Item => {
                self.items.present(&mut stage, frame, &shown, &mut actor);
                true
            }
            _ => true,
        };
        if matches!(d.kind, Kind::Unit | Kind::Building | Kind::Item) {
            let mut body = self.shared.body_of(&self.catalog, e, d, &actor, frame.tick);
            body.portrait = asset.portrait.map(|p| canopy_render::PortraitFraming {
                focus: Vec3::new(p.focus[0] as f32, p.focus[1] as f32, p.focus[2] as f32),
                size: p.size as f32,
                turn: p.turn.map(|t| (t as f32).to_radians()),
            });
            frame.bodies.push(body);
        }
        if shows {
            frame.actors.push(actor);
        }
    }

    /// The tick's last steps once everything is presented: fires and dust, level-ups,
    /// effects moved and updated, actors sorted and snapped where they jumped, floating
    /// texts and life's sounds.
    fn finish(
        &mut self,
        mut frame: Frame<'_>,
        ragdolls: Vec<(u64, crate::ragdoll::RagdollPose)>,
        world: &World,
        view: &View,
    ) -> Presentation {
        let tick = frame.tick;
        self.scratch.health =
            std::mem::replace(&mut self.health, std::mem::take(&mut frame.health));
        self.last_tick = Some(tick);
        self.buildings
            .finish(&mut stage!(self), &frame.damaged, &frame.sites);
        for &(hero, at) in &frame.leveled {
            self.units.level_up(&mut stage!(self), hero, at, tick);
        }
        self.effects.relocate(&frame.moves);
        self.units.settle(tick);
        let mut actors = std::mem::take(&mut frame.actors);
        actors.sort_by_key(|a| a.key);
        // The entities' actors lead the sorted list (part 0, layer 0), in id order.
        let entities = actors.partition_point(|a| a.key >> 40 == Part::Entity as u64);
        let mut anchors = std::mem::take(&mut self.scratch.anchors);
        anchors.clear();
        anchors.extend(
            actors[..entities]
                .iter()
                .map(|a| (a.key as u32, a.position)),
        );
        let mut teams = std::mem::take(&mut self.scratch.teams);
        teams.clear();
        teams.extend(
            actors[..entities]
                .iter()
                .filter_map(|a| a.color.map(|c| (a.key as u32, c))),
        );
        self.overhead.point_effects(&mut stage!(self), view);
        let mut effects = self.effects.update(
            view,
            &EffectWorld {
                anchors: &anchors,
                teams: &teams,
                posed: &frame.posed,
                floors: &self.shared.floors,
                missiles: self.flights.missile_poses(),
            },
            world.catalog(),
        );
        effects.lights = overhead::point_lights(&self.shared, view);
        self.sounds.extend(self.effects.take_sounds());
        self.scratch.anchors = anchors;
        self.scratch.teams = teams;
        let mut posed = std::mem::take(&mut frame.posed);
        posed.clear();
        self.scratch.posed = posed;
        self.scratch.seen = std::mem::take(&mut frame.seen);

        // Jumps further than a walk do not interpolate.
        for a in &mut actors {
            if let Some(previous) = found(&self.previous, a.key)
                && previous.distance(a.position) > TELEPORT_DISTANCE
            {
                a.snap = true;
            }
        }
        let mut previous = std::mem::take(&mut self.scratch.previous);
        previous.clear();
        for a in &actors {
            // A key twice (never, but as a map would): the later one's position.
            match previous.last_mut() {
                Some(last) if last.0 == a.key => last.1 = a.position,
                _ => previous.push((a.key, a.position)),
            }
        }
        self.scratch.previous = std::mem::replace(&mut self.previous, previous);
        self.overhead
            .deliveries(&self.shared, view, &frame.bodies, &self.corpses, tick);
        self.overhead.script_texts(&self.shared, view, tick);
        self.moments.sound(&mut stage!(self), view, world.catalog());
        Presentation {
            tick,
            models: self.catalog.names().clone(),
            actors,
            hidden: self.trees.hidden().clone(),
            counts: frame.counts,
            battle: densest(&frame.fighting),
            effects,
            fog: view.fog.clone(),
            bodies: frame.bodies,
            pops: self.overhead.pops().to_vec(),
            sounds: std::mem::take(&mut self.sounds),
            ragdolls,
        }
    }
}

impl Stage<'_> {
    /// The model of render asset `id`, if it has one.
    pub fn asset_model(&mut self, id: &str) -> Option<u32> {
        let file = self.shared.content.asset(id)?.file.clone()?;
        Some(self.models.index(self.shared.pack.as_deref(), &file))
    }
}

impl Shared {
    fn color(&self, owner: Owner) -> Option<[f32; 3]> {
        match owner {
            Owner::Player(slot) => self
                .colors
                .get(usize::from(slot) % self.colors.len().max(1))
                .copied(),
            Owner::Nobody => None,
        }
    }

    /// At `at`, over ground at `floor`: the height a flyer keeps to (over a void, its
    /// ledges' rim) and where something falling there comes to rest (deep in a void).
    pub fn over_void(&self, at: Vec3, floor: f32) -> (f32, f32) {
        let Some(abyss) = &self.abyss else {
            return (floor, floor);
        };
        let origin = self.floors.terrain().field().origin() as f32;
        let (rim, share) = abyss.at(at.x - origin, at.z - origin);
        let keep = floor + (rim.max(floor) - floor) * share;
        let rest = if share > 0.5 { rim - VOID_FALL } else { floor };
        (keep, rest)
    }

    /// The ground falling bodies land on: the drawn ground, inside a void far under its
    /// rim. Vertices a side, heights, and the grid's origin.
    pub fn fall_ground(&self) -> (usize, Vec<f32>, f32) {
        let field = self.floors.terrain().field();
        let mut ground = field.ground().to_vec();
        self.floors.surface().raise(&mut ground);
        if let Some(abyss) = &self.abyss {
            for (i, h) in ground.iter_mut().enumerate() {
                if abyss.state[i] == Abyss::INSIDE {
                    *h = abyss.rim[i] - VOID_FALL;
                }
            }
        }
        (field.vertices() as usize, ground, field.origin() as f32)
    }

    /// The render asset an entity shows now: its form, its placement's appearance, its
    /// depletion stage, or its definition's.
    fn look<'a>(&self, e: &'a EntityView, d: &'a Definition) -> (Cow<'a, str>, f64) {
        let (placed, mut scale) = self
            .appearance
            .get(&e.id())
            .map_or((None, 1.0), |(placed, scale)| (placed.as_ref(), *scale));
        let mut asset = match placed {
            Some(placed) => Cow::Owned(placed.clone()),
            None => Cow::Borrowed(d.model.as_str()),
        };
        if let Some((form, form_scale)) = e.magic.as_ref().and_then(|m| m.form.as_ref()) {
            if let Some(form) = form {
                asset = Cow::Borrowed(form.as_str());
            }
            scale *= form_scale;
        }
        if let (Some(visuals), Some(resource)) = (&d.resource_visuals, &e.public.resource) {
            let initial = resource.initial_amount.or(d.resource_yield).unwrap_or(0);
            let fraction = if resource.amount == 0 {
                0.0
            } else if initial > 0 {
                f64::from(resource.amount) / f64::from(initial)
            } else {
                1.0
            };
            if let Some(stage) = visuals.stages.iter().find(|s| fraction <= s.remaining) {
                asset = Cow::Borrowed(stage.asset.as_str());
            }
        }
        (asset, scale)
    }

    /// Entity `s` standing on its floor facing `rotation_y`, in its owner's colour and
    /// its opacity. A building on sculpted ground stands at the highest point under its
    /// footprint; its foundation (D44) fills down to the rest (D122).
    fn stand(&self, s: &Shown<'_>, rotation_y: f32) -> Actor {
        let (e, d) = (s.e, s.d);
        let (x, z) = cells(e.public.position);
        let mut position = Vec3::new(
            x as f32,
            self.floors
                .floor(e.public.position, e.public.surface.as_deref()),
            z as f32,
        );
        let surface = self.floors.surface();
        if d.kind == Kind::Building
            && e.public.surface.is_none()
            && surface.shaped()
            && let Some(f) = &d.footprint
        {
            let quarter =
                ((f64::from(e.public.rotation) / 1000.0 / 90.0).round() as i64).rem_euclid(2) == 1;
            let (w, h) = (f64::from(f.width) / 2.0, f64::from(f.depth) / 2.0);
            let half = if quarter { [h, w] } else { [w, h] };
            position.y += (surface.highest(x, z, half) - surface.lift(x, z)) as f32;
        }
        let mut actor = Actor::new(
            key(Part::Entity, 0, e.id().0),
            s.model,
            position,
            Quat::from_rotation_y(rotation_y),
            Vec3::splat(s.scale),
        );
        actor.color = self.color(e.public.owner);
        actor.opacity = e.magic.as_ref().map_or(1.0, |m| m.opacity as f32);
        actor
    }

    /// What the world UI shows of a unit or building.
    fn body_of(
        &self,
        models: &ModelCatalog,
        e: &EntityView,
        d: &Definition,
        actor: &Actor,
        tick: u32,
    ) -> Body {
        let terrain = self.floors.terrain();
        let magic = e.magic.as_ref();
        let combat = e.combat.as_ref();
        let economy = e.private.as_ref().map(|p| &p.economy);
        let progress = e
            .public
            .construction
            .and_then(|done| match &d.creation {
                Some(Creation::Construct { work_ticks, .. }) if *work_ticks > 0 => {
                    Some(done as f32 / *work_ticks as f32)
                }
                _ => None,
            })
            .or_else(|| {
                economy
                    .and_then(|w| w.training.as_ref())
                    .filter(|p| p.total > 0)
                    .map(|p| p.done as f32 / p.total as f32)
            });
        let cast = magic.and_then(|m| m.casting.as_ref()).map(|c| {
            let t = tick as f32;
            match c.channel_end {
                Some(end) if tick >= c.resolve_tick => {
                    1.0 - (t - c.resolve_tick as f32) / (end - c.resolve_tick).max(1) as f32
                }
                _ => (t - c.start_tick as f32) / (c.resolve_tick - c.start_tick).max(1) as f32,
            }
            .clamp(0.0, 1.0)
        });
        let rally = economy
            .and_then(|w| w.production.as_ref())
            .and_then(|p| p.rally.as_ref())
            .map(|r| RallyMark {
                x: r.point.x as f32,
                z: r.point.y as f32,
                surface: deck_index(terrain, r.point.surface.as_deref()),
                target: r.target.map(|t| t.0),
            });
        let badges = magic
            .map(|m| {
                m.item_statuses
                    .iter()
                    .map(|s| self.item_icons.get(&s.item).cloned().unwrap_or_default())
                    .collect()
            })
            .unwrap_or_default();
        let [radius, height] = actor.body.unwrap_or([0.45, 1.25]);
        let info = models.get(actor.model);
        Body {
            id: e.id().0,
            key: actor.key,
            position: actor.position,
            building: d.kind == Kind::Building,
            item: d.kind == Kind::Item,
            hero: d.is_hero(),
            relation: e.relation,
            owner: match e.public.owner {
                Owner::Player(slot) => Some(slot),
                Owner::Nobody => None,
            },
            hp: e.public.hp,
            max_hp: combat
                .map(|c| c.stats.max_hp)
                .filter(|&m| m > 0)
                .or_else(|| d.body.as_ref().map(|b| b.max_hp))
                .unwrap_or(0),
            mana: magic.and_then(|m| m.caster.as_ref()).map(|c| c.mana),
            max_mana: magic.map_or(0, |m| m.max_mana),
            radius,
            height,
            remembered: e.remembered,
            hostile: combat.map(|c| c.hostile),
            surface: deck_index(terrain, e.public.surface.as_deref()),
            workforce: economy
                .and_then(|w| w.base.as_ref())
                .map(|w| (w.workers, w.recommended)),
            rally,
            badges,
            progress,
            constructing: e.public.construction.is_some(),
            cast,
            commanded: combat.and_then(|c| c.commanded_target).map(|t| t.0),
            model: actor.model,
            scale: actor.scale.x,
            idle: info
                .state(states::IDLE)
                .map(|st| (st.clip, info.duration(st.clip))),
            portrait: None,
            footprint: d
                .footprint
                .as_ref()
                .filter(|_| d.kind == Kind::Building)
                .map(|f| {
                    let quarter = ((f64::from(e.public.rotation) / 1000.0 / 90.0).round() as i64)
                        .rem_euclid(2)
                        == 1;
                    let (w, h) = (f.width as f32, f.depth as f32);
                    if quarter { [h, w] } else { [w, h] }
                }),
            deposit: e.public.resource.as_ref().is_some_and(|r| r.amount > 0),
            resource_color: self.resource_colors.get(d.id.as_str()).copied(),
            unpowered: !e.remembered && e.work.as_ref().is_some_and(|w| w.unpowered),
            unmapped: e.relation == canopy_sim::teams::Relation::Enemy
                && magic.is_some_and(|m| m.minimap_hidden),
        }
    }
}

/// Map placements' appearance (asset and scale) by entity.
fn appearance(world: &World, map: &UtcMap) -> BTreeMap<EntityId, (Option<String>, f64)> {
    let placements: BTreeMap<&str, &canopy_content::placement::Placement> = map
        .entities
        .iter()
        .chain(&world.terrain().scene().resources)
        .map(|p| (p.id.as_str(), p))
        .collect();
    let mut appearance = BTreeMap::new();
    for e in world.state().entities.iter() {
        if let Some(a) = e
            .placement
            .as_deref()
            .and_then(|id| placements.get(id))
            .and_then(|p| p.appearance.as_ref())
        {
            appearance.insert(
                e.id,
                (
                    a.asset.as_ref().map(|s| s.to_string()),
                    a.scale.unwrap_or(1.0),
                ),
            );
        }
    }
    appearance
}

/// Each race's construction style by the buildings it builds.
fn construction(content: &Content) -> BTreeMap<String, ConstructionPresentation> {
    let mut construction = BTreeMap::new();
    for race in content.rules.races.values() {
        if let Some(style) = &race.construction {
            for id in &race.roster {
                construction.insert(id.to_string(), style.clone());
            }
        }
    }
    construction
}

/// Item colours (linear) by item id, from the items' `presentation.color`.
fn item_colors(content: &Content) -> BTreeMap<String, [f32; 3]> {
    content
        .definitions
        .iter()
        .filter(|d| d.kind == Kind::Item)
        .filter_map(|d| {
            let hex = d.presentation.as_ref()?.color.as_deref()?;
            Some((d.id.to_string(), canopy_colour::hex_to_linear(hex)?))
        })
        .collect()
}

/// Resource colours by building id: each harvested item's colour on the deposits it is
/// gathered from, and on the buildings placed on those deposits.
fn resource_colors(
    content: &Content,
    item_colors: &BTreeMap<String, [f32; 3]>,
) -> BTreeMap<String, [f32; 3]> {
    let definitions = &content.definitions;
    let mut colors = BTreeMap::new();
    for d in definitions.iter().filter(|d| d.kind == Kind::Item) {
        let (Some(color), Some(creation)) = (item_colors.get(d.id.as_str()), &d.creation) else {
            continue;
        };
        for source in creation.harvest_sources() {
            colors.insert(source.to_string(), *color);
        }
    }
    for d in definitions.iter() {
        if let Some(color) = d
            .placement_on
            .as_ref()
            .and_then(|on| colors.get(on.source.as_str()).copied())
        {
            colors.insert(d.id.to_string(), color);
        }
    }
    colors
}
