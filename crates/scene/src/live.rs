//! The live scene: each simulation tick's view turned into posed models (old
//! `SettlementLayer.update`, `HarvestTrees`, `ConstructionScaffold`, `ProjectileEffects`).
//!
//! [`Presenter::update`] runs once per tick on the simulation thread and produces a
//! [`Presentation`]: every model to draw with its transform, owner colour, opacity and
//! blended poses at that tick, plus which static trees are hidden. Everything is a
//! function of ticks (no wall clock), so the same tick presents identically; the render
//! thread interpolates two presentations ([`crate::interpolate`]).
//!
//! What it shows, following the old game:
//! - **Units** stand on their floor (deck or ground), flyers at their flight height,
//!   lookout occupants on the building's firing side and lift; held units are hidden.
//!   Animation follows [`crate::animation`]; workers face their work and carry goods at
//!   their back socket; a hit tilts the body briefly.
//! - **Deaths**: a unit that dies in sight plays its death clip for two seconds where it
//!   fell (flyers drop to the floor), then vanishes. Fallen heroes stay hidden until
//!   revived.
//! - **Buildings** show their depletion stage (deposits) and, while under construction,
//!   the race's scaffold rising from the ground until the reveal point, then retracting.
//! - **Trees** stay in the static scene while standing; once struck they leave it and
//!   play their hit, fall and decay clips at 1× from the felling ticks, then disappear.
//! - **Missiles and shells** fly from the shooter's projectile socket (or 1.5 m above its
//!   floor) to the target along the effect's arc, between launch and impact.
//!
//! New (D46): a melee blow that takes health throws a puff of dust along the swing, and
//! damaged buildings in sight burn ([`crate::damage`]).

use crate::{
    animation::{
        BuildingAnimation, CONTACT, CastTimeline, Poses, TICK_SECONDS, UnitAnimation, UnitInputs,
        attack_phase,
    },
    damage::{Damaged, Fires},
    effects::{
        BladeSample, EffectDirector, EffectScene, EffectSnapshot, HitDust, ModelRef, Play,
        ScriptedLight, Spark,
    },
    models::{ModelCatalog, ModelInfo},
    obstruction::Hull,
    state_effects::{Doing, Mount, StateCues, ease_activity},
};
use canopy_assets::{Matrix3x4, Pack};
use canopy_content::map::UtcMap;
use canopy_content::{
    Content,
    effects::Layer as EffectLayer,
    game::{
        ConstructionPresentation, Creation, Definition, Kind, RenderAsset, Socket, StateEffect,
        WorkAnimation,
    },
    placement::Owner,
};
use canopy_sim::{
    World,
    catalog::Catalog,
    combat::{Missile, Shell},
    entity::{EntityId, Milli},
    terrain::Terrain,
    view::{EntityView, View},
    vision::Sighting,
};
use glam::{EulerRot, Quat, Vec3};
use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

/// Ticks a death stays on screen (old corpse `remaining: 2` seconds).
pub const CORPSE_TICKS: u32 = 80;
/// Ticks a body that fell as a ragdoll (D114) stays: it lies a while, then sinks into the
/// ground over the last [`SINK_TICKS`].
pub const FALLEN_TICKS: u32 = 240;
pub const SINK_TICKS: u32 = 48;
/// A flyer's corpse falls `15 t²` metres after `t` seconds (old corpse fall).
pub const CORPSE_FALL: f32 = 7.5;
/// How far under a void's rim what falls in comes to rest: under any abyss's floor
/// (`AbyssLook::depth`, 64 m at most), out of sight.
pub const VOID_FALL: f32 = 72.0;
/// Moving further than this in one tick is a jump, not a walk: no interpolation.
pub const TELEPORT_DISTANCE: f32 = 1.5;
/// The socket carried goods hang from (old `socket_back` convention).
pub const CARGO_SOCKET: &str = "socket_back";
/// Carried goods are shown at this fraction of their model (old cargo scale).
pub const CARGO_SCALE: f32 = 0.7;
/// Missiles start this far above the shooter's floor without a socket.
pub const LAUNCH_HEIGHT: f32 = 0.75;
/// Height above the target's floor where missiles land; shells land on the ground.
pub const MISSILE_IMPACT_HEIGHT: f32 = 0.5;
pub const SHELL_IMPACT_HEIGHT: f32 = 0.1;

/// What a presented model is, the high bits of its key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
pub enum Part {
    Entity = 0,
    Corpse = 1,
    Scaffold = 2,
    Cargo = 3,
    Tree = 4,
    Missile = 5,
    Shell = 6,
}

/// A stable identity across ticks: part, layer and id.
pub fn key(part: Part, layer: u8, id: u32) -> u64 {
    (u64::from(part as u8) << 40) | (u64::from(layer) << 32) | u64::from(id)
}

/// One posed model at one tick.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Actor {
    pub key: u64,
    pub model: u32,
    pub position: Vec3,
    pub rotation: Quat,
    pub scale: Vec3,
    pub color: Option<[f32; 3]>,
    pub opacity: f32,
    pub poses: Poses,
    /// Do not interpolate from the previous tick (a jump).
    pub snap: bool,
    /// Selection body: circle radius and pick height in metres (units and buildings).
    pub body: Option<[f32; 2]>,
    /// How much a building or unit works, 0 at rest to 1: its active emission (D65).
    pub activity: f32,
    /// A tower's turret yaw in model space (radians), when it has one.
    pub aim: Option<f32>,
}

/// The walking surface number of a deck name (0: the ground; unknown decks walk the
/// ground).
pub fn deck_index(terrain: &Terrain, surface: Option<&str>) -> u32 {
    surface
        .and_then(|name| terrain.deck_id(name))
        .map_or(0, |id| u32::from(id.0) + 1)
}

/// Water and walking heights for what lies on them: the terrain's water and ground,
/// and the simulation's bridge decks.
pub struct SceneWater<'a> {
    pub desc: &'a canopy_render::terrain::TerrainDesc,
    pub terrain: &'a Terrain,
}

impl canopy_render::water::WaterField for SceneWater<'_> {
    fn water(&self, x: f32, z: f32) -> f32 {
        self.desc.water(x, z)
    }

    fn walk(&self, x: f32, z: f32, surface: u32) -> f32 {
        let deck = surface
            .checked_sub(1)
            .and_then(|i| self.terrain.surfaces()?.decks().get(i as usize));
        match deck {
            Some(deck) => self
                .terrain
                .floor(f64::from(x), f64::from(z), Some(&deck.id))
                .map_or_else(|| self.desc.walk(x, z, 0), |h| h as f32),
            None => self.desc.walk(x, z, 0),
        }
    }
}

impl Actor {
    fn new(key: u64, model: u32, position: Vec3, rotation: Quat, scale: Vec3) -> Self {
        Self {
            key,
            model,
            position,
            rotation,
            scale,
            color: None,
            opacity: 1.0,
            poses: Poses::default(),
            snap: false,
            body: None,
            activity: 0.0,
            aim: None,
        }
    }
}

/// Static trees hidden by the live scene, by their index in the static instance list.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct HiddenStatics {
    /// Advances when any bit changes.
    pub revision: u32,
    pub bits: Arc<Vec<u64>>,
}

impl HiddenStatics {
    pub fn get(&self, index: usize) -> bool {
        self.bits
            .get(index / 64)
            .is_some_and(|w| w & (1 << (index % 64)) != 0)
    }
}

/// Counts for logs.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Counts {
    pub units: u32,
    pub buildings: u32,
    pub corpses: u32,
    pub felling: u32,
    pub missiles: u32,
    pub shells: u32,
}

/// Everything the renderer draws of one tick's live scene.
#[derive(Debug, Clone, Default)]
pub struct Presentation {
    pub tick: u32,
    /// Model entries by index (append-only across ticks).
    pub models: Arc<Vec<String>>,
    /// Sorted by key.
    pub actors: Vec<Actor>,
    pub hidden: HiddenStatics,
    pub counts: Counts,
    /// The centre (x, z) of the largest fight: units swinging, by 16-cell neighbourhood.
    pub battle: Option<[f32; 2]>,
    /// Spell and combat effects playing at this tick.
    pub effects: EffectSnapshot,
    /// The viewer's fog of war (`None` for observers).
    pub fog: Option<canopy_sim::view::FogView>,
    /// Units and buildings the world UI may mark, by id.
    pub bodies: Vec<Body>,
    /// Goods that arrived in the viewer's stock in the last [`POP_TICKS`], oldest first.
    pub pops: Vec<Pop>,
    /// What units and buildings sound like this tick (D97).
    pub sounds: Vec<crate::sounds::SoundCue>,
    /// Bodies falling as ragdolls (D114), by actor key (sorted): their parts' poses.
    pub ragdolls: Vec<(u64, crate::ragdoll::RagdollPose)>,
}

/// Ticks a delivery's floating text lives: it rises and fades over them.
pub const POP_TICKS: u32 = 48;

/// A delivery's text colour for an item that declares none (`#rrggbb`).
const POP_INK: u32 = 0xf2dfb1;

/// The colour of a deny's jeer (sRGB).
const DENY_INK: u32 = 0xff786e;

/// Goods arriving in the viewer's own stock, shown as a "+N" rising where they arrived:
/// a worker's load at the drop-off, a building's income above it.
#[derive(Debug, Clone, PartialEq)]
pub struct Pop {
    /// Where the text starts (world metres).
    pub position: Vec3,
    pub text: String,
    /// The item's colour (linear).
    pub color: [f32; 3],
    /// The presented tick it arrived on.
    pub tick: u32,
    /// Its size against a delivery's.
    pub size: f32,
}

/// A rally point (cells) of a producer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RallyMark {
    pub x: f32,
    pub z: f32,
    pub surface: u32,
    /// A unit or resource it follows.
    pub target: Option<u32>,
}

/// What the world UI shows of a unit or building at a tick (old `SettlementLayer`
/// overlays: vital bars, circles, rallies, the mine label, badges).
#[derive(Debug, Clone, PartialEq)]
pub struct Body {
    pub id: u32,
    /// Its model's key in `actors` (absent while a scaffold stands for it).
    pub key: u64,
    /// Where it stands at this tick.
    pub position: Vec3,
    pub building: bool,
    /// An item on the ground: picked and ringed, but no minimap dot.
    pub item: bool,
    pub hero: bool,
    pub relation: canopy_sim::teams::Relation,
    pub owner: Option<u8>,
    pub hp: Option<u32>,
    pub max_hp: u32,
    /// Known to its owner (and observers).
    pub mana: Option<u32>,
    pub max_mana: u32,
    /// Selection circle radius and pick height (metres).
    pub radius: f32,
    pub height: f32,
    pub remembered: bool,
    /// Fights the viewer's side unprompted.
    pub hostile: Option<bool>,
    /// Walking surface (0 the ground, `n` the deck `n − 1`).
    pub surface: u32,
    /// Workers gathering for a base, and how many it wants.
    pub workforce: Option<(u32, u32)>,
    pub rally: Option<RallyMark>,
    /// Icon assets of its item statuses.
    pub badges: Vec<String>,
    /// Construction or training progress, 0–1.
    pub progress: Option<f32>,
    /// A building still under construction.
    pub constructing: bool,
    /// Cast progress, 0–1 (a channel counts down).
    pub cast: Option<f32>,
    /// Its owner's attack order target.
    pub commanded: Option<u32>,
    /// Its model, scale and idle clip (index, seconds): the portrait.
    pub model: u32,
    pub scale: f32,
    pub idle: Option<(u16, f32)>,
    /// Its model's own close portrait framing (asset.json `display.portrait`).
    pub portrait: Option<canopy_render::PortraitFraming>,
    /// A building's footprint on the map (cells, turned by its rotation): the minimap.
    pub footprint: Option<[f32; 2]>,
    /// A deposit with something left to harvest.
    pub deposit: bool,
    /// The colour (linear) of the resource this building yields, as a deposit or standing
    /// on one (`placementOn`): the minimap draws it so.
    pub resource_color: Option<[f32; 3]>,
    /// A building that needs power stands outside its owner's network (D66).
    pub unpowered: bool,
    /// An enemy kept off the viewer's minimap (a `minimapHidden` status, D215).
    pub unmapped: bool,
}

/// Resource colours by building id: each harvested item's colour on the deposits it is
/// gathered from, and on the buildings placed on those deposits.
fn resource_colors(
    world: &World,
    item_colors: &BTreeMap<String, [f32; 3]>,
) -> BTreeMap<String, [f32; 3]> {
    let definitions = &world.catalog().content.definitions;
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

/// The foundations drawn under the buildings of `bodies` (D44): each footprint on the
/// ground at its building's base height.
pub fn foundations(
    bodies: &[Body],
    out: &mut Vec<canopy_render::terrain::foundations::Foundation>,
) {
    out.clear();
    out.extend(bodies.iter().filter(|b| b.surface == 0).filter_map(|b| {
        let [w, d] = b.footprint?;
        Some(canopy_render::terrain::foundations::Foundation {
            center: [b.position.x, b.position.z],
            half: [w / 2.0, d / 2.0],
            base: b.position.y,
        })
    }));
}

/// Walking heights with the foundations' mounds: ground marks of the world UI (rings,
/// rally routes) drape over a mound instead of vanishing under it (D44).
pub struct FoundationGround<'a> {
    pub ground: &'a dyn canopy_render::water::WaterField,
    pub foundations: &'a [canopy_render::terrain::foundations::Foundation],
    /// Where each foundation's mound may lie ([`FoundationIndex::build`] of `foundations`).
    pub index: &'a FoundationIndex,
}

/// The ground each foundation's mound may cover (`Foundation::bounds`), bucketed in a
/// coarse grid so a height looks only at the foundations near it.
#[derive(Debug, Clone, Default)]
pub struct FoundationIndex {
    /// Per foundation: `[min x, max x, min z, max z]`.
    bounds: Vec<[f32; 4]>,
    /// The grid's corner, its columns and rows of [`FoundationIndex::CELL`] units.
    origin: [f32; 2],
    columns: usize,
    rows: usize,
    /// Per cell, its range in `items` (foundation indices, ascending).
    starts: Vec<u32>,
    items: Vec<u32>,
}

impl FoundationIndex {
    /// Units a side of a grid cell.
    const CELL: f32 = 8.0;

    /// Indexes `foundations` (replacing what was indexed).
    pub fn build(&mut self, foundations: &[canopy_render::terrain::foundations::Foundation]) {
        self.bounds.clear();
        self.bounds.extend(foundations.iter().map(|f| {
            let (min, max) = f.bounds();
            [min.x, max.x, min.z, max.z]
        }));
        self.starts.clear();
        self.items.clear();
        let (mut x0, mut z0, mut x1, mut z1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for b in &self.bounds {
            x0 = x0.min(b[0]);
            x1 = x1.max(b[1]);
            z0 = z0.min(b[2]);
            z1 = z1.max(b[3]);
        }
        if self.bounds.is_empty() || !(x1 >= x0 && z1 >= z0) {
            (self.columns, self.rows) = (0, 0);
            return;
        }
        self.origin = [x0, z0];
        self.columns = self.cell(x1, 0) as usize + 1;
        self.rows = self.cell(z1, 1) as usize + 1;
        // Counting sort: each foundation into every cell its bounds touch.
        let cells = self.columns * self.rows;
        let mut counts = vec![0u32; cells + 1];
        let origin = self.origin;
        let span = move |b: &[f32; 4]| {
            let cell = |v: f32, axis: usize| ((v - origin[axis]) / Self::CELL).floor() as usize;
            (cell(b[0], 0), cell(b[1], 0), cell(b[2], 1), cell(b[3], 1))
        };
        for b in &self.bounds {
            let (cx0, cx1, cz0, cz1) = span(b);
            for cz in cz0..=cz1 {
                for cx in cx0..=cx1 {
                    counts[cz * self.columns + cx + 1] += 1;
                }
            }
        }
        for c in 0..cells {
            counts[c + 1] += counts[c];
        }
        self.items.resize(counts[cells] as usize, 0);
        let mut next = counts.clone();
        for (i, b) in self.bounds.iter().enumerate() {
            let (cx0, cx1, cz0, cz1) = span(b);
            for cz in cz0..=cz1 {
                for cx in cx0..=cx1 {
                    let c = cz * self.columns + cx;
                    self.items[next[c] as usize] = i as u32;
                    next[c] += 1;
                }
            }
        }
        self.starts = counts;
    }

    /// The grid column (`axis` 0) or row (1) of `v`, unclamped.
    fn cell(&self, v: f32, axis: usize) -> f32 {
        ((v - self.origin[axis]) / Self::CELL).floor()
    }

    /// The foundations whose bounds hold `(x, z)`, in ascending order.
    fn at(&self, x: f32, z: f32) -> impl Iterator<Item = usize> + '_ {
        let (cx, cz) = (self.cell(x, 0), self.cell(z, 1));
        let inside = cx >= 0.0 && cz >= 0.0 && cx < self.columns as f32 && cz < self.rows as f32;
        let range = if inside {
            let c = cz as usize * self.columns + cx as usize;
            self.starts[c] as usize..self.starts[c + 1] as usize
        } else {
            0..0
        };
        self.items[range]
            .iter()
            .map(|&i| i as usize)
            .filter(move |&i| {
                let b = &self.bounds[i];
                (b[0]..=b[1]).contains(&x) && (b[2]..=b[3]).contains(&z)
            })
    }
}

impl canopy_render::water::WaterField for FoundationGround<'_> {
    fn water(&self, x: f32, z: f32) -> f32 {
        self.ground.water(x, z)
    }

    fn walk(&self, x: f32, z: f32, surface: u32) -> f32 {
        let floor = self.ground.walk(x, z, surface);
        if surface != 0 {
            return floor;
        }
        let ground = |x: f32, z: f32| self.ground.walk(x, z, 0);
        self.index
            .at(x, z)
            .filter_map(|i| self.foundations[i].surface(x, z, &ground))
            .fold(floor, f32::max)
    }
}

/// The centre of the densest group of `points` (16-cell buckets and their neighbours).
pub fn densest(points: &[[f32; 2]]) -> Option<[f32; 2]> {
    let bucket = |p: &[f32; 2]| ((p[0] / 16.0).floor() as i32, (p[1] / 16.0).floor() as i32);
    let mut counts: BTreeMap<(i32, i32), u32> = BTreeMap::new();
    for p in points {
        *counts.entry(bucket(p)).or_default() += 1;
    }
    let near = |a: (i32, i32), b: (i32, i32)| (a.0 - b.0).abs() <= 1 && (a.1 - b.1).abs() <= 1;
    let score = |b: (i32, i32)| -> u32 {
        counts
            .iter()
            .filter(|(k, _)| near(**k, b))
            .map(|(_, c)| c)
            .sum()
    };
    let best = counts
        .keys()
        .copied()
        .max_by_key(|&b| (score(b), std::cmp::Reverse(b)))?;
    let group: Vec<&[f32; 2]> = points.iter().filter(|p| near(bucket(p), best)).collect();
    let n = group.len() as f32;
    Some([
        group.iter().map(|p| p[0]).sum::<f32>() / n,
        group.iter().map(|p| p[1]).sum::<f32>() / n,
    ])
}

impl Presentation {
    pub fn actor(&self, key: u64) -> Option<&Actor> {
        self.actors
            .binary_search_by_key(&key, |a| a.key)
            .ok()
            .map(|i| &self.actors[i])
    }
}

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
    pub surface: std::sync::Arc<crate::surface::GroundSurface>,
}

/// Where a unit last stood, for its death.
#[derive(Debug, Clone)]
struct Tracked {
    asset: String,
    model: u32,
    animation: Option<UnitAnimation>,
    actor: Actor,
    /// The flight floor while airborne.
    floor: Option<f32>,
    garrison: Option<EntityId>,
    seen: u32,
    /// Its state effects, and the activity of its active glow (D65); the asset's effects
    /// and sockets, kept for its death clip's events.
    cues: StateCues,
    activity: f32,
    effects: Option<Arc<[StateEffect]>>,
    sockets: Option<Arc<[Socket]>>,
    /// Where it stood when last presented (tick, cells), and its smoothed ground speed
    /// (metres per second) while moving: stride-matched gaits.
    ground: Option<(u32, f64, f64)>,
    speed: Option<f32>,
}

/// Smoothing of a unit's measured ground speed per tick.
const SPEED_SMOOTHING: f32 = 0.35;

/// A built building's animation and the state effects it is playing (D65).
#[derive(Debug, Clone)]
struct BuildingTrack {
    model: u32,
    animation: Option<BuildingAnimation>,
    cues: StateCues,
    /// Eases towards 1 while it works and back to 0 at rest.
    activity: f32,
    seen: u32,
    /// A turret's bearing in model space (radians).
    aim: f32,
}

/// An item on the ground and the effects it plays (D90: the glint of dropped loot).
#[derive(Debug, Clone)]
struct ItemTrack {
    cues: StateCues,
    seen: u32,
}

/// What a tower's crew does this tick.
#[derive(Debug, Clone, Copy, Default)]
struct Tower {
    /// A shot left this tick.
    fired: bool,
    /// Where its target stands (cells).
    target: Option<[f32; 2]>,
}

/// Radians a turret turns per tick (about 7 a second).
const TURRET_TURN: f32 = 0.18;

#[derive(Debug, Clone)]
struct Corpse {
    actor: Actor,
    animation: Option<UnitAnimation>,
    died: u32,
    fall: Option<(f32, f32)>,
    /// The asset's effects and sockets: events of the death clip play them (a machine's
    /// crash).
    effects: Option<Arc<[StateEffect]>>,
    sockets: Option<Arc<[Socket]>>,
    cues: StateCues,
    /// Physics took the body over (or it never will: no ragdoll, or too many falling).
    handed: bool,
    /// How the lethal blow throws it (D114), when known: world units per second.
    push: Option<Vec3>,
}

/// A projectile effect layer as drawn.
#[derive(Debug, Clone)]
struct Layer {
    model: u32,
    arc: f32,
    local: Quat,
    size: f32,
    offset: Vec3,
}

/// Construction dust of one building (old `ConstructionScaffold` dust timing).
#[derive(Debug, Clone, Default)]
struct Dust {
    progress: Option<f64>,
    last: f64,
    next: f64,
    cues: Vec<u32>,
}

/// The blade sockets melee ribbons follow (old convention).
pub const BLADE_BASE: &str = "socket_blade_base";
pub const BLADE_TIP: &str = "socket_blade_tip";
/// The part of a swing that leaves a ribbon (old `MeleeTrails`: phase 0.43–0.69).
pub const BLADE_PHASE: (f32, f32) = (0.43, 0.69);
/// Blade samples per tick (the old ribbons sampled every frame).
const BLADE_SUBSTEPS: u32 = 4;

/// A unit's model and pose this tick, for effect sockets.
struct Posed {
    info: Arc<ModelInfo>,
    clip: Option<(u16, f32)>,
    position: Vec3,
    rotation: Quat,
    scale: Vec3,
}

/// What effects see of the scene this tick.
/// The tick's entities for its effects, each list in id order.
struct EffectWorld<'a> {
    anchors: &'a [(u32, Vec3)],
    teams: &'a [(u32, [f32; 3])],
    posed: &'a [(u32, Posed)],
    terrain: &'a Terrain,
    surface: &'a crate::surface::GroundSurface,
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
        let (x, y) = cells(position);
        let lift = if surface.is_none() {
            self.surface.lift(x, y)
        } else {
            0.0
        };
        (self
            .terrain
            .floor(x, y, surface)
            .unwrap_or_else(|| self.terrain.field().sample(x, y))
            + lift) as f32
    }

    fn missile_pose(&self, cast: u32) -> Option<(Vec3, Vec3)> {
        self.missiles.get(&cast).copied()
    }

    fn team(&self, entity: u32) -> Option<[f32; 3]> {
        found(self.teams, entity).copied()
    }
}

/// The value of `key` in `list` (in key order, each key once).
fn found<K: Ord, V>(list: &[(K, V)], key: K) -> Option<&V> {
    list.binary_search_by(|(k, _)| k.cmp(&key))
        .ok()
        .map(|i| &list[i].1)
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

/// Old dust randomness: a hash of the building and tick, never the simulation's stream.
fn dust_random(seed: u32, salt: u32) -> f32 {
    let mut n = seed ^ (salt + 1).wrapping_mul(0x85eb_ca6b);
    n = (n ^ (n >> 16)).wrapping_mul(0x7feb_352d);
    n = (n ^ (n >> 15)).wrapping_mul(0x846c_a68b);
    (f64::from(n ^ (n >> 16)) / 4_294_967_296.0) as f32
}

pub struct Presenter {
    content: Arc<Content>,
    terrain: Arc<Terrain>,
    /// The ground as drawn, sculpted (D122).
    surface: Arc<crate::surface::GroundSurface>,
    pack: Option<Arc<Pack>>,
    pub catalog: ModelCatalog,
    colors: Vec<[f32; 3]>,
    /// Map placements' appearance by entity.
    appearance: BTreeMap<EntityId, (Option<String>, f64)>,
    construction: BTreeMap<String, ConstructionPresentation>,
    units: BTreeMap<EntityId, Tracked>,
    buildings: BTreeMap<EntityId, BuildingTrack>,
    items: BTreeMap<EntityId, ItemTrack>,
    corpses: BTreeMap<EntityId, Corpse>,
    /// Bodies falling (D114).
    ragdolls: crate::ragdoll::Ragdolls,
    /// The map's voids over the simulation's ground, when it has any: flyers keep to their
    /// rims and what falls in sinks out of sight.
    abyss: Option<canopy_content::map::blocks::Abyss>,
    origins: BTreeMap<(Part, u32), (u32, Vec3)>,
    /// Weapon flights whose launch effect played (with their launch tick).
    fired: BTreeMap<(Part, u32), u32>,
    /// Missiles whose impact effect played (with their launch tick).
    struck: BTreeMap<u32, u32>,
    /// Sounds asked for this tick (D97), and what their moments are told from: the
    /// newest unit seen (later ones are new), the buildings standing as sites, the tick
    /// deaths were last heard up to.
    sound_cues: Vec<crate::sounds::SoundCue>,
    /// Each hero's level as last shown, and the level-up effects following their hero
    /// (its cues, until this tick).
    levels: BTreeMap<EntityId, u32>,
    rising: Vec<(EntityId, Vec<u32>, u32)>,
    newest_unit: Option<u32>,
    /// The newest map script text cue shown (`FloatingText.Show`).
    script_text: Option<u32>,
    sites: BTreeSet<EntityId>,
    heard_deaths: Option<u32>,
    projectiles: BTreeMap<String, Vec<Layer>>,
    tree_slots: BTreeMap<EntityId, usize>,
    doodad_slots: BTreeMap<String, usize>,
    /// The doodads hidden as of the last view.
    doodads_hidden: Vec<String>,
    hidden: HiddenStatics,
    felling: BTreeMap<EntityId, Sighting>,
    chunks: Option<Arc<[Arc<[Sighting]>]>>,
    /// Where each actor stood as last presented, by key (in key order).
    previous: Vec<(u64, Vec3)>,
    pub effects: EffectDirector,
    /// Health as last presented, for hit sparks (in id order).
    health: Vec<(EntityId, u32)>,
    /// The lists a presentation fills, kept for the next one (no allocations a tick).
    scratch: Scratch,
    dust: BTreeMap<EntityId, Dust>,
    /// Construction dust effect and interval by building definition.
    dust_effects: BTreeMap<String, (usize, u32)>,
    /// Weapon missiles carrying an ability cast this tick: position and direction.
    missile_poses: BTreeMap<u32, (Vec3, Vec3)>,
    /// Icon assets of item definitions.
    item_icons: BTreeMap<canopy_sim::catalog::Def, String>,
    /// Fires of damaged buildings.
    fires: Fires,
    /// Solid meshes of burning buildings' models, by model (fire spots sit on them).
    hulls: BTreeMap<u32, Option<Arc<Hull>>>,
    /// The tick presented last (melee blows landed since then throw dust).
    last_tick: Option<u32>,
    /// Deliveries still rising (`Presentation::pops`).
    pops: Vec<Pop>,
    /// Item colours (linear) by item id, from the items' `presentation.color`.
    item_colors: BTreeMap<String, [f32; 3]>,
    /// Resource colours (linear) by building id: the deposits a coloured item is harvested
    /// from and the buildings placed on them.
    resource_colors: BTreeMap<String, [f32; 3]>,
    /// The world jumped (a replay seek): the next presentation rebuilds the hidden trees
    /// from the world instead of from the change since the last one.
    jumped: bool,
    /// Effects a mission plays at points (`mission.effect_at`), by key: the play's start
    /// tick and its cues.
    point_effects: BTreeMap<String, (u32, Vec<u32>)>,
}

/// A melee blow that lands this tick.
/// A weapon effect to play: effect, from, to, flight ticks, homing target, seed id, tick,
/// and whether it is a launch (else an impact).
type WeaponCue = (usize, Vec3, Vec3, f64, Option<u32>, u32, u32, bool);

#[derive(Debug, Clone, Copy)]
struct Blow {
    /// The striker's facing on the ground (unit).
    direction: Vec3,
    power: f32,
    seed: u32,
    /// The striker's impact effect (`presentation.impactEffect`).
    effect: Option<usize>,
}

fn yaw(millidegrees: i32) -> f32 {
    (f64::from(millidegrees) / 1000.0).to_radians() as f32
}

fn cells(p: Milli) -> (f64, f64) {
    (
        f64::from(p.x) / f64::from(Milli::CELL),
        f64::from(p.y) / f64::from(Milli::CELL),
    )
}

/// Applies a 3×4 row-major affine to a point.
pub(crate) fn affine_point(m: &Matrix3x4, p: Vec3) -> Vec3 {
    Vec3::new(
        m[0] * p.x + m[1] * p.y + m[2] * p.z + m[3],
        m[4] * p.x + m[5] * p.y + m[6] * p.z + m[7],
        m[8] * p.x + m[9] * p.y + m[10] * p.z + m[11],
    )
}

fn affine_rotation(m: &Matrix3x4) -> Quat {
    let x = Vec3::new(m[0], m[4], m[8]).normalize_or_zero();
    let y = Vec3::new(m[1], m[5], m[9]).normalize_or_zero();
    let z = Vec3::new(m[2], m[6], m[10]).normalize_or_zero();
    Quat::from_mat3(&glam::Mat3::from_cols(x, y, z)).normalize()
}

/// The scaffold's rise and the building's reveal at construction `progress` (old
/// `constructionPose`).
pub fn construction_pose(progress: f64, c: &ConstructionPresentation) -> (f64, bool) {
    let p = if progress.is_finite() {
        progress.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let rise = if p < c.reveal_at {
        p / c.reveal_at
    } else {
        (1.0 - (p - c.reveal_at) / (c.retract_until - c.reveal_at)).max(0.0)
    };
    (rise, p >= c.reveal_at)
}

/// The model file of an effect layer's model reference (`<asset>/geometry[_n].glb`).
fn layer_model_path(content: &Content, asset: &str, index: u32) -> Option<String> {
    content.asset_file(asset, canopy_content::assets::FileRole::Geometry, index)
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
        // Map placements' appearance (asset and scale) by entity.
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
        let mut construction = BTreeMap::new();
        for race in content.rules.races.values() {
            if let Some(style) = &race.construction {
                for id in &race.roster {
                    construction.insert(id.to_string(), style.clone());
                }
            }
        }
        let words = setup.statics.div_ceil(64);
        let mut catalog = ModelCatalog::default();
        let table = effects.unwrap_or_else(|| EffectDirector::table(pack.as_deref()));
        let directing = tracing::trace_span!("presenter_effects").entered();
        let effects = EffectDirector::new(&content, table.clone(), |name| {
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
        let mut dust_effects = BTreeMap::new();
        for race in content.rules.races.values() {
            if let Some(style) = &race.construction
                && let Some(effect) = table.find(style.dust_effect.as_str())
            {
                for id in &race.roster {
                    dust_effects.insert(id.to_string(), (effect, style.dust_interval_ticks));
                }
            }
        }
        let abyss = canopy_content::map::blocks::Blocks::of(&map.authoring.terrain)
            .and_then(Result::ok)
            .and_then(|b| b.abyss(world.terrain().field().ground()));
        let mut presenter = Self {
            abyss,
            content,
            terrain: world.terrain().clone(),
            surface: setup.surface,
            pack,
            catalog,
            colors: setup.colors,
            appearance,
            construction,
            units: BTreeMap::new(),
            buildings: BTreeMap::new(),
            items: BTreeMap::new(),
            corpses: BTreeMap::new(),
            ragdolls: crate::ragdoll::Ragdolls::default(),
            origins: BTreeMap::new(),
            fired: BTreeMap::new(),
            struck: BTreeMap::new(),
            sound_cues: Vec::new(),
            levels: BTreeMap::new(),
            rising: Vec::new(),
            newest_unit: None,
            script_text: None,
            sites: BTreeSet::new(),
            heard_deaths: None,
            projectiles: BTreeMap::new(),
            tree_slots: setup.tree_slots,
            doodad_slots: setup.doodad_slots,
            doodads_hidden: Vec::new(),
            hidden: HiddenStatics {
                revision: 0,
                bits: Arc::new(vec![0; words]),
            },
            felling: BTreeMap::new(),
            chunks: None,
            previous: Vec::new(),
            effects,
            health: Vec::new(),
            scratch: Scratch::default(),
            dust: BTreeMap::new(),
            dust_effects,
            missile_poses: BTreeMap::new(),
            item_icons: world
                .catalog()
                .content
                .definitions
                .iter()
                .filter(|d| d.kind == Kind::Item)
                .filter_map(|d| Some((world.catalog().find(d.id.as_str())?, d.icon.to_string())))
                .collect(),
            fires: Fires::default(),
            hulls: BTreeMap::new(),
            last_tick: None,
            pops: Vec::new(),
            item_colors: world
                .catalog()
                .content
                .definitions
                .iter()
                .filter(|d| d.kind == Kind::Item)
                .filter_map(|d| {
                    let hex = d
                        .presentation
                        .as_ref()?
                        .color
                        .as_deref()?
                        .strip_prefix('#')?;
                    let rgb = u32::from_str_radix(hex, 16).ok()?;
                    Some((d.id.to_string(), crate::world_ui::linear(rgb)))
                })
                .collect(),
            jumped: false,
            point_effects: BTreeMap::new(),
            resource_colors: BTreeMap::new(),
        };
        presenter.resource_colors = resource_colors(world, &presenter.item_colors);
        presenter.preload(world);
        presenter
    }

    /// Models the match will show, loaded up front: everything present at the start, the
    /// rosters of the races playing (with their scaffolds and projectiles), every item
    /// and deposit stage. Anything else (summons) loads when first seen.
    fn preload(&mut self, world: &World) {
        let _span = tracing::trace_span!("presenter_preload").entered();
        let content = self.content.clone();
        let mut definitions: BTreeSet<&str> = BTreeSet::new();
        let catalog = world.catalog();
        let mut felling: BTreeSet<String> = BTreeSet::new();
        for e in world.state().entities.iter() {
            definitions.insert(catalog.id(e.definition).as_str());
            if e.resource.as_ref().is_some_and(|r| r.felling.is_some()) {
                let asset = self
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
            self.catalog.index(self.pack.as_deref(), &file);
        }
        for slot in &world.setup().slots {
            let race = slot.race.as_deref().unwrap_or(&content.rules.default_race);
            if let Some(race) = content.rules.races.get(race) {
                definitions.extend(race.roster.iter().map(|id| id.as_str()));
                if let Some(style) = &race.construction {
                    self.asset_model(style.scaffold.as_str());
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
            self.asset_model(d.model.as_str());
            if let Some(visuals) = &d.resource_visuals {
                for stage in &visuals.stages {
                    self.asset_model(stage.asset.as_str());
                }
                for variant in &visuals.variants {
                    self.asset_model(variant.as_str());
                }
            }
            if let Some(effect) = content
                .look(d.id.as_str())
                .and_then(|a| a.projectile.clone())
            {
                self.projectile_layers(effect.as_str());
            }
        }
    }

    /// Forgets what the presenter tracked from tick to tick (deaths, corpses, felling trees,
    /// hits, dust, fires, effects in play), keeping its models: the world jumped to another
    /// moment (a replay seek). The next presentation shows that moment afresh.
    pub fn reset(&mut self) {
        self.units.clear();
        self.levels.clear();
        self.rising.clear();
        self.newest_unit = None;
        self.sites.clear();
        self.heard_deaths = None;
        self.buildings.clear();
        self.items.clear();
        self.corpses.clear();
        self.ragdolls.clear();
        self.origins.clear();
        self.felling.clear();
        self.chunks = None;
        self.previous.clear();
        self.health.clear();
        self.dust.clear();
        self.missile_poses.clear();
        self.fires = Fires::default();
        self.last_tick = None;
        self.pops.clear();
        self.effects.reset();
        self.point_effects.clear();
        self.jumped = true;
    }

    /// Lets the falling bodies take the next tick's step now, on a thread of their own,
    /// while the caller simulates that tick ([`crate::ragdoll::Ragdolls::step_ahead`]). For
    /// a caller whose next [`Presenter::update`] is of a later tick (or follows a reset).
    pub fn step_ahead(&mut self) {
        self.ragdolls.step_ahead();
    }

    /// The model of render asset `id`, if it has one.
    fn asset_model(&mut self, id: &str) -> Option<u32> {
        let file = self.content.asset(id)?.file.clone()?;
        Some(self.catalog.index(self.pack.as_deref(), &file))
    }

    fn projectile_layers(&mut self, effect: &str) -> Vec<Layer> {
        if let Some(layers) = self.projectiles.get(effect) {
            return layers.clone();
        }
        let content = self.content.clone();
        let mut layers = Vec::new();
        if let Some(effect_def) = content.effects.iter().find(|e| e.id.as_str() == effect) {
            for layer in effect_def.layers.iter().filter(|l| l.enabled) {
                if let Some(drawn) = self.layer(&content, layer) {
                    layers.push(drawn);
                }
            }
        }
        self.projectiles.insert(effect.to_owned(), layers.clone());
        layers
    }

    /// A projectile effect layer's model as drawn: the model its Mesh draws, turned and
    /// sized as the layer says, where its Shape places it, arcing as it travels.
    fn layer(&mut self, content: &Content, layer: &EffectLayer) -> Option<Layer> {
        let track = canopy_fx::track::track(&layer.graph).ok()??;
        let (asset, index, rotation) = track.outputs.iter().find_map(|o| match o {
            canopy_fx::track::Output::Mesh {
                model,
                index,
                rotation,
                ..
            } => Some((model.as_str(), *index, *rotation)),
            _ => None,
        })?;
        let path = layer_model_path(content, asset, index)?;
        let offset = layer.offset.as_ref().map_or(Vec3::ZERO, |o| {
            Vec3::new(o.x as f32, o.y as f32, o.z as f32)
        }) + Vec3::from_array(track.offset);
        let size = match track.size {
            canopy_fx::track::Scalar::Fixed(size) => size,
            _ => 1.0,
        };
        Some(Layer {
            model: self.catalog.index(self.pack.as_deref(), &path),
            arc: layer
                .travel
                .as_ref()
                .and_then(|t| t.arc_height)
                .unwrap_or(0.0) as f32,
            local: Quat::from_euler(EulerRot::XYZ, rotation[0], rotation[1], rotation[2]),
            size,
            offset,
        })
    }

    fn color(&self, owner: Owner) -> Option<[f32; 3]> {
        match owner {
            Owner::Player(slot) => self
                .colors
                .get(usize::from(slot) % self.colors.len().max(1))
                .copied(),
            Owner::Nobody => None,
        }
    }

    fn floor(&self, position: Milli, surface: Option<&str>) -> f32 {
        let (x, y) = cells(position);
        let lift = if surface.is_none() {
            self.surface.lift(x, y)
        } else {
            0.0
        };
        (self
            .terrain
            .floor(x, y, surface)
            .unwrap_or_else(|| self.terrain.field().sample(x, y))
            + lift) as f32
    }

    /// At `at`, over ground at `floor`: the height a flyer keeps to (over a void, its
    /// ledges' rim) and where something falling there comes to rest (deep in a void).
    fn over_void(&self, at: Vec3, floor: f32) -> (f32, f32) {
        let Some(abyss) = &self.abyss else {
            return (floor, floor);
        };
        let origin = self.terrain.field().origin() as f32;
        let (rim, share) = abyss.at(at.x - origin, at.z - origin);
        let keep = floor + (rim.max(floor) - floor) * share;
        let rest = if share > 0.5 { rim - VOID_FALL } else { floor };
        (keep, rest)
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

    /// Presents one tick. `held(id)` says whether a unit is held inside another entity
    /// (the view does not carry it yet).
    pub fn update(
        &mut self,
        world: &World,
        view: &View,
        held: &dyn Fn(EntityId) -> bool,
    ) -> Presentation {
        let _span = tracing::trace_span!("present").entered();
        let tick = view.tick;
        let content = self.content.clone();
        let catalog = world.catalog();
        let mut actors: Vec<Actor> = Vec::with_capacity(view.entities.len() + 64);
        let mut counts = Counts::default();
        let fallen: BTreeSet<EntityId> = view.battle.fallen.iter().copied().collect();
        // Units shown this tick, in id order.
        let mut seen = std::mem::take(&mut self.scratch.seen);
        seen.clear();
        let mut fighting: Vec<[f32; 2]> = Vec::new();
        // The view's entities are in id order: found there, not in a map made each tick.
        let by_id = |id: EntityId| view.entity(id);
        // Animations a mission scene asked for.
        let scripted: BTreeMap<EntityId, &canopy_sim::mission::cinema::Animation> = view
            .mission
            .iter()
            .flat_map(|m| m.animations.iter().map(|(id, a)| (*id, a)))
            .collect();
        // Towers fight through their crew (D68): what each lookout's crew aims at, and
        // whether it fired this tick, for the tower's attack clip and turret.
        let section = tracing::trace_span!("present_prelude").entered();
        let mut towers: BTreeMap<EntityId, Tower> = BTreeMap::new();
        for a in &view.entities {
            let Some(combat) = a.combat.as_ref() else {
                continue;
            };
            let (Some(host), Some(attack)) = (combat.garrison, combat.attack.as_ref()) else {
                continue;
            };
            let target = attack
                .target
                .and_then(by_id)
                .map(|t| cells(t.public.position));
            let tower = towers.entry(host).or_default();
            tower.fired |= attack.impact == tick;
            if tower.target.is_none() {
                tower.target = target.map(|(x, z)| [x as f32, z as f32]);
            }
        }
        // Who swings at whom (the first released swing), for the direction of hit sparks.
        let mut attackers: BTreeMap<EntityId, (f64, f64)> = BTreeMap::new();
        for a in &view.entities {
            if let Some(attack) = a.combat.as_ref().and_then(|c| c.attack.as_ref())
                && attack.released
                && let Some(target) = attack.target
            {
                attackers
                    .entry(target)
                    .or_insert_with(|| cells(a.public.position));
            }
        }
        // Melee blows landed since the last presentation, by target (a view of tick `t`
        // shows the steps before `t`, so a blow at its impact tick shows one tick later):
        // each throws dust along the swing when it takes health.
        let since = self
            .last_tick
            .filter(|&t| t < tick)
            .unwrap_or(tick.saturating_sub(1));
        let mut blows: BTreeMap<EntityId, Vec<Blow>> = BTreeMap::new();
        {
            let senses = world.senses();
            for a in view.entities.iter().filter(|a| !a.remembered) {
                if let Some(attack) = a.combat.as_ref().and_then(|c| c.attack.as_ref())
                    && attack.released
                    && attack.impact >= since
                    && attack.impact < tick
                    && let Some(target) = attack.target
                    && senses.combat.weapon(a.definition()).is_some_and(|w| {
                        matches!(w.delivery, canopy_sim::combat::rules::Delivery::Melee)
                    })
                {
                    let d = catalog.get(a.definition());
                    let facing = yaw(a.public.rotation);
                    let scale = d.model_scale.unwrap_or(1.0) as f32;
                    let effect = self
                        .content
                        .look(d.id.as_str())
                        .and_then(|l| l.impact_effect.as_ref())
                        .and_then(|e| self.effects.find(e.as_str()));
                    if let Some(sounds) = self
                        .content
                        .look(d.id.as_str())
                        .and_then(|l| l.sounds.as_deref())
                        && let Some(t) = by_id(target)
                    {
                        let (x, z) = cells(t.public.position);
                        crate::sounds::of_moment(
                            &mut self.sound_cues,
                            sounds,
                            canopy_content::sounds::Moment::Impact,
                            [x as f32, z as f32],
                        );
                    }
                    blows.entry(target).or_default().push(Blow {
                        direction: Vec3::new(facing.sin(), 0.0, facing.cos()),
                        power: scale * if d.is_hero() { 1.2 } else { 1.0 },
                        seed: a.id().0.wrapping_mul(0x9e37_79b1) ^ attack.started,
                        effect,
                    });
                }
            }
        }
        // Looping state effects onto their sockets this tick.
        let mut moves: BTreeMap<u32, Vec3> = BTreeMap::new();
        let mut leveled: Vec<(EntityId, Vec3)> = Vec::new();
        let mut damaged: Vec<Damaged> = Vec::new();
        // Posed models by entity, in id order (the view's).
        let mut posed = std::mem::take(&mut self.scratch.posed);
        posed.clear();
        let mut bodies: Vec<Body> = Vec::with_capacity(view.entities.len());
        // Health shown this tick, in id order.
        let mut health = std::mem::take(&mut self.scratch.health);
        health.clear();
        let mut building: BTreeSet<EntityId> = BTreeSet::new();
        // A deposit under a building placed on it is drawn as that building (D62), once the
        // building shows: under its scaffold the deposit stays until the building is revealed.
        let mut covered = view.covered(catalog);
        if !covered.is_empty() {
            let rising: BTreeSet<(i32, i32)> = view
                .entities
                .iter()
                .filter_map(|e| {
                    let d = catalog.get(e.definition());
                    d.placement_on.as_ref()?;
                    let progress = e.public.construction?;
                    let style = self.construction.get(d.id.as_str())?;
                    let total = match &d.creation {
                        Some(Creation::Construct { work_ticks, .. }) if *work_ticks > 0 => {
                            *work_ticks
                        }
                        _ => return None,
                    };
                    let (_, revealed) =
                        construction_pose(f64::from(progress) / f64::from(total), style);
                    (!revealed).then_some((e.public.position.x, e.public.position.y))
                })
                .collect();
            covered.retain(|id| {
                view.entity(*id)
                    .is_none_or(|e| !rising.contains(&(e.public.position.x, e.public.position.y)))
            });
        }

        drop(section);
        let section = tracing::trace_span!("present_entities").entered();
        for e in &view.entities {
            let id = e.id();
            if fallen.contains(&id) || held(id) || covered.contains(&id) {
                continue;
            }
            let d = catalog.get(e.definition());
            let (asset_id, appearance_scale) = self.look(e, d);
            let Some(asset) = content.render_of(d, &asset_id) else {
                continue;
            };
            if asset.scenery_asset.is_some() {
                // Owned trees are rare; they stay in the static scene like neutral ones.
                continue;
            }
            let Some(file) = asset.file.as_deref() else {
                continue;
            };
            let model = self.catalog.index(self.pack.as_deref(), file);
            let info = self.catalog.shared(model);
            let visual_scale = d.model_scale.unwrap_or(1.0);
            let scale = (asset.scale.unwrap_or(1.0) * appearance_scale * visual_scale) as f32;
            let mut position = {
                let (x, z) = cells(e.public.position);
                Vec3::new(
                    x as f32,
                    self.floor(e.public.position, e.public.surface.as_deref()),
                    z as f32,
                )
            };
            // A building on sculpted ground stands at the highest point under its footprint;
            // its foundation (D44) fills down to the rest (D122).
            if d.kind == Kind::Building
                && e.public.surface.is_none()
                && self.surface.shaped()
                && let Some(f) = &d.footprint
            {
                let (x, z) = cells(e.public.position);
                let quarter = ((f64::from(e.public.rotation) / 1000.0 / 90.0).round() as i64)
                    .rem_euclid(2)
                    == 1;
                let (w, h) = (f64::from(f.width) / 2.0, f64::from(f.depth) / 2.0);
                let half = if quarter { [h, w] } else { [w, h] };
                position.y += (self.surface.highest(x, z, half) - self.surface.lift(x, z)) as f32;
            }
            let mut rotation_y = yaw(e.public.rotation);
            let entity_key = key(Part::Entity, 0, id.0);
            let mut actor = Actor::new(
                entity_key,
                model,
                position,
                Quat::from_rotation_y(rotation_y),
                Vec3::splat(scale),
            );
            actor.color = self.color(e.public.owner);
            actor.opacity = e.magic.as_ref().map_or(1.0, |m| m.opacity as f32);
            let mut hide = false;
            // A confirmed loss of health throws sparks (old `ImpactEffects`).
            if let Some(hp) = e.public.hp.filter(|_| !e.remembered) {
                if found(&self.health, id).is_some_and(|&before| hp < before)
                    && matches!(d.kind, Kind::Unit | Kind::Building)
                {
                    let (x, z) = cells(e.public.position);
                    let angle = attackers.get(&id).map_or(rotation_y, |&(ax, az)| {
                        ((x - ax) as f32).atan2((z - az) as f32)
                    });
                    let lift = if d.kind == Kind::Building {
                        0.85
                    } else {
                        0.55 * visual_scale as f32
                    };
                    self.effects.spark(Spark {
                        entity: id.0,
                        position: position + Vec3::Y * lift,
                        tick: f64::from(tick),
                        angle,
                        power: if d.is_hero() { 0.7 } else { 0.5 },
                    });
                    // Dust where each melee blow landed: on the struck body's near side,
                    // about waist high, blown along the striker's swing.
                    if let Some(blows) = blows.get(&id) {
                        let [radius, height] =
                            Self::body(d, asset.health_height, visual_scale as f32, &info, scale);
                        let lift = if d.kind == Kind::Building {
                            0.45
                        } else {
                            (height * 0.35).clamp(0.2, 0.8)
                        };
                        for blow in blows {
                            // At the body's edge facing the striker.
                            let near = if d.kind == Kind::Building {
                                radius * 0.8
                            } else {
                                radius * 0.9
                            };
                            let at = position - blow.direction * near + Vec3::Y * lift;
                            self.effects.hit_dust(HitDust {
                                position: at,
                                tick: f64::from(tick),
                                direction: blow.direction,
                                lift,
                                power: blow.power,
                                seed: blow.seed,
                            });
                            if let Some(effect) = blow.effect {
                                self.effects.play(Play {
                                    effect,
                                    tick: f64::from(tick),
                                    seed: blow.seed,
                                    at,
                                    from: Some(at - blow.direction),
                                });
                            }
                        }
                    }
                }
                health.push((id, hp));
            }
            match d.kind {
                Kind::Unit => {
                    counts.units += 1;
                    seen.push(id);
                    let combat = e.combat.as_ref();
                    let magic = e.magic.as_ref();
                    if combat.is_some_and(|c| c.attack.is_some()) {
                        fighting.push([position.x, position.z]);
                    }
                    let flight = magic.and_then(|m| m.flight).map(|cm| cm as f32 / 100.0);
                    let mut floor = position.y;
                    if let Some(f) = flight {
                        // Over a void a flyer keeps to its ledges' rim, and falls in.
                        let (keep, rest) = self.over_void(position, floor);
                        position.y = keep + f;
                        floor = rest;
                    }
                    let garrison = combat.and_then(|c| c.garrison);
                    if let Some(host) = garrison.and_then(by_id) {
                        let host_def = catalog.get(host.definition());
                        if let Some(g) = &host_def.garrison {
                            let host_scale = self.appearance.get(&host.id()).map_or(1.0, |a| a.1);
                            let radius = (g.lookout_radius.unwrap_or(0.0) * host_scale) as f32;
                            position.x += rotation_y.sin() * radius;
                            position.z += rotation_y.cos() * radius;
                            position.y += g.height as f32;
                        }
                    }
                    let tracked = self.units.entry(id).or_insert_with(|| Tracked {
                        asset: String::new(),
                        model,
                        animation: None,
                        actor,
                        floor: None,
                        garrison,
                        seen: tick,
                        cues: StateCues::default(),
                        activity: 0.0,
                        ground: None,
                        speed: None,
                        effects: None,
                        sockets: None,
                    });
                    if tracked.asset != asset_id || tracked.model != model {
                        tracked.asset = asset_id.to_string();
                        tracked.effects = asset.effects.as_deref().map(Arc::from);
                        tracked.sockets = asset.sockets.as_deref().map(Arc::from);
                        tracked.model = model;
                        tracked.animation = UnitAnimation::new(&info);
                        tracked.cues.stop(&mut self.effects);
                        actor.snap = true;
                    }
                    let moving = e.motion.is_some_and(|m| m.moving);
                    {
                        // Ground speed from the last presented position (stride matching).
                        let (x, z) = cells(e.public.position);
                        tracked.speed = match tracked.ground {
                            Some((t, px, pz)) if moving && t < tick && tick - t <= 4 => {
                                let step = ((x - px).powi(2) + (z - pz).powi(2)).sqrt() as f32
                                    / (tick - t) as f32;
                                let raw = step / TICK_SECONDS;
                                if step > TELEPORT_DISTANCE {
                                    tracked.speed
                                } else {
                                    Some(
                                        tracked
                                            .speed
                                            .map_or(raw, |s| s + (raw - s) * SPEED_SMOOTHING),
                                    )
                                }
                            }
                            _ if moving => tracked.speed,
                            _ => None,
                        };
                        tracked.ground = Some((tick, x, z));
                    }
                    if tracked.garrison != garrison {
                        actor.snap = true;
                        tracked.garrison = garrison;
                    }
                    let work = e.work.as_ref();
                    let cast = magic.and_then(|m| m.casting.as_ref()).and_then(|c| {
                        let ability = content.abilities.abilities.get(usize::from(c.ability.0))?;
                        let presentation = &ability.presentation;
                        Some((
                            c.ability.0,
                            &presentation.animations,
                            CastTimeline {
                                start: c.start_tick,
                                release: c.resolve_tick,
                                finish: c.finish_tick,
                                channel_end: c.channel_end,
                            },
                        ))
                    });
                    let mut events: Vec<String> = Vec::new();
                    let work_state = work.and_then(|w| w.pose).map(|p| {
                        (
                            match p.animation {
                                WorkAnimation::Build => "build",
                                WorkAnimation::Chop => "chop",
                            },
                            p.cycle,
                            p.target,
                        )
                    });
                    if let Some(animation) = &mut tracked.animation {
                        let inputs = UnitInputs {
                            tick,
                            moving,
                            strolling: e.motion.is_some_and(|m| m.strolling),
                            charging: combat.is_some_and(|c| c.charging),
                            attack: combat
                                .and_then(|c| c.attack.as_ref())
                                .map(|a| (a.started, a.impact, a.ends)),
                            hp: e.public.hp,
                            cast,
                            carrying: work.is_some_and(|w| w.cargo.is_some()),
                            work: work_state.map(|(s, c, _)| (s, c)),
                            works: asset
                                .character
                                .as_ref()
                                .is_some_and(|c| c.as_str() == "base"),
                            cast_contact: asset.cast_contact.map(|c| c as f32),
                            speed: tracked.speed.map(|s| s / scale.max(1e-3)),
                            scripted: scripted
                                .get(&id)
                                .map(|a| (a.name.as_str(), a.start, a.looping)),
                        };
                        let mut decision = animation.step(&info, &inputs);
                        events = std::mem::take(&mut decision.events);
                        if decision.face_work
                            && let Some((_, _, target)) = work_state
                        {
                            let (tx, tz) = cells(target);
                            let (x, z) = cells(e.public.position);
                            rotation_y = ((tx - x) as f32).atan2((tz - z) as f32);
                        }
                        actor.poses = animation.animator.poses(&info);
                        let recoil = animation.recoil(tick);
                        actor.rotation = Quat::from_rotation_y(rotation_y)
                            * Quat::from_rotation_x(-0.10 * recoil);
                        position += Quat::from_rotation_y(rotation_y)
                            * Vec3::new(0.0, 0.0, -0.045 * recoil);
                    } else {
                        actor.rotation = Quat::from_rotation_y(rotation_y);
                    }
                    actor.position = position;
                    if let Some(animation) = &tracked.animation {
                        posed.push((
                            id.0,
                            Posed {
                                info: self.catalog.shared(model),
                                clip: Some(animation.animator.current()),
                                position,
                                rotation: actor.rotation,
                                scale: actor.scale,
                            },
                        ));
                        // Melee blade ribbons through the middle of the swing.
                        if let (Some(attack), Some(state)) = (
                            combat.and_then(|c| c.attack.as_ref()),
                            info.state(crate::animation::states::ATTACK),
                        ) && animation.animator.state() == crate::animation::states::ATTACK
                            && info.sockets.iter().any(|s| s == BLADE_BASE)
                            && info.sockets.iter().any(|s| s == BLADE_TIP)
                        {
                            let contact = state.contact.unwrap_or(CONTACT);
                            let duration = info.duration(state.clip);
                            for k in (0..BLADE_SUBSTEPS).rev() {
                                let at = tick as f32 - k as f32 / BLADE_SUBSTEPS as f32;
                                let phase = attack_phase(
                                    at,
                                    attack.started,
                                    attack.impact,
                                    attack.ends,
                                    contact,
                                );
                                if phase < BLADE_PHASE.0 || phase > BLADE_PHASE.1 {
                                    continue;
                                }
                                let time = phase.min(0.999_999) * duration;
                                let world = |socket| {
                                    info.socket(socket, state.clip, time).map(|m| {
                                        position
                                            + actor.rotation
                                                * (affine_point(&m, Vec3::ZERO) * actor.scale)
                                    })
                                };
                                if let (Some(base), Some(tip)) =
                                    (world(BLADE_BASE), world(BLADE_TIP))
                                {
                                    self.effects.blade(
                                        id.0,
                                        attack.started,
                                        BladeSample {
                                            tick: f64::from(at),
                                            base,
                                            tip,
                                        },
                                    );
                                }
                            }
                        }
                    }
                    // A unit works while it moves, fights, casts or works: its active glow
                    // and its state and event effects (D65).
                    let charging = combat.is_some_and(|c| c.charging);
                    let working = moving
                        || charging
                        || combat.is_some_and(|c| c.attack.is_some())
                        || cast.is_some()
                        || work_state.is_some();
                    tracked.activity = ease_activity(tracked.activity, working);
                    actor.activity = tracked.activity;
                    if let Some(sounds) = asset.sounds.as_deref() {
                        let state = tracked
                            .animation
                            .as_ref()
                            .map_or(crate::animation::states::IDLE, |a| a.animator.state());
                        let casting = cast.is_some();
                        let in_state = |s: &str| match s {
                            "always" => true,
                            "move" => moving || charging,
                            "cast" => casting || s == state,
                            _ => s == state,
                        };
                        crate::sounds::of_state(
                            &mut self.sound_cues,
                            sounds,
                            id.0,
                            true,
                            &in_state,
                            &events,
                            position,
                        );
                    }
                    // A hero gaining a level shines (rules `levelUp`), the light following it.
                    if d.is_hero()
                        && let Some(level) = combat.map(|c| c.stats.level)
                        && self
                            .levels
                            .insert(id, level)
                            .is_some_and(|before| level > before)
                    {
                        leveled.push((id, position));
                    }
                    for (_, cues, _) in self.rising.iter().filter(|(hero, _, _)| *hero == id) {
                        for &cue in cues {
                            moves.insert(cue, position);
                        }
                    }
                    if let Some(effects) = asset.effects.as_deref() {
                        let state = tracked
                            .animation
                            .as_ref()
                            .map_or(crate::animation::states::IDLE, |a| a.animator.state());
                        let casting = cast.is_some();
                        let in_state = |s: &str| match s {
                            "always" => true,
                            "move" => moving || charging,
                            "cast" => casting || s == state,
                            _ => s == state,
                        };
                        let mount = Mount {
                            info: &info,
                            sockets: asset.sockets.as_deref(),
                            clip: tracked
                                .animation
                                .as_ref()
                                .map_or((0, 0.0), |a| a.animator.current()),
                            position,
                            rotation: actor.rotation,
                            scale: actor.scale,
                            aim: None,
                        };
                        tracked.cues.update(
                            &mut self.effects,
                            effects,
                            id.0,
                            tick,
                            &Doing {
                                shown: true,
                                in_state: &in_state,
                                events: &events,
                            },
                            &mount,
                            &mut moves,
                        );
                    }
                    actor.body = Some(Self::body(
                        d,
                        asset.health_height,
                        visual_scale as f32,
                        &info,
                        scale,
                    ));
                    tracked.floor = flight.map(|_| floor);
                    tracked.seen = tick;
                    tracked.actor = actor;
                    let current = tracked.animation.as_ref().map(|a| a.animator.current());
                    // Carried goods at the back socket (or the old fixed offset).
                    // A fruit kind's own chunk (D167), else the item's model.
                    if let Some(cargo) = work.and_then(|w| w.cargo.as_ref())
                        && let Some(item) = content.definition(cargo.item.as_str())
                        && let Some(item_asset) = cargo
                            .model
                            .as_ref()
                            .and_then(|m| content.asset(m.as_str()))
                            .or_else(|| content.look(item.id.as_str()))
                        && let Some(item_file) = item_asset.file.clone()
                    {
                        let item_model = self.catalog.index(self.pack.as_deref(), &item_file);
                        let item_scale = CARGO_SCALE * item_asset.scale.unwrap_or(1.0) as f32;
                        let socket =
                            current.and_then(|(clip, time)| info.socket(CARGO_SOCKET, clip, time));
                        let rest = info
                            .clips
                            .first()
                            .and_then(|_| info.socket(CARGO_SOCKET, 0, 0.0));
                        let (offset, turn) = match (socket, rest) {
                            (Some(now), Some(rest)) => (
                                affine_point(&now, Vec3::ZERO) * scale,
                                affine_rotation(&now) * affine_rotation(&rest).inverse(),
                            ),
                            _ => (
                                Vec3::new(0.0, 0.52, 0.24) * visual_scale as f32,
                                Quat::IDENTITY,
                            ),
                        };
                        let world_scale = if socket.is_some() {
                            scale
                        } else {
                            visual_scale as f32
                        };
                        let mut goods = Actor::new(
                            key(Part::Cargo, 0, id.0),
                            item_model,
                            actor.position + actor.rotation * offset,
                            actor.rotation * turn,
                            Vec3::splat(world_scale * item_scale),
                        );
                        goods.snap = actor.snap;
                        goods.opacity = actor.opacity;
                        actors.push(goods);
                    }
                }
                Kind::Building => {
                    counts.buildings += 1;
                    let mut show_body = true;
                    if let Some(progress) = e.public.construction
                        && let Some(style) = self.construction.get(d.id.as_str()).cloned()
                    {
                        let total = match &d.creation {
                            Some(Creation::Construct { work_ticks, .. }) => *work_ticks,
                            _ => 0,
                        };
                        let p = if total > 0 {
                            f64::from(progress) / f64::from(total)
                        } else {
                            1.0
                        };
                        let (rise, revealed) = construction_pose(p, &style);
                        show_body = revealed;
                        building.insert(id);
                        self.construction_dust(
                            e,
                            d.id.as_str(),
                            &info,
                            scale,
                            &style,
                            (p, rise),
                            (position, actor.rotation),
                            tick,
                        );
                        if rise > 0.0
                            && let Some(scaffold) = self.asset_model(style.scaffold.as_str())
                        {
                            let sinfo = self.catalog.shared(scaffold);
                            let bmin = Vec3::from_array(info.rest_min) * scale;
                            let bmax = Vec3::from_array(info.rest_max) * scale;
                            let pad = style.padding as f32 * 2.0;
                            let size = (bmax - bmin) + Vec3::splat(pad);
                            let centre = (bmin + bmax) * 0.5;
                            let smin = Vec3::from_array(sinfo.rest_min);
                            let smax = Vec3::from_array(sinfo.rest_max);
                            let source = (smax - smin).max(Vec3::splat(0.001));
                            let fit = size / source;
                            let origin = (smin + smax) * 0.5;
                            let ground = bmin.y.min(0.0);
                            let buried = size.y * (1.0 - rise as f32);
                            let local = Vec3::new(
                                centre.x - origin.x * fit.x,
                                ground - buried - smin.y * fit.y,
                                centre.z - origin.z * fit.z,
                            );
                            let mut s = Actor::new(
                                key(Part::Scaffold, 0, id.0),
                                scaffold,
                                position + actor.rotation * local,
                                actor.rotation,
                                fit,
                            );
                            s.color = actor.color;
                            actors.push(s);
                        }
                    }
                    actor.body = Some(Self::body(
                        d,
                        asset.health_height,
                        visual_scale as f32,
                        &info,
                        scale,
                    ));
                    hide = !show_body;
                    if e.public.construction.is_none() && !info.missing {
                        // A network node pressurises the network while it powers it (D66).
                        let node = d
                            .network
                            .as_ref()
                            .is_some_and(|n| n.role == canopy_content::game::NetworkRole::Node);
                        self.animate_building(
                            e,
                            (asset, node, towers.get(&id).copied()),
                            model,
                            &info,
                            &mut actor,
                            (&mut posed, &mut moves),
                            tick,
                        );
                    }
                    // Built buildings in sight burn when damaged (deposits and mines do not).
                    let max_hp = e
                        .combat
                        .as_ref()
                        .map(|c| c.stats.max_hp)
                        .filter(|&m| m > 0)
                        .or_else(|| d.body.as_ref().map(|b| b.max_hp));
                    if e.public.construction.is_none()
                        && e.public.resource.is_none()
                        && !e.remembered
                        && let (Some(hp), Some(max_hp)) = (e.public.hp, max_hp)
                        && hp > 0
                        && max_hp > 0
                        && !info.missing
                    {
                        damaged.push(Damaged {
                            entity: id.0,
                            model,
                            health: hp as f32 / max_hp as f32,
                            position,
                            rotation: actor.rotation,
                            scale,
                        });
                    }
                }
                Kind::Item => {
                    // Picked by the model as drawn, on a lake bed too: the bounds' height
                    // and half their widest side.
                    let w = (info.rest_max[0] - info.rest_min[0])
                        .max(info.rest_max[2] - info.rest_min[2]);
                    let h = info.rest_max[1] - info.rest_min[1];
                    actor.body = Some([(w * 0.5 * scale).max(0.15), (h * scale).max(0.15)]);
                    // It plays its `always` effects while it lies in sight (D90).
                    if let Some(effects) = asset.effects.as_deref() {
                        let track = self.items.entry(id).or_insert_with(|| ItemTrack {
                            cues: StateCues::default(),
                            seen: tick,
                        });
                        track.seen = tick;
                        let mount = Mount {
                            info: &info,
                            sockets: asset.sockets.as_deref(),
                            clip: (0, 0.0),
                            position: actor.position,
                            rotation: actor.rotation,
                            scale: actor.scale,
                            aim: None,
                        };
                        let always = |s: &str| s == "always";
                        track.cues.update(
                            &mut self.effects,
                            effects,
                            id.0,
                            tick,
                            &Doing {
                                shown: !e.remembered && !hide,
                                in_state: &always,
                                events: &[],
                            },
                            &mount,
                            &mut moves,
                        );
                    }
                }
                _ => {}
            }
            if matches!(d.kind, Kind::Unit | Kind::Building | Kind::Item) {
                let mut body = self.body_of(e, d, &actor, tick);
                body.portrait = asset.portrait.map(|p| canopy_render::PortraitFraming {
                    focus: Vec3::new(p.focus[0] as f32, p.focus[1] as f32, p.focus[2] as f32),
                    size: p.size as f32,
                    turn: p.turn.map(|t| (t as f32).to_radians()),
                });
                bodies.push(body);
            }
            if !hide {
                actors.push(actor);
            }
        }

        drop(section);
        let section = tracing::trace_span!("present_corpses").entered();
        // Units that left the view: deaths in sight become corpses; the rest vanish.
        let stale: Vec<EntityId> = self
            .buildings
            .iter()
            .filter(|(_, b)| b.seen != tick)
            .map(|(&id, _)| id)
            .collect();
        for id in stale {
            let mut track = self.buildings.remove(&id).expect("listed");
            track.cues.stop(&mut self.effects);
        }
        // Items picked up or out of the view stop glinting.
        let lifted: Vec<EntityId> = self
            .items
            .iter()
            .filter(|(_, t)| t.seen != tick)
            .map(|(&id, _)| id)
            .collect();
        for id in lifted {
            let mut track = self.items.remove(&id).expect("listed");
            track.cues.stop(&mut self.effects);
        }
        let gone: Vec<EntityId> = self
            .units
            .keys()
            .copied()
            .filter(|id| seen.binary_search(id).is_err())
            .collect();
        for id in gone {
            let mut tracked = self.units.remove(&id).expect("listed");
            tracked.cues.stop(&mut self.effects);
            let died = view.deaths.iter().any(|c| c.sighting.id == id);
            if !died || tracked.seen + 1 < tick {
                continue;
            }
            let mut animation = tracked.animation;
            if let Some(a) = &mut animation {
                a.die(self.catalog.get(tracked.model));
            }
            let push = self.lethal_push(world, view, id, tracked.actor.position);
            let mut actor = tracked.actor;
            actor.key = key(Part::Corpse, 0, id.0);
            actor.snap = false;
            self.corpses.insert(
                id,
                Corpse {
                    actor,
                    animation,
                    died: tick,
                    fall: tracked.floor.map(|f| (tracked.actor.position.y, f)),
                    effects: tracked.effects,
                    sockets: tracked.sockets,
                    cues: StateCues::default(),
                    handed: false,
                    push,
                },
            );
        }
        // Bodies fall (D114) by the ticks since the last presentation.
        let elapsed = self.last_tick.map_or(0, |last| tick.saturating_sub(last));
        self.ragdolls.step(elapsed);
        let effects = &mut self.effects;
        let ragdolls = &mut self.ragdolls;
        self.corpses.retain(|id, c| {
            let fell = ragdolls.contains(id.0);
            let keep = tick < c.died + if fell { FALLEN_TICKS } else { CORPSE_TICKS };
            if !keep {
                c.cues.stop(effects);
                ragdolls.remove(id.0);
            }
            keep
        });
        let mut ragdoll_poses = Vec::new();
        let corpse_ids: Vec<EntityId> = self.corpses.keys().copied().collect();
        for id in corpse_ids {
            let model_info = {
                let c = &self.corpses[&id];
                self.catalog.shared(c.actor.model)
            };
            let c = self.corpses.get_mut(&id).expect("listed");
            let mut events = Vec::new();
            if tick > c.died
                && let Some(a) = &mut c.animation
            {
                let before = a.animator.current();
                a.animator.update(&model_info, TICK_SECONDS);
                if a.animator.state() == crate::animation::states::DEATH {
                    events = crate::animation::crossed(
                        &model_info,
                        crate::animation::states::DEATH,
                        before,
                        a.animator.current(),
                    );
                }
            }
            if let Some(effects) = c.effects.as_deref()
                && !events.is_empty()
            {
                // The death clip's events play their effects (a machine's crash).
                let _span = tracing::trace_span!("death_events").entered();
                let mount = Mount {
                    info: &model_info,
                    sockets: c.sockets.as_deref(),
                    clip: c
                        .animation
                        .as_ref()
                        .map_or((0, 0.0), |a| a.animator.current()),
                    position: c.actor.position,
                    rotation: c.actor.rotation,
                    scale: c.actor.scale,
                    aim: None,
                };
                c.cues.update(
                    &mut self.effects,
                    effects,
                    id.0,
                    tick,
                    &Doing {
                        shown: true,
                        in_state: &|_| false,
                        events: &events,
                    },
                    &mount,
                    &mut moves,
                );
            }
            if let Some(a) = &c.animation {
                c.actor.poses = a.animator.poses(&model_info);
            }
            // A moment into its death clip the body falls under physics (D114), pushed
            // back from what it faced: what killed it.
            if !c.handed && tick >= c.died + crate::ragdoll::HANDOVER_TICKS {
                c.handed = true;
                if let (Some(ragdoll), Some(a)) = (&model_info.ragdoll, &c.animation) {
                    if !self.ragdolls.has_ground() {
                        let field = self.terrain.field();
                        // Inside a void the ground lies far under its rim: bodies fall in.
                        let mut ground = field.ground().to_vec();
                        self.surface.raise(&mut ground);
                        if let Some(abyss) = &self.abyss {
                            for (i, h) in ground.iter_mut().enumerate() {
                                if abyss.state[i] == canopy_content::map::blocks::Abyss::INSIDE {
                                    *h = abyss.rim[i] - VOID_FALL;
                                }
                            }
                        }
                        self.ragdolls.set_ground(
                            field.vertices() as usize,
                            &ground,
                            field.origin() as f32,
                        );
                    }
                    let (_, time) = a.animator.current();
                    // Without a known blow, back from what it faced: what killed it.
                    let push = c.push.unwrap_or_else(|| {
                        let facing = c.actor.rotation * Vec3::Z;
                        -Vec3::new(facing.x, 0.0, facing.z).normalize_or_zero()
                            * crate::ragdoll::PUSH
                    });
                    self.ragdolls.spawn(
                        id.0,
                        ragdoll,
                        (c.actor.scale, c.actor.rotation, c.actor.position),
                        time,
                        push,
                        id.0,
                    );
                }
            }
            let sink = (tick.saturating_sub(c.died + FALLEN_TICKS - SINK_TICKS) as f32
                / SINK_TICKS as f32)
                .min(1.0)
                * model_info.height()
                * c.actor.scale.y;
            if let Some(pose) = self.ragdolls.pose(id.0, sink) {
                c.actor.position = pose.position;
                c.actor.rotation = pose.rotation;
                ragdoll_poses.push((c.actor.key, pose));
            } else if let Some((from, floor)) = c.fall {
                let t = (tick - c.died) as f32 * TICK_SECONDS;
                c.actor.position.y = (from - CORPSE_FALL * t * t).max(floor);
            }
            actors.push(c.actor);
            counts.corpses += 1;
        }
        ragdoll_poses.sort_by_key(|(key, _)| *key);
        let ragdolls = ragdoll_poses;

        if std::mem::take(&mut self.jumped) {
            // After a jump the trees felled since the start are hidden afresh: those gone
            // from the world, then (below) whatever the view lists as struck or empty.
            let mut bits = vec![0u64; self.hidden.bits.len()];
            for (&id, &slot) in &self.tree_slots {
                if world.state().entities.get(id).is_none()
                    && let Some(word) = bits.get_mut(slot / 64)
                {
                    *word |= 1 << (slot % 64);
                }
            }
            self.hidden = HiddenStatics {
                revision: self.hidden.revision + 1,
                bits: Arc::new(bits),
            };
        }
        drop(section);
        let section = tracing::trace_span!("present_flights").entered();
        self.trees(catalog, view, &mut actors, &mut counts);
        self.flights(catalog, view, &mut actors, &mut counts);
        self.weapon_effects(catalog, view);
        drop(section);
        let _section = tracing::trace_span!("present_tail").entered();

        self.scratch.health = std::mem::replace(&mut self.health, health);
        self.last_tick = Some(tick);
        let fires = {
            let (catalog, pack, hulls) = (&self.catalog, self.pack.as_deref(), &mut self.hulls);
            self.fires.update(&damaged, |model| {
                let info = catalog.get(model);
                let hull = hulls
                    .entry(model)
                    .or_insert_with(|| pack.and_then(|p| Hull::of(p, &info.name)).map(Arc::new))
                    .clone();
                (
                    Vec3::from_array(info.rest_min),
                    Vec3::from_array(info.rest_max),
                    hull,
                )
            })
        };
        self.effects.burn(fires);
        let effects_dust = std::mem::take(&mut self.dust);
        self.dust = effects_dust
            .into_iter()
            .filter(|(id, dust)| {
                let keep = building.contains(id);
                if !keep {
                    self.effects.stop(&dust.cues);
                }
                keep
            })
            .collect();
        for (hero, at) in leveled {
            self.level_up(hero, at, tick);
        }
        self.effects.relocate(&moves);
        self.rising.retain(|(_, _, until)| *until > tick);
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
        self.point_effects(view);
        let mut effects = self.effects.update(
            view,
            &EffectWorld {
                anchors: &anchors,
                teams: &teams,
                posed: &posed,
                terrain: &self.terrain,
                surface: &self.surface,
                missiles: &self.missile_poses,
            },
            catalog,
        );
        effects.lights = self.point_lights(view);
        self.sound_cues.extend(self.effects.take_sounds());
        self.scratch.anchors = anchors;
        self.scratch.teams = teams;
        posed.clear();
        self.scratch.posed = posed;
        self.scratch.seen = seen;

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
        self.deliveries(view, &bodies, tick);
        self.script_texts(view, tick);
        self.life_sounds(view, catalog);
        Presentation {
            tick,
            models: self.catalog.names().clone(),
            actors,
            hidden: self.hidden.clone(),
            counts,
            battle: densest(&fighting),
            effects,
            fog: view.fog.clone(),
            bodies,
            pops: self.pops.clone(),
            sounds: std::mem::take(&mut self.sound_cues),
            ragdolls,
        }
    }

    /// How the lethal blow throws body `id` standing at `at` (D114), with the ability's or
    /// the striker's push: a blast outward from its centre (a body at the centre, along
    /// the flight), a spell's single blow along its flight from where it came to where it
    /// landed, a weapon's away from its wielder. None when no blow is known.
    fn lethal_push(&self, world: &World, view: &View, id: EntityId, at: Vec3) -> Option<Vec3> {
        use canopy_sim::abilities::EventKind;
        let death = world.events().deaths().filter(|f| f.entity == id).last()?;
        let source = death.source?;
        let across = |from: Vec3, to: Vec3| {
            let d = Vec3::new(to.x - from.x, 0.0, to.z - from.z);
            (d.length() > 0.05).then(|| d.normalize())
        };
        let milli = |x: i32, z: i32| Vec3::new(x as f32 / 1000.0, 0.0, z as f32 / 1000.0);
        let force = |push: Option<f64>| push.map_or(crate::ragdoll::PUSH, |p| p as f32);
        if let Some(e) = view.spells.events.iter().rev().find(|e| {
            e.kind == EventKind::Damaged
                && e.target == Some(id)
                && e.caster == source
                && e.tick + 4 >= death.tick
        }) {
            let push = force(
                self.content
                    .abilities
                    .abilities
                    .get(usize::from(e.ability.0))
                    .and_then(|a| a.presentation.push),
            );
            let origin = milli(e.origin.x, e.origin.y);
            let flight = across(origin, milli(e.point.x, e.point.y));
            // A body right at a blast's centre has no outward: it goes along the flight.
            let blast = e.centre.and_then(|c| across(milli(c.x, c.y), at));
            return blast
                .or(flight)
                .or_else(|| across(origin, at))
                .map(|d| d * push);
        }
        let striker = world.state().entities.get(source)?;
        let (x, z) = cells(striker.position);
        let push = force(
            self.content
                .definition(world.catalog().get(striker.definition).id.as_str())
                .and_then(|d| d.presentation.as_ref())
                .and_then(|p| p.push),
        );
        across(Vec3::new(x as f32, 0.0, z as f32), at).map(|d| d * push)
    }

    /// Plays the level-up effect (and sound) on a hero at `at`.
    fn level_up(&mut self, hero: EntityId, at: Vec3, tick: u32) {
        let Some(rule) = self.content.rules.level_up.clone() else {
            return;
        };
        if let Some(effect) = self.effects.find(rule.effect.as_str()) {
            let cues = self.effects.play(Play {
                effect,
                tick: f64::from(tick),
                seed: hero.0.wrapping_mul(0x9e37_79b1) ^ tick,
                at,
                from: None,
            });
            let length = self
                .content
                .effects
                .iter()
                .find(|e| e.id == rule.effect)
                .map_or(64, |e| e.duration_ticks);
            self.rising.push((hero, cues, tick + length));
        }
        if let Some(sound) = rule.sound {
            self.sound_cues.push(crate::sounds::SoundCue {
                sound: sound.to_string(),
                at: [at.x, at.z],
                hold: None,
            });
        }
    }

    /// The sounds of moments in units' and buildings' lives this tick (D97): what appeared
    /// (an id newer than any seen: trained, summoned, a site placed), sites finished, and
    /// deaths in sight. The first view of a match only learns what stands.
    fn life_sounds(&mut self, view: &View, catalog: &canopy_sim::catalog::Catalog) {
        use canopy_content::sounds::Moment;
        let first = self.newest_unit.is_none();
        let mut newest = self.newest_unit.unwrap_or(0);
        let mut sites = BTreeSet::new();
        for e in view.entities.iter().filter(|e| !e.remembered) {
            let id = e.id();
            let d = catalog.get(e.definition());
            if !matches!(d.kind, Kind::Unit | Kind::Building) {
                continue;
            }
            let fresh = !first && id.0 > self.newest_unit.unwrap_or(0);
            newest = newest.max(id.0);
            let site = e.public.construction.is_some();
            let finished = !site && self.sites.contains(&id);
            if site {
                sites.insert(id);
            }
            let Some(sounds) = self
                .content
                .look(d.id.as_str())
                .and_then(|l| l.sounds.as_deref())
            else {
                continue;
            };
            let (x, z) = cells(e.public.position);
            let at = [x as f32, z as f32];
            if fresh {
                crate::sounds::of_moment(&mut self.sound_cues, sounds, Moment::Spawn, at);
            }
            if finished {
                crate::sounds::of_moment(&mut self.sound_cues, sounds, Moment::Complete, at);
            }
        }
        self.newest_unit = Some(newest);
        self.sites = sites;
        let heard = self.heard_deaths.unwrap_or(view.tick);
        for death in view
            .deaths
            .iter()
            .filter(|c| c.tick > heard && c.tick <= view.tick)
        {
            let d = catalog.get(death.sighting.definition);
            if let Some(sounds) = self
                .content
                .look(d.id.as_str())
                .and_then(|l| l.sounds.as_deref())
            {
                let (x, z) = cells(death.sighting.position);
                crate::sounds::of_moment(
                    &mut self.sound_cues,
                    sounds,
                    Moment::Death,
                    [x as f32, z as f32],
                );
            }
        }
        self.heard_deaths = Some(view.tick);
    }

    /// The ground under a point, world units.
    fn ground(&self, position: Milli) -> Vec3 {
        let (x, y) = cells(position);
        let floor = self
            .terrain
            .floor(x, y, None)
            .unwrap_or_else(|| self.terrain.field().sample(x, y))
            + self.surface.lift(x, y);
        Vec3::new(x as f32, floor as f32, y as f32)
    }

    /// Starts the effects a mission plays at points and stops those it ended
    /// (`mission.effect_at`). A play keeps its start tick, so one seen late (a loaded save)
    /// shows where it would be by now.
    fn point_effects(&mut self, view: &View) {
        let wanted: BTreeMap<&str, &canopy_sim::mission::cinema::PointEffect> = view
            .mission
            .iter()
            .flat_map(|m| m.cinema.effects.iter())
            .map(|e| (e.key.as_str(), e))
            .collect();
        let effects = &mut self.effects;
        self.point_effects.retain(|key, (start, cues)| {
            let keep = wanted.get(key.as_str()).is_some_and(|e| e.start == *start);
            if !keep {
                effects.stop(cues);
            }
            keep
        });
        for (key, e) in wanted {
            if self.point_effects.contains_key(key) {
                continue;
            }
            let Some(effect) = self.effects.find(&e.effect) else {
                continue;
            };
            let at = self.ground(e.position);
            let cues = self.effects.play(Play {
                effect,
                tick: f64::from(e.start),
                seed: e.start ^ (e.position.x as u32).wrapping_mul(0x9e37_79b9),
                at,
                from: None,
            });
            self.point_effects.insert(key.to_string(), (e.start, cues));
        }
    }

    /// The lights a mission holds at points (`mission.light_at`).
    fn point_lights(&self, view: &View) -> Vec<ScriptedLight> {
        let srgb = |c: u8| {
            let c = f32::from(c) / 255.0;
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        view.mission
            .iter()
            .flat_map(|m| m.cinema.lights.iter())
            .map(|l| ScriptedLight {
                position: self.ground(l.position) + Vec3::Y * (l.height as f32 / 1000.0),
                color: l.color.map(srgb),
                range: l.radius as f32 / 1000.0,
                from: l.from as f32 / 1000.0,
                to: l.to as f32 / 1000.0,
                start: f64::from(l.start),
                ticks: f64::from(l.ticks),
            })
            .collect()
    }

    /// Goods that reached a player's own stock this tick rise as "+N" where they arrived
    /// (above the worker who carried them in, or above the building whose income they
    /// are), in the item's colour. Only a player's own, and only what they see: an
    /// observer is shown none.
    fn deliveries(&mut self, view: &View, bodies: &[Body], tick: u32) {
        self.pops
            .retain(|p| p.tick <= tick && tick < p.tick + POP_TICKS);
        let Some(owner) = view.owner else {
            return;
        };
        let body = |id: EntityId| {
            bodies
                .iter()
                .find(|b| b.id == id.0 && !b.remembered && b.hp.is_none_or(|hp| hp > 0))
        };
        for d in view.deliveries.iter().filter(|d| d.owner == owner) {
            // A bounty rises where its payer fell.
            let at = d
                .carrier
                .and_then(body)
                .or_else(|| body(d.store))
                .map(|b| b.position + Vec3::Y * (b.height + 0.2))
                .or_else(|| {
                    self.corpses
                        .get(&d.store)
                        .map(|c| c.actor.position + Vec3::Y * 0.75)
                });
            let Some(position) = at else {
                continue;
            };
            let color = self
                .item_colors
                .get(d.item.as_str())
                .copied()
                .unwrap_or_else(|| crate::world_ui::linear(POP_INK));
            self.pops.push(Pop {
                position,
                text: format!("+{}", d.amount),
                color,
                tick,
                size: 1.0,
            });
        }
        // A unit denied (D221) where the viewer saw it fall: a small jeer over its body.
        for d in &view.denies {
            let Some(corpse) = self.corpses.get(&d.unit) else {
                continue;
            };
            self.pops.push(Pop {
                position: corpse.actor.position + Vec3::Y * 1.1,
                text: self.content.text.text("play.denied").to_string(),
                color: crate::world_ui::linear(DENY_INK),
                tick,
                size: 0.7,
            });
        }
    }

    /// Text the map script raised over points for this viewer (`FloatingText.Show`), each
    /// once; the first view passes over what rose more than two seconds before.
    fn script_texts(&mut self, view: &View, tick: u32) {
        use canopy_sim::mission::cinema::CueKind;
        let Some(m) = &view.mission else {
            return;
        };
        let seen = self.script_text.unwrap_or_else(|| {
            m.cinema
                .cues
                .iter()
                .filter(|c| c.start + 80 < view.tick)
                .map(|c| c.id)
                .max()
                .unwrap_or(0)
        });
        let mut newest = seen;
        for cue in m.cinema.cues.iter().filter(|c| c.id > seen) {
            newest = newest.max(cue.id);
            let CueKind::Text { at, text, color } = &cue.kind else {
                continue;
            };
            let srgb = |c: u8| {
                let c = f32::from(c) / 255.0;
                if c <= 0.04045 {
                    c / 12.92
                } else {
                    ((c + 0.055) / 1.055).powf(2.4)
                }
            };
            self.pops.push(Pop {
                position: self.ground(*at) + Vec3::Y * 1.5,
                text: self.content.text.say(text),
                color: color.map(srgb),
                tick,
                size: 1.0,
            });
        }
        self.script_text = Some(newest);
    }

    /// What the world UI shows of a unit or building.
    fn body_of(&self, e: &EntityView, d: &Definition, actor: &Actor, tick: u32) -> Body {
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
                surface: deck_index(&self.terrain, r.point.surface.as_deref()),
                target: r.target.map(|t| t.0),
            });
        let badges = magic
            .map(|m| {
                m.item_statuses
                    .iter()
                    .map(|s| self.icon_of(s.item))
                    .collect()
            })
            .unwrap_or_default();
        let [radius, height] = actor.body.unwrap_or([0.45, 1.25]);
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
            surface: deck_index(&self.terrain, e.public.surface.as_deref()),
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
            idle: self
                .catalog
                .get(actor.model)
                .state(crate::animation::states::IDLE)
                .map(|st| (st.clip, self.catalog.get(actor.model).duration(st.clip))),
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

    /// The icon asset of an item definition.
    fn icon_of(&self, item: canopy_sim::catalog::Def) -> String {
        self.item_icons.get(&item).cloned().unwrap_or_default()
    }

    /// A built building at work (D65): its rest, work and spawn clips from what anyone
    /// sees of it (busy, finished cycles), its sockets for effects, the looping effects of
    /// its current state and the one-shot effects of the clip events it crossed. A
    /// building without clips still rests or works for its effects and glow (a deposit's
    /// `always` motes). A remembered building rests: what it does out of sight is not
    /// shown.
    #[allow(clippy::too_many_arguments)]
    fn animate_building(
        &mut self,
        e: &EntityView,
        (asset, node, tower): (&RenderAsset, bool, Option<Tower>),
        model: u32,
        info: &Arc<ModelInfo>,
        actor: &mut Actor,
        (posed, moves): (&mut Vec<(u32, Posed)>, &mut BTreeMap<u32, Vec3>),
        tick: u32,
    ) {
        use crate::animation::building_states::{IDLE, WORK};
        let id = e.id();
        let work = e.work.as_ref();
        let shown = !e.remembered;
        // A network node works for as long as it powers its disc: it is complete and stands
        // inside the network (its gauge pressurises and its stack vents, D66).
        let unpowered = work.is_some_and(|w| w.unpowered);
        let busy = shown && (work.is_some_and(|w| w.busy) || (node && !unpowered));
        let cycles = work.map_or(0, |w| w.cycles);
        let track = self.buildings.entry(id).or_insert_with(|| BuildingTrack {
            model,
            animation: BuildingAnimation::new(info),
            cues: StateCues::default(),
            activity: 0.0,
            seen: tick,
            aim: 0.0,
        });
        if track.model != model {
            track.cues.stop(&mut self.effects);
            track.model = model;
            track.animation = BuildingAnimation::new(info);
        }
        track.seen = tick;
        // A tower's turret turns towards what its crew shoots at, at a machine's pace, and
        // holds its bearing when the fight ends.
        let fired = shown && tower.is_some_and(|t| t.fired);
        if info.turret.is_some() {
            if let Some([tx, tz]) = tower.and_then(|t| t.target).filter(|_| shown) {
                let to = actor.position;
                let world = (tx - to.x).atan2(tz - to.z);
                let (yaw, _, _) = actor.rotation.to_euler(EulerRot::YXZ);
                let turn = (world - yaw - track.aim + std::f32::consts::PI)
                    .rem_euclid(std::f32::consts::TAU)
                    - std::f32::consts::PI;
                track.aim += turn.clamp(-TURRET_TURN, TURRET_TURN);
            }
            actor.aim = Some(track.aim);
        }
        let (events, clip) = match &mut track.animation {
            Some(animation) => {
                let events = animation.step(info, busy, cycles, fired);
                actor.poses = animation.animator.poses(info);
                (events, Some(animation.animator.current()))
            }
            None => (Vec::new(), None),
        };
        let state = track
            .animation
            .as_ref()
            .map_or(if busy { WORK } else { IDLE }, |a| a.animator.state());
        // Machinery spins up and winds down over about half a second.
        track.activity = ease_activity(track.activity, state != IDLE);
        actor.activity = track.activity;
        if let Some(clip) = clip {
            posed.push((
                id.0,
                Posed {
                    info: info.clone(),
                    clip: Some(clip),
                    position: actor.position,
                    rotation: actor.rotation,
                    scale: actor.scale,
                },
            ));
        }
        let in_state = |s: &str| s == "always" || s == state;
        if let Some(sounds) = asset.sounds.as_deref() {
            crate::sounds::of_state(
                &mut self.sound_cues,
                sounds,
                id.0,
                shown,
                &in_state,
                &events,
                actor.position,
            );
        }
        let Some(effects) = asset.effects.as_deref() else {
            return;
        };
        let mount = Mount {
            info,
            sockets: asset.sockets.as_deref(),
            clip: clip.unwrap_or((0, 0.0)),
            position: actor.position,
            rotation: actor.rotation,
            scale: actor.scale,
            aim: actor.aim,
        };
        track.cues.update(
            &mut self.effects,
            effects,
            id.0,
            tick,
            &Doing {
                shown,
                in_state: &in_state,
                events: &events,
            },
            &mount,
            moves,
        );
    }

    /// Construction dust on a rising scaffold (old `ConstructionScaffold.update`): three
    /// puffs at once — two on the roof, one on a side — every interval while work advances
    /// in sight.
    #[allow(clippy::too_many_arguments)]
    fn construction_dust(
        &mut self,
        e: &EntityView,
        definition: &str,
        info: &ModelInfo,
        scale: f32,
        style: &ConstructionPresentation,
        (progress, rise): (f64, f64),
        (position, rotation): (Vec3, Quat),
        tick: u32,
    ) {
        let Some(&(effect, interval)) = self.dust_effects.get(definition) else {
            return;
        };
        let now = f64::from(tick);
        let visible = !e.remembered;
        let dust = self.dust.entry(e.id()).or_default();
        if !visible || progress >= 1.0 || now < dust.last {
            let cues = std::mem::take(&mut dust.cues);
            self.effects.stop(&cues);
        }
        let dust = self.dust.get_mut(&e.id()).expect("inserted");
        if visible
            && dust.progress.is_some_and(|before| progress > before)
            && progress < 1.0
            && now >= dust.next
        {
            let bmin = Vec3::from_array(info.rest_min) * scale;
            let bmax = Vec3::from_array(info.rest_max) * scale;
            let size = (bmax - bmin) + Vec3::splat(style.padding as f32 * 2.0);
            let centre = (bmin + bmax) * 0.5;
            let ground = bmin.y.min(0.0);
            let buried = size.y * (1.0 - rise as f32);
            let shown = size.y * rise as f32;
            let seed = e.id().0.wrapping_mul(0x9e37_79b1) ^ tick;
            let random = |salt| dust_random(seed, salt);
            let (x, z) = (size.x * 0.5, size.z * 0.5);
            let mut cues = Vec::new();
            for i in 0..3u32 {
                let mut local = Vec3::new(
                    (random(i * 5) * 2.0 - 1.0) * x,
                    size.y + 0.15,
                    (random(i * 5 + 1) * 2.0 - 1.0) * z,
                );
                if i == 2 {
                    let edge = (random(i * 5 + 2) * 4.0).floor() as u32;
                    if edge < 2 {
                        local.x = if edge == 0 { -1.0 } else { 1.0 } * (x + 0.35);
                    } else {
                        local.z = if edge == 2 { -1.0 } else { 1.0 } * (z + 0.35);
                    }
                    local.y = buried + (shown * random(i * 5 + 3)).max(0.15);
                }
                let root = Vec3::new(centre.x, ground - buried, centre.z) + local;
                cues.extend(self.effects.play(Play {
                    effect,
                    tick: now,
                    seed: seed.wrapping_add((i + 1).wrapping_mul(7919)),
                    at: position + rotation * root,
                    from: None,
                }));
            }
            let dust = self.dust.get_mut(&e.id()).expect("inserted");
            dust.cues.extend(cues);
            dust.last = now;
            dust.next = now + f64::from(interval) * f64::from(0.7 + random(31) * 0.6);
        }
        if let Some(dust) = self.dust.get_mut(&e.id()) {
            dust.progress = Some(progress);
        }
    }

    /// Selection circle radius and pick height (old `circleRadius`, `pickHeight`).
    fn body(
        d: &Definition,
        health_height: Option<f64>,
        visual: f32,
        info: &ModelInfo,
        scale: f32,
    ) -> [f32; 2] {
        let height = d
            .dimensions
            .as_ref()
            .map_or(health_height.unwrap_or(1.25) as f32 * visual, |b| {
                b.height as f32
            });
        let radius = match (&d.dimensions, &d.footprint) {
            (Some(b), _) => (b.radius as f32 + 0.16).max(b.formation_spacing as f32 * 0.45),
            (None, Some(f)) => {
                let w = (info.rest_max[0] - info.rest_min[0]) * scale;
                let z = (info.rest_max[2] - info.rest_min[2]) * scale;
                (f.width as f32 / 2.0)
                    .max(f.depth as f32 / 2.0)
                    .max(w * 0.45)
                    .max(z * 0.45)
                    + 0.175
            }
            (None, None) => 0.45 * visual,
        };
        [radius, height]
    }

    /// Felled trees: hide struck trees from the static scene and play their felling.
    fn trees(
        &mut self,
        catalog: &Catalog,
        view: &View,
        actors: &mut Vec<Actor>,
        counts: &mut Counts,
    ) {
        let chunks = view.scenery.chunks.clone();
        let changed: Vec<usize> = match &self.chunks {
            Some(old) if old.len() == chunks.len() => (0..chunks.len())
                .filter(|&i| !Arc::ptr_eq(&old[i], &chunks[i]))
                .collect(),
            _ => (0..chunks.len()).collect(),
        };
        let mut bits = None::<Vec<u64>>;
        let set = |bits: &mut Option<Vec<u64>>, slot: usize, hidden: bool, base: &Arc<Vec<u64>>| {
            let (word, bit) = (slot / 64, 1u64 << (slot % 64));
            let current = bits.as_ref().map_or(base[word], |b| b[word]);
            if (current & bit != 0) != hidden {
                let b = bits.get_or_insert_with(|| base.to_vec());
                if hidden {
                    b[word] |= bit;
                } else {
                    b[word] &= !bit;
                }
            }
        };
        let base = self.hidden.bits.clone();
        // Doodads the script hid or showed (D204).
        let hidden_now: &[String] = view
            .mission
            .as_ref()
            .map_or(&[], |m| m.hidden_doodads.as_slice());
        if hidden_now != self.doodads_hidden.as_slice() {
            for id in self.doodads_hidden.iter().chain(hidden_now) {
                if let Some(&slot) = self.doodad_slots.get(id) {
                    set(&mut bits, slot, hidden_now.contains(id), &base);
                }
            }
            self.doodads_hidden = hidden_now.to_vec();
        }
        for &i in &changed {
            if let Some(old) = &self.chunks
                && let Some(old_chunk) = old.get(i)
            {
                // Trees that left the listing are gone.
                for s in old_chunk.iter() {
                    if !chunks[i].iter().any(|n| n.id == s.id) {
                        if let Some(&slot) = self.tree_slots.get(&s.id) {
                            set(&mut bits, slot, true, &base);
                        }
                        self.felling.remove(&s.id);
                    }
                }
            }
            for s in chunks[i].iter() {
                let Some(resource) = &s.resource else {
                    continue;
                };
                let struck = resource
                    .felling
                    .as_ref()
                    .is_some_and(|f| f.last_hit_tick.is_some());
                let standing = resource.amount > 0 && !struck;
                if let Some(&slot) = self.tree_slots.get(&s.id) {
                    set(&mut bits, slot, !standing, &base);
                }
                if struck {
                    self.felling.insert(s.id, s.clone());
                } else {
                    self.felling.remove(&s.id);
                }
            }
        }
        if let Some(bits) = bits {
            self.hidden = HiddenStatics {
                revision: self.hidden.revision + 1,
                bits: Arc::new(bits),
            };
        }
        self.chunks = Some(chunks);

        let tick = view.tick;
        let content = self.content.clone();
        let mut done = Vec::new();
        for (id, s) in &self.felling {
            let d = catalog.get(s.definition);
            let (Some(felling), Some(state)) = (
                &d.felling,
                s.resource.as_ref().and_then(|r| r.felling.as_ref()),
            ) else {
                continue;
            };
            let (asset_id, scale) = self
                .appearance
                .get(id)
                .map(|(a, s)| (a.clone().unwrap_or_else(|| d.model.to_string()), *s))
                .unwrap_or_else(|| (d.model.to_string(), 1.0));
            let Some(file) = content
                .render_of(d, &asset_id)
                .and_then(|a| a.harvest_animation.clone())
            else {
                continue;
            };
            let (clip_name, elapsed) = match state.fall_tick {
                None => (
                    "hit",
                    tick.saturating_sub(state.last_hit_tick.unwrap_or(tick)),
                ),
                Some(fall) => {
                    let elapsed = tick.saturating_sub(fall);
                    if elapsed >= felling.fall_ticks + felling.decay_ticks {
                        done.push(*id);
                        continue;
                    }
                    if elapsed >= felling.fall_ticks {
                        ("decay", elapsed - felling.fall_ticks)
                    } else {
                        ("fall", elapsed)
                    }
                }
            };
            let model = self.catalog.index(self.pack.as_deref(), &file);
            let info = self.catalog.get(model);
            let Some(clip) = info.clip(clip_name) else {
                continue;
            };
            let time = (elapsed as f32 * TICK_SECONDS).min(info.duration(clip));
            let rotation = match state.fall_tick {
                None => yaw(s.rotation),
                Some(_) => (state.direction.x as f32).atan2(state.direction.y as f32),
            };
            let (x, z) = cells(s.position);
            let mut actor = Actor::new(
                key(Part::Tree, 0, id.0),
                model,
                Vec3::new(
                    x as f32,
                    (self.terrain.field().sample(x, z) + self.surface.lift(x, z)) as f32,
                    z as f32,
                ),
                Quat::from_rotation_y(rotation),
                Vec3::splat(scale as f32),
            );
            actor.poses = Poses::single(clip, time);
            actors.push(actor);
            counts.felling += 1;
        }
        for id in done {
            self.felling.remove(&id);
        }
    }

    /// Missiles and shells between launch and impact.
    fn flights(
        &mut self,
        catalog: &Catalog,
        view: &View,
        actors: &mut Vec<Actor>,
        counts: &mut Counts,
    ) {
        let tick = view.tick;
        let content = self.content.clone();
        let mut live: BTreeSet<(Part, u32)> = BTreeSet::new();
        self.missile_poses.clear();
        struct Flight<'a> {
            part: Part,
            id: u32,
            cast: Option<u32>,
            source: EntityId,
            definition: canopy_sim::catalog::Def,
            origin: &'a canopy_sim::combat::projectiles::Aim,
            target: &'a canopy_sim::combat::projectiles::Aim,
            launched: u32,
            impact: u32,
        }
        let missiles = view.battle.missiles.iter().map(|m: &Missile| Flight {
            part: Part::Missile,
            id: m.id,
            cast: m.enhancement.as_ref().map(|e| e.cast),
            source: m.source,
            definition: m.definition,
            origin: &m.origin,
            target: &m.destination,
            launched: m.launched,
            impact: m.impact,
        });
        let shells = view.battle.shells.iter().map(|s: &Shell| Flight {
            part: Part::Shell,
            id: s.id,
            cast: None,
            source: s.source,
            definition: s.definition,
            origin: &s.origin,
            target: &s.target,
            launched: s.launched,
            impact: s.impact,
        });
        let flights: Vec<Flight> = missiles
            .chain(shells)
            .filter(|f| tick >= f.launched && tick < f.impact)
            .collect();
        for f in flights {
            let d = catalog.get(f.definition);
            let Some(asset) = content.look(d.id.as_str()) else {
                continue;
            };
            let Some(effect) = asset.projectile.clone() else {
                continue;
            };
            let layers = self.projectile_layers(effect.as_str());
            if layers.is_empty() {
                continue;
            }
            live.insert((f.part, f.id));
            let cached = self
                .origins
                .get(&(f.part, f.id))
                .filter(|(l, _)| *l == f.launched)
                .map(|o| o.1);
            let start = match cached {
                Some(p) => p,
                None => {
                    // Only a fresh launch samples the shooter's socket; late sightings use the
                    // recorded origin.
                    let socket = (tick <= f.launched + 1)
                        .then(|| {
                            self.launch_socket(f.source, asset.projectile_socket.as_deref(), view)
                        })
                        .flatten();
                    let p = socket.unwrap_or_else(|| {
                        let (x, z) = cells(f.origin.position);
                        Vec3::new(
                            x as f32,
                            self.floor(f.origin.position, f.origin.surface.as_deref())
                                + LAUNCH_HEIGHT
                                + f.origin.elevation_cm as f32 / 100.0,
                            z as f32,
                        )
                    });
                    self.origins.insert((f.part, f.id), (f.launched, p));
                    p
                }
            };
            let (x, z) = cells(f.target.position);
            let lift = if f.part == Part::Shell {
                SHELL_IMPACT_HEIGHT
            } else {
                MISSILE_IMPACT_HEIGHT
            };
            let end = Vec3::new(
                x as f32,
                self.floor(f.target.position, f.target.surface.as_deref())
                    + lift
                    + f.target.elevation_cm as f32 / 100.0,
                z as f32,
            );
            let t = ((tick - f.launched) as f32 / (f.impact - f.launched).max(1) as f32).max(0.0);
            let arc = layers[0].arc;
            let position = start.lerp(end, t) + Vec3::Y * 4.0 * arc * t * (1.0 - t);
            let mut tangent = end - start;
            tangent.y += 4.0 * arc * (1.0 - 2.0 * t);
            let tangent = tangent.try_normalize().unwrap_or(Vec3::Y);
            let rotation = Quat::from_rotation_arc(Vec3::Y, tangent);
            if let Some(cast) = f.cast {
                self.missile_poses.insert(cast, (position, tangent));
            }
            let scale = d.model_scale.unwrap_or(1.0) as f32;
            for (i, layer) in layers.iter().enumerate() {
                actors.push(Actor::new(
                    key(f.part, i as u8, f.id),
                    layer.model,
                    position + layer.offset,
                    rotation * layer.local,
                    Vec3::splat(scale * layer.size),
                ));
            }
            match f.part {
                Part::Shell => counts.shells += 1,
                _ => counts.missiles += 1,
            }
        }
        self.origins.retain(|k, _| live.contains(k));
    }

    /// Launch and impact effects of weapons (`presentation.launchEffect`, `impactEffect`):
    /// each missile or shell plays its shooter's launch effect once as it leaves, and each
    /// missile its impact effect once where it lands (shell impacts play with the shells).
    fn weapon_effects(&mut self, catalog: &Catalog, view: &View) {
        let tick = view.tick;
        let content = self.content.clone();
        let flights = view
            .battle
            .missiles
            .iter()
            .map(|m| {
                (
                    Part::Missile,
                    m.id,
                    m.source,
                    Some(m.target),
                    m.definition,
                    &m.origin,
                    &m.destination,
                    m.launched,
                    m.impact,
                )
            })
            .chain(view.battle.shells.iter().map(|s| {
                (
                    Part::Shell,
                    s.id,
                    s.source,
                    None,
                    s.definition,
                    &s.origin,
                    &s.target,
                    s.launched,
                    s.impact,
                )
            }));
        let mut live: BTreeSet<(Part, u32)> = BTreeSet::new();
        let mut events: Vec<WeaponCue> = Vec::new();
        for (part, id, source, target, definition, origin, destination, launched, impact) in flights
        {
            live.insert((part, id));
            let Some(look) = content.look(catalog.id(definition).as_str()) else {
                continue;
            };
            let end = {
                let (x, z) = cells(destination.position);
                let lift = if part == Part::Shell {
                    SHELL_IMPACT_HEIGHT
                } else {
                    MISSILE_IMPACT_HEIGHT
                };
                Vec3::new(
                    x as f32,
                    self.floor(destination.position, destination.surface.as_deref())
                        + lift
                        + destination.elevation_cm as f32 / 100.0,
                    z as f32,
                )
            };
            if let Some(effect) = look
                .launch_effect
                .as_ref()
                .and_then(|e| self.effects.find(e.as_str()))
                && tick >= launched
                && tick <= launched + 2
                && self.fired.get(&(part, id)) != Some(&launched)
            {
                self.fired.insert((part, id), launched);
                let start = self
                    .origins
                    .get(&(part, id))
                    .filter(|(l, _)| *l == launched)
                    .map(|o| o.1)
                    .or_else(|| self.launch_socket(source, look.projectile_socket.as_deref(), view))
                    .unwrap_or_else(|| {
                        let (x, z) = cells(origin.position);
                        Vec3::new(
                            x as f32,
                            self.floor(origin.position, origin.surface.as_deref())
                                + LAUNCH_HEIGHT
                                + origin.elevation_cm as f32 / 100.0,
                            z as f32,
                        )
                    });
                let flight = f64::from(impact.saturating_sub(launched).max(1));
                events.push((
                    effect,
                    start,
                    end,
                    flight,
                    target.map(|t| t.0),
                    id,
                    launched,
                    true,
                ));
            }
            if part == Part::Missile
                && tick >= impact
                && self.struck.get(&id) != Some(&launched)
                && let Some(effect) = look
                    .impact_effect
                    .as_ref()
                    .and_then(|e| self.effects.find(e.as_str()))
            {
                self.struck.insert(id, launched);
                events.push((effect, end, end, 0.0, None, id, impact, false));
            }
            if part == Part::Missile
                && tick >= impact
                && tick <= impact + 2
                && let Some(sounds) = look.sounds.as_deref()
            {
                crate::sounds::of_moment(
                    &mut self.sound_cues,
                    sounds,
                    canopy_content::sounds::Moment::Impact,
                    [end.x, end.z],
                );
            }
        }
        for (effect, from, at, flight, target, id, at_tick, launch) in events {
            let play = Play {
                effect,
                tick: f64::from(at_tick),
                seed: id.wrapping_mul(0x9e37_79b1) ^ at_tick,
                at,
                from: Some(from),
            };
            if launch {
                self.effects.play_flight(play, flight, target);
            } else {
                self.effects.play(play);
            }
        }
        self.fired.retain(|k, _| live.contains(k));
        self.struck
            .retain(|k, _| live.contains(&(Part::Missile, *k)));
    }

    /// World position of a shooter's projectile socket in its current pose.
    fn launch_socket(&self, source: EntityId, socket: Option<&str>, view: &View) -> Option<Vec3> {
        let socket = socket?;
        view.entity(source)?;
        let tracked = self.units.get(&source)?;
        let info = self.catalog.get(tracked.model);
        let (clip, time) = tracked.animation.as_ref()?.animator.current();
        let m = info.socket(socket, clip, time)?;
        let a = &tracked.actor;
        Some(a.position + a.rotation * (affine_point(&m, Vec3::ZERO) * a.scale))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The bucketed foundation lookup drapes exactly as looking at every foundation.
    #[test]
    fn the_foundation_index_finds_what_a_full_scan_does() {
        use canopy_render::{terrain::foundations::Foundation, water::WaterField};
        struct Slope;
        impl WaterField for Slope {
            fn water(&self, _: f32, _: f32) -> f32 {
                f32::NEG_INFINITY
            }
            fn walk(&self, x: f32, z: f32, _: u32) -> f32 {
                (x * 0.05).sin() * 3.0 + z * 0.02
            }
        }
        let foundations: Vec<Foundation> = (0..40)
            .map(|i| {
                let f = i as f32;
                Foundation {
                    center: [(f * 37.3) % 120.0, (f * 53.9) % 90.0],
                    half: [1.0 + (f * 0.7) % 4.0, 1.5 + (f * 1.3) % 3.0],
                    base: 2.0 + (f * 0.37) % 2.0,
                }
            })
            .collect();
        let mut index = FoundationIndex::default();
        index.build(&foundations);
        let indexed = FoundationGround {
            ground: &Slope,
            foundations: &foundations,
            index: &index,
        };
        let full = |x: f32, z: f32| {
            let ground = |x: f32, z: f32| Slope.walk(x, z, 0);
            foundations
                .iter()
                .filter(|f| {
                    let (min, max) = f.bounds();
                    (min.x..=max.x).contains(&x) && (min.z..=max.z).contains(&z)
                })
                .filter_map(|f| f.surface(x, z, &ground))
                .fold(Slope.walk(x, z, 0), f32::max)
        };
        for i in 0..400 {
            for j in 0..300 {
                let (x, z) = (-20.0 + i as f32 * 0.41, -20.0 + j as f32 * 0.43);
                assert_eq!(indexed.walk(x, z, 0).to_bits(), full(x, z).to_bits());
            }
        }
        index.build(&[]);
        let empty = FoundationGround {
            ground: &Slope,
            foundations: &[],
            index: &index,
        };
        assert_eq!(empty.walk(3.0, 4.0, 0), Slope.walk(3.0, 4.0, 0));
    }

    #[test]
    fn scaffolds_rise_then_retract_after_the_reveal() {
        let style = ConstructionPresentation {
            scaffold: canopy_content::Id::new("s").unwrap(),
            padding: 0.4,
            reveal_at: 0.9,
            retract_until: 0.95,
            dust_effect: canopy_content::Id::new("d").unwrap(),
            dust_interval_ticks: 8,
        };
        assert_eq!(construction_pose(0.0, &style), (0.0, false));
        let (rise, shown) = construction_pose(0.45, &style);
        assert!((rise - 0.5).abs() < 1e-9 && !shown);
        assert_eq!(construction_pose(0.9, &style), (1.0, true));
        let (rise, shown) = construction_pose(0.925, &style);
        assert!((rise - 0.5).abs() < 1e-9 && shown);
        assert_eq!(construction_pose(1.0, &style), (0.0, true));
        assert_eq!(construction_pose(f64::NAN, &style), (0.0, false));
    }

    #[test]
    fn the_largest_fight_wins() {
        let mut points = vec![[5.0, 5.0], [100.0, 100.0], [104.0, 98.0], [110.0, 102.0]];
        assert_eq!(densest(&points), Some([314.0 / 3.0, 100.0]));
        points.clear();
        assert_eq!(densest(&points), None);
    }

    #[test]
    fn keys_order_by_part_then_id() {
        assert!(key(Part::Entity, 0, 9) < key(Part::Corpse, 0, 1));
        assert!(key(Part::Missile, 0, 5) < key(Part::Missile, 1, 5));
        assert_ne!(key(Part::Cargo, 0, 3), key(Part::Entity, 0, 3));
    }

    #[test]
    fn hidden_bits_read_by_index() {
        let h = HiddenStatics {
            revision: 1,
            bits: Arc::new(vec![0b100, 1]),
        };
        assert!(h.get(2) && h.get(64) && !h.get(0) && !h.get(500));
    }
}
