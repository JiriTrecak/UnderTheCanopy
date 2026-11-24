//! Effects in the live scene: the one director that times every effect cue (D113),
//! whatever plays it — ability events, weapons and shells, buildings' and units' states,
//! scripts, and the fight's own moments (hits, dust, blades, burning buildings, D46),
//! with their sounds.
//!
//! The cooked effect table (`@effects`) is bound to ability presentations as recipes: one
//! per cued layer of every effect a presentation binds to an event.
//! [`EffectDirector::update`] runs once per simulation tick on the simulation thread, as
//! part of the presenter: it plays the view's new ability events, follows statuses,
//! deliveries in flight and returning heroes, lands shells, and keeps every live *cue*
//! (one layer playing for one event) with where it stands at that tick; it also asks for
//! the cues' sounds ([`EffectDirector::take_sounds`]). The [`EffectSnapshot`] goes to
//! the render thread inside the presentation, where [`frame`] plays every cue at the
//! exact render time as effect graph instances ([`graphs`]).
//!
//! Timing: a cue starts `start` after its event; finite bindings of sustained or looping
//! layers end after one period (or the delivery's duration); status bindings last while
//! the status does, and finite layers bound to an aura's status pulse every 200 ticks;
//! `revivalStarted` cues last while the return is pending; a `cancelled` event ends its
//! cast's cues; other layers end after their effect plus their particles' lives; a
//! travelling layer flies with its delivery. Budgets: [`MAX_CUES`] live cues,
//! [`MAX_LIGHTS`] effect lights, [`MAX_MODELS`] effect models with
//! [`MAX_MODEL_TRIANGLES`] triangles (old `EFFECT_MODEL_LIMITS`).

pub mod frame;
pub mod graphs;

#[cfg(test)]
mod tests;

/// Test-owned layers.
#[cfg(test)]
pub(crate) mod testing {
    use canopy_assets::EffectLayer;

    /// A layer with no particles of its own: one that lights while it lives when `light`,
    /// held as long as its cue when `sustain`.
    pub fn layer(id: &str, light: bool, sustain: bool) -> EffectLayer {
        let graph: canopy_fx::Graph = serde_json::from_value(serde_json::json!({
            "nodes": [
                {"id": "spawn", "kind": "spawner", "inputs": {"count": 1, "life": [0.5, 0.5]}},
                {"id": "out", "kind": if light { "light" } else { "sound" },
                 "inputs": if light { serde_json::json!({}) } else { serde_json::json!({"sound": "sound.test.hum"}) }}
            ],
            "wires": [{"from": "spawn.out", "to": "out.in"}]
        }))
        .expect("a test graph");
        EffectLayer {
            id: id.into(),
            start: 0.0,
            at_source: false,
            follow: false,
            offset: [0.0; 3],
            sustain,
            world: false,
            travel: None,
            track: canopy_fx::track::track(&graph).expect("a test track"),
            wgsl: String::new(),
            stride: 3,
            capacity: 1,
            spawners: Vec::new(),
            renderers: Vec::new(),
            parameters: Vec::new(),
            max_life: 0.5,
            channels: Vec::new(),
            listens: None,
            parent: None,
        }
    }
}

use canopy_assets::{EffectTable, Pack};
use canopy_content::{
    Content,
    abilities::Presentation,
    effects::{BindingAnchor, BindingLifetime, EffectEvent},
};
use canopy_sim::{
    abilities::{AbilityEvent, EventKind},
    entity::Milli,
    mission::TICKS_PER_SECOND,
    view::View,
};
use glam::{Quat, Vec3};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

/// Live cues of ability events at once; further events are not shown (old player: 64
/// per player).
pub const MAX_CUES: usize = 256;
/// Live cues of plays outside ability events at once (weapon launches with their trails,
/// impacts, building states): their own budget, so a big battle's arrows never hide a
/// spell.
pub const MAX_PLAY_CUES: usize = 768;
/// Effect lights at once (old `EffectLights` pool of 4; the renderer's budget since
/// buildings light their work, D65).
pub const MAX_LIGHTS: usize = canopy_render::effects::MAX_EFFECT_LIGHTS;
/// Effect lights looping state effects of buildings and units may hold at once; the
/// rest stay free for spells and impacts.
pub const AMBIENT_LIGHTS: usize = MAX_LIGHTS - 3;
/// Effect model instances at once (old `EFFECT_MODEL_LIMITS.instances`).
pub const MAX_MODELS: usize = 16;
/// Triangles of every effect model at once (old `EFFECT_MODEL_LIMITS.triangles`).
pub const MAX_MODEL_TRIANGLES: u32 = 80_000;
/// Triangles of one effect model (old `perModelTriangles`).
pub const MAX_TRIANGLES_PER_MODEL: u32 = 10_000;
/// Finite layers bound to an aura's status repeat this often (old: 200 ticks).
pub const AURA_PULSE_TICKS: u32 = 200;
/// A blade's trail stops this many ticks after its last sample (its streak lives on).
pub const BLADE_TICKS: u32 = 3;
/// Fire points of damaged buildings burning at once.
pub const MAX_FIRES: usize = 128;
/// Ticks a delivery's projectile event is remembered after it was last seen.
const PROJECTILE_MEMORY_TICKS: u32 = 400;
/// Roots stand this far above their point (old `+ .035`).
pub const ROOT_LIFT: f32 = 0.035;

const TICK_SECONDS: f64 = 1.0 / TICKS_PER_SECOND as f64;

/// The content event an ability event kind plays effects for.
pub fn effect_event(kind: EventKind) -> EffectEvent {
    use EffectEvent as E;
    use EventKind as K;
    match kind {
        K::Accepted => E::Accepted,
        K::Released => E::Released,
        K::Cancelled => E::Cancelled,
        K::Finished => E::Finished,
        K::WaveStarted => E::WaveStarted,
        K::Wave => E::Wave,
        K::Projectile => E::Projectile,
        K::Impact => E::Impact,
        K::Healed => E::Healed,
        K::Damaged => E::Damaged,
        K::Drained => E::Drained,
        K::ManaRestored => E::ManaRestored,
        K::StatusApplied => E::StatusApplied,
        K::Dispelled => E::Dispelled,
        K::Summoned => E::Summoned,
        K::Resurrected => E::Resurrected,
        K::RevivalStarted => E::RevivalStarted,
        K::Revived => E::Revived,
        K::RevivalCancelled => E::RevivalCancelled,
        K::SplitStarted => E::SplitStarted,
        K::SplitEnded => E::SplitEnded,
        K::Teleported => E::Teleported,
        K::VisionCreated => E::VisionCreated,
        K::Converted => E::Converted,
        K::Contained => E::Contained,
        K::ReleasedContained => E::ReleasedContained,
        K::Digested => E::Digested,
        K::Sacrificed => E::Sacrificed,
        K::Returned => E::Returned,
        K::Death => E::Death,
        K::Kill => E::Kill,
        K::WeaponRelease => E::WeaponRelease,
        K::Interval => E::Interval,
        K::CriticalStrike => E::CriticalStrike,
        K::Evaded => E::Evaded,
        K::Cleaved => E::Cleaved,
        K::WeaponEnhanced => E::WeaponEnhanced,
        K::EnhancedHit => E::EnhancedHit,
        K::WeaponOrdered => E::WeaponOrdered,
        K::WeaponOrderCancelled => E::WeaponOrderCancelled,
    }
}

/// Seconds of simulation ticks.
pub fn tick_seconds(ticks: f64) -> f64 {
    ticks * TICK_SECONDS
}

/// Simulation ticks of cooked seconds (authored in whole 25 ms ticks: rounded to a
/// thousandth of a tick against the `f32` storage).
pub fn seconds_ticks(seconds: f32) -> f64 {
    (f64::from(seconds) * f64::from(TICKS_PER_SECOND) * 1000.0).round() / 1000.0
}

/// One layer of an effect bound to an ability event.
#[derive(Debug, Clone, PartialEq)]
struct Recipe {
    effect: u16,
    layer: u16,
    event: EffectEvent,
    status: Option<String>,
    /// Anchored at the caster (after the layer's own `anchor: source`).
    caster: bool,
    status_lifetime: bool,
    duration_from: bool,
}

/// What the scene tells effects about the world at a tick.
pub trait EffectScene {
    /// Where an entity stands now (its floor, flight and lookout lift), if shown.
    fn anchor(&self, entity: u32) -> Option<Vec3>;
    /// A model socket of an entity in its current pose.
    fn socket(&self, entity: u32, socket: &str) -> Option<(Vec3, Quat)>;
    /// The walking height under a point.
    fn floor(&self, position: Milli, surface: Option<&str>) -> f32;
    /// The pose of a weapon missile carrying cast `cast` (position, direction).
    fn missile_pose(&self, cast: u32) -> Option<(Vec3, Vec3)>;
    /// An entity's owner colour (linear rgb), if it has one.
    fn team(&self, _entity: u32) -> Option<[f32; 3]> {
        None
    }
}

/// A delivery's flight as last seen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Flight {
    pub position: Vec3,
    pub direction: Vec3,
}

/// A cue as the render thread evaluates it: one layer playing for one event, standing
/// where it is at the snapshot's tick.
#[derive(Debug, Clone, PartialEq)]
pub struct CueView {
    pub id: u32,
    pub effect: u16,
    pub layer: u16,
    /// Seeds the cue's randomness (the cast, or a standalone play's seed).
    pub seed: u32,
    /// Simulation tick it starts on.
    pub start: f64,
    /// Ends here regardless of its layer (finite bindings of sustained or looping layers).
    pub finite_end: Option<f64>,
    /// Lasts as long as a status.
    pub status_lifetime: bool,
    /// Ticks a travelling layer flies (the delivery's for `durationFrom`), else the
    /// effect's.
    pub duration: f64,
    /// The layer's root and its rotation.
    pub root: Vec3,
    pub rotation: Quat,
    /// How large it plays (a blow's power, a fire's size; 1 as authored).
    pub scale: f32,
    /// Not shown (its socket is missing).
    pub hidden: bool,
    /// Where it runs from and to: the caster's and the target's place.
    pub origin: Vec3,
    pub destination: Vec3,
    /// Travelling layers riding a delivery or a weapon missile (or carried along by what
    /// plays them: a blade's tip).
    pub flight: Option<Flight>,
    /// The owner's team colour (Colour over life's `team`).
    pub team: Option<[f32; 3]>,
    /// Mesh layers: the model's index in the live model catalog, and its clip with the
    /// clip's length.
    pub model: Option<(u32, Option<(u16, f32)>)>,
}

/// A blow landing on a unit or building (old `ImpactEffects`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spark {
    pub entity: u32,
    pub position: Vec3,
    pub tick: f64,
    pub angle: f32,
    pub power: f32,
}

/// Where a melee swing landed, blown along the swing (D46).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HitDust {
    /// Where the blow landed.
    pub position: Vec3,
    pub tick: f64,
    /// The swing's direction on the ground (unit).
    pub direction: Vec3,
    /// Height of `position` above the ground.
    pub lift: f32,
    /// Size of the swinging body (1 for regular infantry).
    pub power: f32,
    pub seed: u32,
}

/// One fire point on a damaged building (D46): flames and smoke rising from it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fire {
    pub entity: u32,
    /// The base of the flames (on the roof or upper body).
    pub position: Vec3,
    /// Flame size in metres (0 shows nothing).
    pub size: f32,
    /// How badly the building burns, 0–1: denser, darker smoke.
    pub severity: f32,
    pub seed: u32,
    /// Its place in its building's ignition order (0: the first to burn).
    pub rank: u8,
}

/// One sample of a swung blade: where its base and tip are.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BladeSample {
    pub tick: f64,
    pub base: Vec3,
    pub tip: Vec3,
}

/// Everything effects show of one tick.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct EffectSnapshot {
    pub tick: u32,
    /// Sorted by id.
    pub cues: Vec<CueView>,
    /// Lights a mission holds at points (`mission.light_at`).
    pub lights: Vec<ScriptedLight>,
    /// The scenery's looping effects (D118), the same every tick: the render thread plays
    /// those on screen ([`frame::EffectEvaluator::set_scenery_view`]).
    pub scenery: Option<Arc<[SceneryEffect]>>,
}

/// A looping effect a piece of scenery plays (D118), resolved in the effect table.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SceneryEffect {
    /// Index in the effect table.
    pub effect: u16,
    pub position: Vec3,
    /// Its phase and randomness.
    pub seed: u32,
}

/// A light a mission holds at a point: its strength eases from `from` to `to` over
/// `ticks` from `start`, then holds. The first of the effect lights.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScriptedLight {
    pub position: Vec3,
    /// Linear colour.
    pub color: [f32; 3],
    pub range: f32,
    pub from: f32,
    pub to: f32,
    pub start: f64,
    pub ticks: f64,
}

impl ScriptedLight {
    /// The strength at render tick `tick`.
    pub fn strength(&self, tick: f64) -> f32 {
        let t = if self.ticks <= 0.0 {
            1.0
        } else {
            ((tick - self.start) / self.ticks).clamp(0.0, 1.0) as f32
        };
        let t = t * t * (3.0 - 2.0 * t);
        self.from + (self.to - self.from) * t
    }
}

#[derive(Debug, Clone)]
struct Cue {
    view: CueView,
    recipe: Option<u32>,
    ability: Option<u16>,
    cast: Option<u32>,
    /// The anchored entity.
    entity: Option<u32>,
    /// The units at the event's origin and target: a graph layer's two ends follow them.
    ends: (Option<u32>, Option<u32>),
    /// The event's caster (a graph layer's team colour is its owner's).
    caster: Option<u32>,
    /// Status cues: holder and status name hash.
    holder: Option<(u32, u64)>,
    /// `revivalStarted` cues: the hero.
    hero: Option<u32>,
    /// The root at emission (cues that stop following keep it).
    base: Vec3,
    offset: Vec3,
    follow: bool,
    travels: bool,
    light: bool,
    /// Effect model triangles it draws.
    triangles: u32,
}

/// A play outside ability events (shell impacts, construction dust, tools).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Play {
    pub effect: usize,
    /// Simulation tick it starts on.
    pub tick: f64,
    pub seed: u32,
    /// Where it lands (its root, before the layer offsets).
    pub at: Vec3,
    /// Where travelling layers start (`at` when `None`).
    pub from: Option<Vec3>,
}

/// A status a unit has, as the viewer sees it.
#[derive(Debug, Clone, PartialEq)]
pub struct StatusSighting {
    pub entity: u32,
    pub ability: u16,
    pub status: String,
    pub source: u32,
    pub started: u32,
    pub expires: u32,
    pub aura: bool,
    /// Where the unit stands.
    pub at: Vec3,
}

/// A delivery in flight.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DeliverySighting {
    pub cast: u32,
    pub ability: u16,
    pub position: Vec3,
    pub direction: Vec3,
}

/// A fallen hero returning through an ability.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ReturnSighting {
    pub hero: u32,
    pub ability: u16,
    pub started: u32,
    pub due: u32,
    pub at: Option<Vec3>,
}

/// A shell in flight or landed.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShellSighting {
    pub id: u32,
    pub launched: u32,
    pub impact: u32,
    /// The shooter's impact effect.
    pub effect: Option<usize>,
    pub at: Vec3,
    pub radius: f32,
}

/// What the viewer sees in one tick that effects follow.
#[derive(Debug, Clone, Default)]
pub struct Sightings<'a> {
    pub tick: u32,
    /// Recent ability events (new ones play once).
    pub events: &'a [AbilityEvent],
    pub statuses: Vec<StatusSighting>,
    pub deliveries: Vec<DeliverySighting>,
    pub returns: Vec<ReturnSighting>,
    pub shells: Vec<ShellSighting>,
}

/// An effect model as the live model catalog knows it.
#[derive(Debug, Clone, PartialEq)]
pub struct ModelRef {
    /// Index in the live model catalog.
    pub index: u32,
    pub triangles: u32,
    /// Clips: name, index and length in seconds.
    pub clips: Vec<(String, u16, f32)>,
}

/// The effects bound to every ability, and the cues playing now.
pub struct EffectDirector {
    table: Arc<EffectTable>,
    recipes: Vec<Recipe>,
    /// Recipe ranges by ability index.
    by_ability: Vec<(u32, u32)>,
    /// Impact effect by shooter definition name.
    impacts: BTreeMap<String, usize>,
    cues: Vec<Cue>,
    next_id: u32,
    last_event: u32,
    last_tick: u32,
    /// Shells whose impact played, with their launch tick.
    landed: BTreeMap<u32, u32>,
    /// Casts whose projectile event played, with the tick last seen.
    projectiles: BTreeMap<u32, u32>,
    /// The fight's own effects, by table index (`rules.fightEffects`).
    fight: FightEffects,
    /// Blades leaving a trail, by entity: their strike, cues and the tick of their last
    /// sample.
    blades: BTreeMap<u32, (u32, Vec<u32>, u32)>,
    /// Fire points burning, by entity and rank: their cues.
    fires: BTreeMap<(u32, u8), Vec<u32>>,
    /// What the effects' Sound nodes ask to be heard this tick ([`Self::take_sounds`]).
    sounds: Vec<crate::sounds::SoundCue>,
    /// Effect models by entry name, resolved when the director is made.
    models: BTreeMap<String, ModelRef>,
    /// Light cues of looping state effects ([`EffectDirector::play_ambient`]).
    ambient: BTreeSet<u32>,
    /// The scenery's looping effects (D118), handed on in every snapshot.
    scenery: Option<Arc<[SceneryEffect]>>,
}

/// The effects of a fight's own moments (`rules.fightEffects`), by table index.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct FightEffects {
    hit_spark: Option<usize>,
    hit_dust: Option<usize>,
    blade_trail: Option<usize>,
    burning: Option<usize>,
}

/// FNV-1a: status names as keys without keeping strings.
fn hash(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    })
}

fn cells(m: Milli) -> (f32, f32) {
    (
        m.x as f32 / Milli::CELL as f32,
        m.y as f32 / Milli::CELL as f32,
    )
}

/// An event point in world space.
fn event_point(x: i32, y: i32, height: f64) -> Vec3 {
    let (x, z) = cells(Milli { x, y });
    Vec3::new(x, height as f32, z)
}

/// What starts a cue.
struct Trigger {
    ability: Option<u16>,
    event: EffectEvent,
    cast: Option<u32>,
    seed: u32,
    tick: f64,
    caster: Option<u32>,
    /// The unit standing at `origin` (a graph layer's near end follows it).
    source: Option<u32>,
    target: Option<u32>,
    origin: Vec3,
    point: Vec3,
    duration: Option<f64>,
    status: Option<String>,
    /// How it is turned and how large it plays (the fight's own effects).
    rotation: Quat,
    scale: f32,
}

impl Trigger {
    /// A play outside ability events: from `play.from` (or where it lands) to `play.at`.
    fn of_play(
        play: &Play,
        event: EffectEvent,
        duration: Option<f64>,
        target: Option<u32>,
    ) -> Self {
        Self {
            ability: None,
            event,
            cast: None,
            seed: play.seed,
            tick: play.tick,
            caster: None,
            source: None,
            target,
            origin: play.from.unwrap_or(play.at),
            point: play.at,
            duration,
            status: None,
            rotation: Quat::IDENTITY,
            scale: 1.0,
        }
    }
}

/// The layers of effect `effect` that cues play: those not born of another layer's events.
fn cued(table: &EffectTable, effect: usize) -> impl Iterator<Item = usize> + '_ {
    table.effects[effect]
        .layers
        .iter()
        .enumerate()
        .filter(|(_, l)| l.parent.is_none())
        .map(|(i, _)| i)
}

impl EffectDirector {
    /// Binds the cooked `table` to every ability's presentation in `content`; `resolve`
    /// finds each effect model in the live model catalog (all of them load up front).
    pub fn new(
        content: &Content,
        table: Arc<EffectTable>,
        resolve: impl FnMut(&str) -> Option<ModelRef>,
    ) -> Self {
        let presentations: Vec<Option<&Presentation>> = content
            .abilities
            .abilities
            .iter()
            .map(|a| Some(&a.presentation))
            .collect();
        let mut impacts = BTreeMap::new();
        for d in &content.definitions {
            if let Some(effect) = content
                .look(d.id.as_str())
                .and_then(|a| a.impact_effect.as_ref())
                .and_then(|id| table.find(id.as_str()))
            {
                impacts.insert(d.id.to_string(), effect);
            }
        }
        let fight = &content.rules.fight_effects;
        let find =
            |id: &Option<canopy_content::Id>| id.as_ref().and_then(|id| table.find(id.as_str()));
        let fight = FightEffects {
            hit_spark: find(&fight.hit_spark),
            hit_dust: find(&fight.hit_dust),
            blade_trail: find(&fight.blade_trail),
            burning: find(&fight.burning),
        };
        let mut director = Self::bind(table, &presentations, impacts, resolve);
        director.fight = fight;
        director
    }

    /// Binds `table` to the presentations of abilities by index; `impacts` are the shell
    /// impact effects by shooter definition.
    pub fn bind(
        table: Arc<EffectTable>,
        presentations: &[Option<&Presentation>],
        impacts: BTreeMap<String, usize>,
        mut resolve: impl FnMut(&str) -> Option<ModelRef>,
    ) -> Self {
        let mut models = BTreeMap::new();
        for layer in table.effects.iter().flat_map(|e| &e.layers) {
            if let Some((model, _)) = layer.model()
                && !models.contains_key(model)
                && let Some(found) = resolve(model)
            {
                models.insert(model.to_string(), found);
            }
        }
        let mut recipes = Vec::new();
        let mut by_ability = Vec::new();
        for presentation in presentations {
            let first = recipes.len() as u32;
            if let Some(presentation) = presentation {
                for binding in &presentation.effects {
                    let Some(effect) = table.find(binding.effect.as_str()) else {
                        tracing::warn!(effect = %binding.effect.as_str(), "effect not cooked");
                        continue;
                    };
                    for layer in cued(&table, effect) {
                        let l = &table.effects[effect].layers[layer];
                        recipes.push(Recipe {
                            effect: effect as u16,
                            layer: layer as u16,
                            event: binding.event,
                            status: binding.status_id.clone(),
                            caster: l.at_source || binding.anchor == BindingAnchor::Caster,
                            status_lifetime: binding.lifetime == BindingLifetime::Status,
                            duration_from: binding.duration_from.is_some(),
                        });
                    }
                }
            }
            by_ability.push((first, recipes.len() as u32));
        }
        Self {
            table,
            recipes,
            by_ability,
            impacts,
            cues: Vec::new(),
            next_id: 1,
            last_event: 0,
            last_tick: 0,
            landed: BTreeMap::new(),
            projectiles: BTreeMap::new(),
            fight: FightEffects::default(),
            blades: BTreeMap::new(),
            fires: BTreeMap::new(),
            sounds: Vec::new(),
            models,
            ambient: BTreeSet::new(),
            scenery: None,
        }
    }

    /// The scenery's looping effects (D118, [`crate::statics::SceneryEffectSpot`]); those
    /// naming an effect the table lacks are left out (warned).
    pub fn set_scenery(&mut self, spots: &[crate::statics::SceneryEffectSpot]) {
        let resolved: Vec<SceneryEffect> = spots
            .iter()
            .filter_map(|s| match self.table.find(&s.effect) {
                Some(effect) => Some(SceneryEffect {
                    effect: effect as u16,
                    position: s.position,
                    seed: s.seed,
                }),
                None => {
                    tracing::warn!(effect = %s.effect, "scenery effect not cooked: not shown");
                    None
                }
            })
            .collect();
        self.scenery = (!resolved.is_empty()).then(|| Arc::from(resolved));
    }

    /// Forgets every effect in play (the world jumped to another moment: a replay seek);
    /// the next tick starts afresh.
    pub fn reset(&mut self) {
        self.clear();
    }

    /// The cooked effect table from `pack`, or an empty one (warned) when the pack has none.
    pub fn table(pack: Option<&Pack>) -> Arc<EffectTable> {
        match pack.map(Pack::effects) {
            Some(Ok(table)) => Arc::new(table),
            Some(Err(error)) => {
                tracing::warn!("no effects shown: {error}");
                Arc::default()
            }
            None => Arc::default(),
        }
    }

    pub fn effect_table(&self) -> &Arc<EffectTable> {
        &self.table
    }

    /// Recipes bound to abilities.
    pub fn recipe_count(&self) -> usize {
        self.recipes.len()
    }

    pub fn cue_count(&self) -> usize {
        self.cues.len()
    }

    /// Ends every cue.
    pub fn clear(&mut self) {
        self.cues.clear();
        self.landed.clear();
        self.projectiles.clear();
        self.blades.clear();
        self.fires.clear();
        self.sounds.clear();
        self.last_event = 0;
        self.last_tick = 0;
    }

    fn recipes_of(&self, ability: Option<u16>) -> std::ops::Range<usize> {
        ability
            .and_then(|a| self.by_ability.get(usize::from(a)))
            .map_or(0..0, |&(a, b)| a as usize..b as usize)
    }

    /// Plays every recipe bound to an event.
    fn trigger(&mut self, trigger: &Trigger) {
        if trigger.event == EffectEvent::Cancelled
            && let Some(cast) = trigger.cast
        {
            self.cues.retain(|c| c.cast != Some(cast));
        }
        for i in self.recipes_of(trigger.ability) {
            let r = &self.recipes[i];
            if r.event == trigger.event
                && r.status
                    .as_deref()
                    .is_none_or(|s| Some(s) == trigger.status.as_deref())
            {
                self.emit(trigger, Some(i), None);
            }
        }
    }

    /// Starts one cue of `recipe` (or of `layer` for standalone plays).
    fn emit(
        &mut self,
        trigger: &Trigger,
        recipe: Option<usize>,
        layer: Option<(usize, usize)>,
    ) -> Option<u32> {
        let (effect, layer_index, caster, status_lifetime, duration_from) = match (recipe, layer) {
            (Some(i), _) => {
                let r = &self.recipes[i];
                (
                    usize::from(r.effect),
                    usize::from(r.layer),
                    r.caster,
                    r.status_lifetime,
                    r.duration_from,
                )
            }
            (None, Some((e, l))) => {
                let layer = &self.table.effects[e].layers[l];
                // Weapon flights pass their duration to travelling layers.
                let flight = trigger.duration.is_some() && layer.travel.is_some();
                (e, l, layer.at_source, false, flight)
            }
            (None, None) => return None,
        };
        let table = self.table.clone();
        let effect_def = &table.effects[effect];
        let l = &effect_def.layers[layer_index];
        let entity = if caster {
            trigger.caster
        } else {
            trigger.target
        };
        let holder = (trigger.event == EffectEvent::StatusApplied)
            .then(|| {
                trigger
                    .target
                    .map(|t| (t, hash(trigger.status.as_deref().unwrap_or(""))))
            })
            .flatten();
        // A status shows once on its holder however often it is applied again (a passive
        // refreshing it every few ticks is a new cast each time).
        if status_lifetime
            && recipe.is_some()
            && self
                .cues
                .iter()
                .any(|c| c.holder == holder && c.recipe == recipe.map(|r| r as u32))
        {
            return None;
        }
        let (room, live) = if recipe.is_some() {
            (
                MAX_CUES,
                self.cues.iter().filter(|c| c.recipe.is_some()).count(),
            )
        } else {
            (
                MAX_PLAY_CUES,
                self.cues.iter().filter(|c| c.recipe.is_none()).count(),
            )
        };
        if live >= room {
            tracing::debug!("effect cue budget reached");
            return None;
        }
        let light = l.lights();
        if light && self.cues.iter().filter(|c| c.light).count() >= MAX_LIGHTS {
            return None;
        }
        let mut model = None;
        let mut triangles = 0;
        if let Some((name, clip)) = l.model() {
            let found = self.models.get(name)?;
            if found.triangles > MAX_TRIANGLES_PER_MODEL {
                tracing::warn!(model = %name, "effect model exceeds 10,000 triangles");
                return None;
            }
            let (count, used) = self
                .cues
                .iter()
                .filter(|c| c.triangles > 0)
                .fold((0, 0), |(n, t), c| (n + 1, t + c.triangles));
            if count + 1 > MAX_MODELS || used + found.triangles > MAX_MODEL_TRIANGLES {
                return None;
            }
            triangles = found.triangles.max(1);
            let clip =
                clip.and_then(|name| found.clips.iter().find(|c| c.0 == name).map(|c| (c.1, c.2)));
            model = Some((found.index, clip));
        }
        // A travelling layer flies its own time, or the delivery's; any other layer plays
        // its effect's.
        let period = seconds_ticks(effect_def.duration);
        let mut duration = l.travel.map_or(period, |t| seconds_ticks(t.duration));
        if duration_from && let Some(d) = trigger.duration {
            duration = d;
        }
        let start = trigger.tick + seconds_ticks(l.start);
        // A layer riding a delivery's flight plays until the delivery lands (the flight's
        // estimate can run short, and its end is when the missile's impact layers fire).
        let rides_flight = trigger.event == EffectEvent::Projectile;
        let finite_end = (recipe.is_some()
            && !status_lifetime
            && !rides_flight
            && (l.sustain || effect_def.looping))
            .then_some(start + if duration_from { duration } else { period });
        let point = if caster {
            trigger.origin
        } else {
            trigger.point
        };
        let offset = Vec3::from_array(l.offset);
        let base = point + offset + Vec3::Y * ROOT_LIFT;
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1).max(1);
        self.cues.push(Cue {
            view: CueView {
                id,
                effect: effect as u16,
                layer: layer_index as u16,
                seed: trigger.seed,
                start,
                finite_end,
                status_lifetime,
                duration,
                root: base,
                rotation: trigger.rotation,
                scale: trigger.scale,
                hidden: false,
                origin: trigger.origin,
                destination: trigger.point,
                flight: None,
                team: None,
                model,
            },
            recipe: recipe.map(|r| r as u32),
            ability: trigger.ability,
            cast: trigger.cast,
            entity,
            ends: (trigger.source, trigger.target),
            caster: trigger.caster,
            holder,
            hero: (trigger.event == EffectEvent::RevivalStarted)
                .then_some(trigger.target)
                .flatten(),
            base,
            offset,
            follow: l.follow,
            // A layer bound to a delivery's launch rides its flight (its emitter is carried).
            travels: l.travel.is_some() || rides_flight,
            light,
            triangles,
        });
        Some(id)
    }

    /// Starts every cued layer of `effect` for `trigger`; returns the cues started.
    fn emit_all(&mut self, trigger: &Trigger, effect: usize, ambient: bool) -> Vec<u32> {
        let mut started = Vec::new();
        let live: BTreeSet<u32> = self.cues.iter().map(|c| c.view.id).collect();
        self.ambient.retain(|id| live.contains(id));
        let table = self.table.clone();
        for layer in cued(&table, effect) {
            let light = table.effects[effect].layers[layer].lights();
            if ambient && light && self.ambient.len() >= AMBIENT_LIGHTS {
                continue;
            }
            if let Some(id) = self.emit(trigger, None, Some((effect, layer))) {
                if ambient && light {
                    self.ambient.insert(id);
                }
                started.push(id);
            }
        }
        started
    }

    /// Plays `play.effect` outside ability events; every enabled layer starts. Returns
    /// the cues started (for [`EffectDirector::stop`]).
    pub fn play(&mut self, play: Play) -> Vec<u32> {
        self.play_turned(play, Quat::IDENTITY, 1.0)
    }

    /// [`Self::play`], turned by `rotation` and `scale` times as large.
    fn play_turned(&mut self, play: Play, rotation: Quat, scale: f32) -> Vec<u32> {
        if play.effect >= self.table.effects.len() {
            return Vec::new();
        }
        let trigger = Trigger {
            rotation,
            scale,
            ..Trigger::of_play(&play, EffectEvent::Released, None, None)
        };
        self.emit_all(&trigger, play.effect, false)
    }

    /// Plays a weapon effect for a missile or shell in flight: travelling layers run from
    /// `play.from` to `play.at` over `duration` ticks and home on `target`.
    pub fn play_flight(&mut self, play: Play, duration: f64, target: Option<u32>) -> Vec<u32> {
        if play.effect >= self.table.effects.len() {
            return Vec::new();
        }
        let trigger = Trigger::of_play(&play, EffectEvent::Projectile, Some(duration), target);
        self.emit_all(&trigger, play.effect, false)
    }

    /// Ends the given cues (what they left lives out its life).
    pub fn stop(&mut self, cues: &[u32]) {
        self.cues.retain(|c| !cues.contains(&c.view.id));
    }

    /// The table index of an effect id.
    pub fn find(&self, id: &str) -> Option<usize> {
        self.table.find(id)
    }

    /// Plays a looping state effect of a building or unit (D65) like [`Self::play`], but
    /// its light layers take only the [`AMBIENT_LIGHTS`] share of the effect lights, so
    /// working machines never starve spell flashes and impacts of theirs.
    pub fn play_ambient(&mut self, play: Play) -> Vec<u32> {
        if play.effect >= self.table.effects.len() {
            return Vec::new();
        }
        let trigger = Trigger::of_play(&play, EffectEvent::Released, None, None);
        self.emit_all(&trigger, play.effect, true)
    }

    /// Moves cues to new roots (looping state effects following a socket of a moving
    /// model), keeping each layer's own offset.
    pub fn relocate(&mut self, moves: &BTreeMap<u32, Vec3>) {
        if moves.is_empty() {
            return;
        }
        for c in &mut self.cues {
            if let Some(&at) = moves.get(&c.view.id) {
                c.base = at + c.offset + Vec3::Y * ROOT_LIFT;
                c.view.root = c.base;
            }
        }
    }

    /// A blow landing on a unit or building: the fight's hit sparks, turned away from the
    /// striker and as large as the blow.
    pub fn spark(&mut self, spark: Spark) {
        let Some(effect) = self.fight.hit_spark else {
            return;
        };
        let play = Play {
            effect,
            tick: spark.tick,
            seed: spark.entity ^ (spark.tick as u32).wrapping_mul(0x9e37_79b9),
            at: spark.position,
            from: None,
        };
        let power = spark.power.clamp(0.5, 2.0);
        self.play_turned(play, Quat::from_rotation_y(spark.angle), power / 0.5);
    }

    /// Where a melee blow landed: the fight's hit dust, blown along the swing.
    pub fn hit_dust(&mut self, dust: HitDust) {
        let Some(effect) = self.fight.hit_dust else {
            return;
        };
        let play = Play {
            effect,
            tick: dust.tick,
            seed: dust.seed,
            at: dust.position,
            from: None,
        };
        let along = Quat::from_rotation_y(dust.direction.x.atan2(dust.direction.z));
        self.play_turned(play, along, dust.power.clamp(0.6, 2.5));
    }

    /// The fire points burning this tick: each keeps a burning effect as large as its
    /// flames for as long as it burns, at most [`MAX_FIRES`].
    pub fn burn(&mut self, fires: impl IntoIterator<Item = Fire>) {
        let Some(effect) = self.fight.burning else {
            return;
        };
        let mut now = BTreeMap::new();
        for f in fires.into_iter().filter(|f| f.size > 0.0).take(MAX_FIRES) {
            let key = (f.entity, f.rank);
            let cues = match self.fires.remove(&key) {
                Some(cues) => cues,
                None => {
                    let play = Play {
                        effect,
                        tick: f64::from(self.last_tick),
                        seed: f.seed,
                        at: f.position,
                        from: None,
                    };
                    self.play_turned(play, Quat::IDENTITY, f.size)
                }
            };
            now.insert(key, cues);
        }
        let out: Vec<u32> = self.fires.values().flatten().copied().collect();
        self.stop(&out);
        self.fires = now;
    }

    /// A blade sample of `entity` swinging strike `strike`: the fight's blade trail rides
    /// the outer two-thirds of the blade (the wrist stays clear) until the swing ends.
    pub fn blade(&mut self, entity: u32, strike: u32, sample: BladeSample) {
        let Some(effect) = self.fight.blade_trail else {
            return;
        };
        let at = sample.base.lerp(sample.tip, 0.35).lerp(sample.tip, 0.5);
        let tick = sample.tick as u32;
        let fresh = self.blades.get(&entity).is_none_or(|b| b.0 != strike);
        if fresh {
            if let Some((_, cues, _)) = self.blades.remove(&entity) {
                self.stop(&cues);
            }
            let play = Play {
                effect,
                tick: sample.tick,
                seed: entity ^ strike.wrapping_mul(0x85eb_ca6b),
                at,
                from: None,
            };
            let length = sample.base.distance(sample.tip) * 0.65;
            let cues = self.play_turned(play, Quat::IDENTITY, length.max(0.1));
            self.blades.insert(entity, (strike, cues, tick));
        }
        let (_, cues, last) = self.blades.get_mut(&entity).expect("inserted");
        *last = tick;
        for c in self.cues.iter_mut().filter(|c| cues.contains(&c.view.id)) {
            c.view.flight = Some(Flight {
                position: at,
                direction: (sample.tip - sample.base).normalize_or(Vec3::Y),
            });
        }
    }

    /// Follows the view of tick `view.tick`: plays new events, follows statuses,
    /// deliveries and returns, lands shells and moves every cue to where it stands now.
    pub fn update(
        &mut self,
        view: &View,
        scene: &dyn EffectScene,
        catalog: &canopy_sim::catalog::Catalog,
    ) -> EffectSnapshot {
        let _span = tracing::trace_span!("effects").entered();
        let tick = view.tick;
        let statuses = view
            .entities
            .iter()
            .filter(|e| !e.remembered && e.public.hp.is_none_or(|hp| hp > 0))
            .filter_map(|e| Some((e, e.magic.as_ref()?)))
            .flat_map(|(e, magic)| {
                let entity = e.id().0;
                let at = scene.anchor(entity).unwrap_or_else(|| {
                    let (x, z) = cells(e.public.position);
                    Vec3::new(
                        x,
                        scene.floor(e.public.position, e.public.surface.as_deref()),
                        z,
                    )
                });
                magic.statuses.iter().map(move |s| StatusSighting {
                    entity,
                    ability: s.ability.0,
                    status: s.status.clone(),
                    source: s.source.0,
                    started: s.started,
                    expires: s.expires,
                    aura: s.aura,
                    at,
                })
            })
            .collect();
        let deliveries = view
            .spells
            .deliveries
            .iter()
            .map(|d| {
                let (x, z) = cells(Milli {
                    x: d.position.0,
                    y: d.position.1,
                });
                DeliverySighting {
                    cast: d.cast,
                    ability: d.ability.0,
                    position: Vec3::new(x, d.position.2 as f32, z),
                    direction: Vec3::new(
                        d.direction.0 as f32,
                        d.direction.2 as f32,
                        d.direction.1 as f32,
                    ),
                }
            })
            .collect();
        let returns = view
            .spells
            .returns
            .iter()
            .map(|&(hero, ability, started, due)| ReturnSighting {
                hero: hero.0,
                ability: ability.0,
                started,
                due,
                at: view.entity(hero).map(|e| {
                    let (x, z) = cells(e.public.position);
                    Vec3::new(
                        x,
                        scene.floor(e.public.position, e.public.surface.as_deref()),
                        z,
                    )
                }),
            })
            .collect();
        let shells = view
            .battle
            .shells
            .iter()
            .map(|shell| {
                let (x, z) = cells(shell.target.position);
                ShellSighting {
                    id: shell.id,
                    launched: shell.launched,
                    impact: shell.impact,
                    effect: self
                        .impacts
                        .get(catalog.id(shell.definition).as_str())
                        .copied(),
                    at: Vec3::new(
                        x,
                        scene.floor(shell.target.position, shell.target.surface.as_deref()),
                        z,
                    ),
                    radius: shell.radius_milli as f32 / Milli::CELL as f32,
                }
            })
            .collect();
        self.step(
            &Sightings {
                tick,
                events: &view.spells.events,
                statuses,
                deliveries,
                returns,
                shells,
            },
            scene,
        )
    }

    /// One tick of what the viewer sees (see [`EffectDirector::update`]).
    pub fn step(&mut self, seen: &Sightings<'_>, scene: &dyn EffectScene) -> EffectSnapshot {
        let tick = seen.tick;
        if tick < self.last_tick {
            self.clear();
        }
        self.last_tick = tick;
        self.events(seen.events);
        self.statuses(tick, &seen.statuses);
        self.deliveries(tick, &seen.deliveries, scene);
        self.returns(tick, &seen.returns);
        self.shells(tick, &seen.shells);
        self.expire(f64::from(tick));
        self.place(scene);
        self.cues.sort_by_key(|c| c.view.id);
        self.hear(tick);
        // A blade no longer swung stops leaving its trail.
        let ended: Vec<u32> = self
            .blades
            .values()
            .filter(|(_, _, last)| tick.saturating_sub(*last) > BLADE_TICKS)
            .flat_map(|(_, cues, _)| cues.iter().copied())
            .collect();
        if !ended.is_empty() {
            self.stop(&ended);
            self.blades
                .retain(|_, (_, _, last)| tick.saturating_sub(*last) <= BLADE_TICKS);
        }
        EffectSnapshot {
            tick,
            cues: self.cues.iter().map(|c| c.view.clone()).collect(),
            lights: Vec::new(),
            scenery: self.scenery.clone(),
        }
    }

    /// What the cues' Sound nodes ask to be heard at `tick`: the sound of every particle
    /// alive now, held by its cue and particle (started as it is born, fading when it
    /// dies).
    fn hear(&mut self, tick: u32) {
        use canopy_fx::track::Output;
        let table = &self.table;
        for c in &self.cues {
            let v = &c.view;
            let effect = &table.effects[usize::from(v.effect)];
            let Some(track) = effect.layers[usize::from(v.layer)].track.as_ref() else {
                continue;
            };
            let sounds = track.outputs.iter().filter_map(|o| match o {
                Output::Sound { sound } => Some(sound),
                _ => None,
            });
            let now = tick_seconds(f64::from(tick) - v.start);
            if now < 0.0 || v.hidden {
                continue;
            }
            let end = if effect.looping || v.status_lifetime || track.ends_with_effect {
                f64::INFINITY
            } else {
                f64::from(effect.duration)
            };
            let life = if track.ends_with_effect {
                now + 1.0
            } else {
                f64::from(track.life)
            };
            let at = [v.root.x, v.root.z];
            for sound in sounds {
                for (index, _) in graphs::track_births(&track.spawners, now, life, end) {
                    self.sounds.push(crate::sounds::SoundCue {
                        sound: sound.clone(),
                        at,
                        // Effect loops apart from bodies' (their keys are below 2⁶³).
                        hold: Some(
                            (1 << 63) | (u64::from(v.id) << 24) | u64::from(index & 0xff_ffff),
                        ),
                    });
                }
            }
        }
    }

    /// The sounds the effects asked for since the last call ([`crate::sounds::SoundCue`]).
    pub fn take_sounds(&mut self) -> Vec<crate::sounds::SoundCue> {
        std::mem::take(&mut self.sounds)
    }

    fn events(&mut self, events: &[AbilityEvent]) {
        if events
            .iter()
            .map(|e| e.id)
            .max()
            .is_some_and(|newest| newest < self.last_event)
        {
            self.last_event = 0;
        }
        let last = self.last_event;
        for event in events.iter().filter(|e| e.id > last) {
            self.last_event = self.last_event.max(event.id);
            let kind = effect_event(event.kind);
            if kind == EffectEvent::Projectile {
                // A delivery shows its projectile once per cast (D14).
                if self.projectiles.contains_key(&event.cast) {
                    continue;
                }
                self.projectiles.insert(event.cast, event.tick);
            }
            let trigger = Trigger {
                ability: Some(event.ability.0),
                event: kind,
                cast: Some(event.cast),
                seed: event.cast,
                tick: f64::from(event.tick),
                caster: Some(event.caster.0),
                source: Some(event.source.0),
                target: event.target.map(|t| t.0),
                origin: event_point(event.origin.x, event.origin.y, event.origin.height),
                point: event_point(event.point.x, event.point.y, event.point.height),
                duration: event.duration_ticks.map(f64::from),
                status: event.status.clone(),
                rotation: Quat::IDENTITY,
                scale: 1.0,
            };
            self.trigger(&trigger);
        }
    }

    fn statuses(&mut self, tick: u32, statuses: &[StatusSighting]) {
        let mut live: BTreeSet<(u32, u16, u64)> = BTreeSet::new();
        let mut existing: BTreeSet<(u32, u64, u32)> = self
            .cues
            .iter()
            .filter_map(|c| Some((c.holder?, c.recipe?)))
            .map(|((e, s), r)| (e, s, r))
            .collect();
        for s in statuses {
            if s.expires <= tick {
                continue;
            }
            let ability = Some(s.ability);
            let status = hash(&s.status);
            live.insert((s.entity, s.ability, status));
            for i in self.recipes_of(ability) {
                let r = &self.recipes[i];
                if r.event != EffectEvent::StatusApplied
                    || r.status.as_deref().is_some_and(|f| f != s.status)
                    || existing.contains(&(s.entity, status, i as u32))
                {
                    continue;
                }
                let start = if !s.aura {
                    s.started
                } else if r.status_lifetime {
                    0
                } else {
                    tick / AURA_PULSE_TICKS * AURA_PULSE_TICKS
                };
                let trigger = Trigger {
                    ability,
                    event: EffectEvent::StatusApplied,
                    cast: None,
                    seed: s.started ^ s.source.wrapping_mul(31),
                    tick: f64::from(start),
                    caster: Some(s.source),
                    source: Some(s.source),
                    target: Some(s.entity),
                    origin: s.at,
                    point: s.at,
                    duration: Some(f64::from(if s.aura {
                        AURA_PULSE_TICKS
                    } else {
                        s.expires.saturating_sub(s.started)
                    })),
                    status: Some(s.status.clone()),
                    rotation: Quat::IDENTITY,
                    scale: 1.0,
                };
                if self.emit(&trigger, Some(i), None).is_some() {
                    existing.insert((s.entity, status, i as u32));
                }
            }
        }
        // Every cue of a status ends with it (finite aura pulses also end on their own).
        self.cues.retain(|c| match (c.holder, c.ability) {
            (Some((entity, status)), Some(ability)) => live.contains(&(entity, ability, status)),
            (Some(_), None) => false,
            _ => true,
        });
    }

    fn deliveries(&mut self, tick: u32, deliveries: &[DeliverySighting], scene: &dyn EffectScene) {
        let live: BTreeSet<u32> = deliveries.iter().map(|d| d.cast).collect();
        // Travelling layers of ability effects show only while their delivery (or the
        // weapon missile carrying their cast) flies.
        self.cues.retain(|c| {
            let flying = c
                .cast
                .is_some_and(|cast| live.contains(&cast) || scene.missile_pose(cast).is_some());
            // What they left behind lives out its life.
            !c.travels || c.recipe.is_none() || flying
        });
        for d in deliveries {
            let has_travel = self
                .cues
                .iter()
                .any(|c| c.cast == Some(d.cast) && c.travels);
            if !has_travel && !self.projectiles.contains_key(&d.cast) {
                self.projectiles.insert(d.cast, tick);
                let trigger = Trigger {
                    ability: Some(d.ability),
                    event: EffectEvent::Projectile,
                    cast: Some(d.cast),
                    seed: d.cast,
                    tick: f64::from(tick),
                    caster: None,
                    source: None,
                    target: None,
                    origin: d.position,
                    point: d.position,
                    duration: None,
                    status: None,
                    rotation: Quat::IDENTITY,
                    scale: 1.0,
                };
                self.trigger(&trigger);
            }
            if let Some(seen) = self.projectiles.get_mut(&d.cast) {
                *seen = tick;
            }
            for c in self
                .cues
                .iter_mut()
                .filter(|c| c.cast == Some(d.cast) && c.travels)
            {
                c.view.flight = Some(Flight {
                    position: d.position,
                    direction: d.direction,
                });
            }
        }
        self.projectiles
            .retain(|_, seen| tick.saturating_sub(*seen) <= PROJECTILE_MEMORY_TICKS);
    }

    fn returns(&mut self, tick: u32, returns: &[ReturnSighting]) {
        let mut live: BTreeSet<(u32, u16)> = BTreeSet::new();
        for r in returns {
            if tick >= r.due {
                continue;
            }
            live.insert((r.hero, r.ability));
            let Some(at) = r.at else { continue };
            for i in self.recipes_of(Some(r.ability)) {
                if self.recipes[i].event != EffectEvent::RevivalStarted
                    || self
                        .cues
                        .iter()
                        .any(|c| c.hero == Some(r.hero) && c.recipe == Some(i as u32))
                {
                    continue;
                }
                let trigger = Trigger {
                    ability: Some(r.ability),
                    event: EffectEvent::RevivalStarted,
                    cast: None,
                    seed: r.started ^ r.hero,
                    tick: f64::from(r.started),
                    caster: Some(r.hero),
                    source: Some(r.hero),
                    target: Some(r.hero),
                    origin: at,
                    point: at,
                    duration: Some(f64::from(r.due.saturating_sub(r.started))),
                    status: None,
                    rotation: Quat::IDENTITY,
                    scale: 1.0,
                };
                self.emit(&trigger, Some(i), None);
            }
        }
        let recipes = &self.recipes;
        self.cues.retain(|c| {
            c.recipe
                .is_none_or(|r| recipes[r as usize].event != EffectEvent::RevivalStarted)
                || c.hero.zip(c.ability).is_some_and(|key| live.contains(&key))
        });
    }

    fn shells(&mut self, tick: u32, shells: &[ShellSighting]) {
        let live: BTreeSet<u32> = shells.iter().map(|s| s.id).collect();
        self.landed.retain(|id, _| live.contains(id));
        for shell in shells {
            if tick < shell.impact || self.landed.get(&shell.id) == Some(&shell.launched) {
                continue;
            }
            self.landed.insert(shell.id, shell.launched);
            let Some(effect) = shell.effect else { continue };
            self.play(Play {
                effect,
                tick: f64::from(shell.impact),
                seed: shell.id,
                at: shell.at,
                from: None,
            });
        }
    }

    /// Ends cues that are over by `tick` (their evaluation would show nothing).
    fn expire(&mut self, tick: f64) {
        let table = &self.table;
        self.cues.retain(|c| {
            let v = &c.view;
            if v.finite_end.is_some_and(|end| tick >= end) {
                return false;
            }
            let effect = &table.effects[usize::from(v.effect)];
            let l = &effect.layers[usize::from(v.layer)];
            if l.sustain || v.status_lifetime || effect.looping || v.flight.is_some() {
                return true;
            }
            let length = v.duration.max(seconds_ticks(effect.duration));
            tick - v.start < length + frame::tail_ticks(l)
        });
    }

    /// Moves following cues onto their anchors, the ends of every cue onto its caster
    /// and target, and travelling cues onto the missiles carrying them.
    fn place(&mut self, scene: &dyn EffectScene) {
        for c in &mut self.cues {
            if c.follow
                && let Some(anchor) = c.entity.and_then(|e| scene.anchor(e))
            {
                c.view.root = anchor + c.offset + Vec3::Y * ROOT_LIFT;
            }
            // A layer's ends stay on its caster and target as they move.
            if let Some(a) = c.ends.0.and_then(|e| scene.anchor(e)) {
                c.view.origin = a;
            }
            if let Some(a) = c.ends.1.and_then(|e| scene.anchor(e)) {
                c.view.destination = a;
            }
            c.view.team = c.caster.or(c.entity).and_then(|e| scene.team(e));
            // A weapon missile carrying the cast leads (old `deliveryPose`).
            if c.travels
                && let Some(cast) = c.cast
                && let Some((position, direction)) = scene.missile_pose(cast)
            {
                c.view.flight = Some(Flight {
                    position,
                    direction,
                });
            }
        }
    }
}
