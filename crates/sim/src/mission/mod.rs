//! A map's Lua script and its API (docs/scripting.md, D202): campaign missions and maps of
//! their own alike.
//!
//! The script runs every [`RUN_EVERY`] ticks (`MatchStart` heard in the first), each run
//! in a fresh sandbox. A run is a transaction: API calls change a draft of the mission
//! state and queue [`MissionEffect`]s; only when the whole run succeeds is the draft
//! committed and the effects applied. The first failure stops the script for good. A
//! cinematic line of dialogue pauses the game while the lockstep clock keeps running.
//!
//! Here also: what the rest of the simulation tells the script (the `record_*` hooks,
//! player commands to it), and what the world asks of it (paused, held, asleep).

mod api;
pub mod audience;
#[cfg(feature = "check")]
pub mod check;
pub mod cinema;
mod effect;
pub mod log;
pub mod names;
pub mod sandbox;
mod script;
pub mod spec;
pub mod state;
pub mod systems;
pub mod ui;
pub mod unit;
pub mod view;

pub use api::{CALL_LIMIT, MAX_DAMAGE};
pub use audience::Audience;
pub use effect::{MissionEffect, StockChange};
pub use script::Script;
pub use state::MissionState;
pub use systems::{Current, Systems};

use crate::{
    catalog::Catalog,
    entity::Entity,
    state::{FactKind, State},
};
use spec::Event;
use std::collections::BTreeMap;
use std::sync::{Arc, LazyLock};

/// Every function of the script API (D202), qualified `Namespace.Function`.
static FUNCTIONS: LazyLock<Vec<&'static str>> = LazyLock::new(spec::names);

/// The script API's shape: its functions and `Enum` tables.
pub fn shape() -> sandbox::Shape<'static> {
    sandbox::Shape {
        functions: &FUNCTIONS,
        enums: spec::ENUMS,
        events: spec::EVENTS,
    }
}

/// Simulation ticks per second (docs/decisions.md D3).
pub const TICKS_PER_SECOND: u32 = 40;
/// The script runs on game ticks divisible by this.
pub const RUN_EVERY: u32 = 4;

/// A match's mission: the compiled script, the effects of its latest run (for tests and
/// debugging) and its log ([`log`]); none of it saved.
#[derive(Debug)]
pub struct Runtime {
    pub script: Arc<Script>,
    effects: Vec<MissionEffect>,
    log: log::Log,
}

impl Runtime {
    pub fn new(script: Arc<Script>) -> Self {
        Self {
            script,
            effects: Vec::new(),
            log: log::Log::default(),
        }
    }

    /// Effects applied by the most recent successful run.
    pub fn effects(&self) -> &[MissionEffect] {
        &self.effects
    }

    /// What the script logged and was warned about since the last take.
    pub fn take_log(&mut self) -> Vec<log::Line> {
        self.log.take()
    }

    /// Turns scripted units, then runs the script when due. True when the run put a unit
    /// somewhere at once (a skipped scene), so the spatial model's bodies need syncing.
    pub fn tick(&mut self, state: &mut State, catalog: &Catalog) -> bool {
        self.run(state, catalog, None) && self.placed()
    }

    /// Step 10 of the tick: [`Runtime::tick`], then what the run left for the world's
    /// context (statuses, kills, removals, doodads' ground). The world follows the
    /// aftermath with its own models.
    pub fn step(&mut self, ctx: &mut crate::abilities::Ctx, state: &mut State) -> Aftermath {
        if !self.run(state, ctx.catalog(), Some(ctx)) {
            return Aftermath::default();
        }
        effect::settle(&self.effects, ctx, state);
        Aftermath {
            placed: self.placed(),
            realigned: self
                .effects
                .iter()
                .any(|e| matches!(e, MissionEffect::Alliance { .. })),
        }
    }

    /// Whether the script ran and succeeded this tick, keeping the run's effects. With the
    /// abilities' context the run sees as players see and can weigh casts.
    fn run(
        &mut self,
        state: &mut State,
        catalog: &Catalog,
        spells: Option<&crate::abilities::Ctx>,
    ) -> bool {
        match tick(
            state,
            catalog,
            &self.script,
            &systems::Live { catalog, spells },
            &mut self.log,
        ) {
            Some(effects) => {
                self.effects = effects;
                true
            }
            None => false,
        }
    }

    /// Whether the latest run put units somewhere at once.
    fn placed(&self) -> bool {
        self.effects.iter().any(|e| {
            matches!(
                e,
                MissionEffect::Place { .. }
                    | MissionEffect::Create { .. }
                    | MissionEffect::Revive { .. }
            )
        })
    }
}

/// What a run changed that the world's own models follow.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Aftermath {
    /// Units were put somewhere at once: the spatial model's bodies follow.
    pub placed: bool,
    /// Alliances changed: every copy of the teams follows.
    pub realigned: bool,
}

/// The lockstep clock: game ticks plus ticks paused for cinematic dialogue.
pub fn clock(state: &State) -> u32 {
    state.tick + state.mission.as_ref().map_or(0, |m| m.paused_ticks)
}

/// Step 2 of the tick: while a cinematic line plays, the game stands still. Returns true
/// when this tick is such a pause; the line's remaining time runs down.
pub fn pause(state: &mut State) -> bool {
    if state.outcome.is_some() {
        return false;
    }
    let tick = state.tick;
    let Some(mission) = state.mission.as_mut() else {
        return false;
    };
    let mut paused = false;
    for line in mission
        .dialogue
        .iter_mut()
        .filter(|d| d.cinematic && d.remaining > 0)
    {
        line.remaining -= 1;
        if line.remaining == 0 {
            line.until = tick;
        }
        paused = true;
    }
    if paused {
        mission.paused_ticks += 1;
    }
    paused
}

/// Why player commands are refused right now: cinematic mode, or a cinematic line.
pub fn blocks_commands(state: &State) -> Option<&'static str> {
    let mission = state.mission.as_ref()?;
    if mission.cinema.on && mission.error.is_none() {
        return Some("A cinematic is playing");
    }
    let cinematic = mission.dialogue.iter().any(|d| d.remaining > 0);
    cinematic.then_some("Cinematic dialogue is playing")
}

/// Whether cinematic mode holds the battle this tick: units the script does not direct
/// stand still and fight nothing, and the computer players wait (docs/campaign.md
/// "Cinematic mode holds the battle").
pub fn holding(state: &State) -> bool {
    state
        .mission
        .as_ref()
        .is_some_and(|m| m.cinema.on && m.error.is_none() && state.outcome.is_none())
}

/// Whether cinematic mode holds entity `e` still: it is not among the units the script
/// directs. Held units keep their orders and resume them when the mode ends.
pub fn held(state: &State, e: &Entity) -> bool {
    holding(state)
        && state
            .mission
            .as_ref()
            .is_some_and(|m| m.cinema.holds(e.placement.as_deref()))
}

/// Whether `e` sleeps (`Unit.SetAsleep`) with nothing to do and its health whole: it
/// picks no fight of its own (a sleeping easter egg stays in its flower when enemies pass)
/// until an order, the script's or its player's, wakes it; hurt, it fights back (Warcraft
/// III's sleeping creeps).
pub fn asleep(catalog: &crate::catalog::Catalog, state: &State, e: &Entity) -> bool {
    let Some(m) = state.mission.as_ref().filter(|m| !m.asleep.is_empty()) else {
        return false;
    };
    e.unit.as_ref().is_some_and(|u| u.order.is_none())
        && e.hp
            .is_some_and(|hp| hp >= crate::stats::max_hp(catalog, e))
        && m.asleep.contains(&script_name(e))
}

/// A player asks to skip the scene in play (Escape): the next tick plays the rest of it at
/// once. A player outside the scene's audience asking, or nothing skippable playing,
/// changes nothing.
pub fn skip(state: &mut State, owner: canopy_content::placement::Owner) {
    if state.outcome.is_some() {
        return;
    }
    let Some(mission) = state.mission.as_mut().filter(|m| m.error.is_none()) else {
        return;
    };
    let player = audience::viewer(Some(owner));
    if let Some(play) = mission
        .cinema
        .scene
        .as_mut()
        .filter(|s| s.skippable && player.is_some() && s.audience.reaches(player))
    {
        play.skipping = true;
    }
}

/// A player clicked entity `actor` to select it: `UnitClicked`, when the script listens.
/// Ignored during cinematics.
pub fn clicked(state: &mut State, owner: canopy_content::placement::Owner, actor: u32) {
    if state.outcome.is_some()
        || blocks_commands(state).is_some()
        || !listens(state, Event::UnitClicked)
    {
        return;
    }
    let Some(unit) = state
        .entities
        .get(crate::entity::EntityId(actor))
        .filter(|e| alive(e))
        .map(script_name)
    else {
        return;
    };
    if let Some(mission) = state.mission.as_mut() {
        push_event(
            mission,
            state::MapEvent::Clicked {
                unit,
                player: owner,
            },
        );
    }
}

/// Advances the mission by one game tick, writing what the run logged to `log`. Returns
/// the applied effects when the script ran successfully.
pub fn tick(
    state: &mut State,
    catalog: &Catalog,
    script: &Script,
    systems: &dyn Systems,
    log: &mut log::Log,
) -> Option<Vec<MissionEffect>> {
    let mission = state.mission.as_ref()?;
    // A decided match runs the script once more, when it listens for `MatchEnded`.
    let ending = state.outcome.is_some();
    if mission.error.is_some() || (ending && mission.ended) {
        return None;
    }
    if !ending {
        advance_facing(state, catalog, systems);
    }
    let mission = state.mission.as_ref()?;
    let due = ending || !mission.started || state.tick.is_multiple_of(RUN_EVERY);
    if due {
        advance_routes(state, systems);
    }
    // A map without a script (only players or regions, D198) runs nothing.
    if script.mission.script.is_empty() {
        if let Some(m) = state.mission.as_mut() {
            m.events.clear();
        }
        return None;
    }
    let mission = state.mission.as_ref()?;
    // A skip plays out at once rather than at the next run.
    let skipping = mission.cinema.scene.as_ref().is_some_and(|s| s.skipping);
    if !due && !skipping {
        return None;
    }
    // A skip between runs plays the scene alone: the events wait for the next run.
    let mut api = api::Api::new(state, catalog, script, systems, mission.clone(), due);
    let ran = script
        .program(&catalog.content.scripts)
        .and_then(|program| sandbox::run(program, &shape(), &mut api));
    log.write(state.tick, api.take_notes());
    let result = ran.and_then(|ran| {
        if ran.scene == Some(true) {
            api.scene_ended();
        }
        api.tidy_cinema();
        api.finish()
    });
    match result {
        Ok((mut draft, effects)) => {
            draft.cinema.cast(&effects);
            // What the effects make is heard as made by a started script.
            let (noted, verdicts) = match state.mission.as_mut() {
                Some(m) => {
                    m.started = true;
                    m.listening.clone_from(&draft.listening);
                    (m.events.len(), m.verdicts.len())
                }
                None => (0, 0),
            };
            for effect in &effects {
                effect::apply(effect, state, catalog, script, systems);
            }
            // What the effects noted and decided carries over to the draft that replaces
            // the state's.
            if let Some(m) = state.mission.as_mut() {
                for event in m.events.drain(noted.min(m.events.len())..) {
                    push_event(&mut draft, event);
                }
                draft
                    .verdicts
                    .extend(m.verdicts.drain(verdicts.min(m.verdicts.len())..));
            }
            draft.ended |= ending;
            state.mission = Some(draft);
            Some(effects)
        }
        Err(message) => {
            let mission = state.mission.as_mut()?;
            mission.ended |= ending;
            mission.facing.clear();
            // The player gets the game back.
            mission.cinema = cinema::Cinema::default();
            mission.error = Some(message.clone());
            // Every person playing is told.
            for &player in script.humans() {
                state.fact(
                    canopy_content::placement::Owner::Player(player),
                    FactKind::Error,
                    format!("Mission script stopped: {message}"),
                );
            }
            None
        }
    }
}

/// Applies effects outside a script run, as a successful run applies its own: tools stage
/// a scene's cast this way (a spawn counts as the script's, so the script cannot spawn
/// that placement again).
pub fn apply_effects(
    state: &mut State,
    catalog: &Catalog,
    script: &Script,
    effects: &[MissionEffect],
) {
    for effect in effects {
        if let MissionEffect::Spawn { placement, .. } = effect {
            let Some(mission) = state.mission.as_mut() else {
                return;
            };
            if mission.spawned.contains(placement) {
                continue;
            }
            mission.spawned.push(placement.clone());
        }
        effect::apply(
            effect,
            state,
            catalog,
            script,
            &systems::Live {
                catalog,
                spells: None,
            },
        );
    }
}

/// Walks units along their routes (`Unit.IssueRoute`, D198): one inside its next region heads for the
/// one after; one that stopped short (its fight over, its way blocked) is sent on again; a
/// route ends at its last region, or when its unit is gone.
fn advance_routes(state: &mut State, systems: &dyn Systems) {
    use crate::entity::Milli;
    let Some(mission) = state.mission.as_mut() else {
        return;
    };
    if mission.routes.is_empty() {
        return;
    }
    let mut routes = std::mem::take(&mut mission.routes);
    let mut orders = Vec::new();
    routes.retain_mut(|route| {
        let entity = match route.entity {
            Some(id) => state.entities.get(id),
            None => entity_by_placement(state, &route.unit),
        };
        let Some(e) = entity.filter(|e| e.unit.is_some() && alive(e)) else {
            // Not there yet (created by the run that set the route, it appears from the
            // next tick), or gone.
            return route.entity.is_none() && state.tick <= route.since + RUN_EVERY * 2;
        };
        route.entity = Some(e.id);
        let head = route.points[0];
        let (dx, dy) = (
            f64::from(e.position.x - head.at.x) / f64::from(Milli::CELL),
            f64::from(e.position.y - head.at.y) / f64::from(Milli::CELL),
        );
        if dx * dx + dy * dy <= head.radius * head.radius {
            route.points.remove(0);
            let Some(next) = route.points.first() else {
                return false;
            };
            orders.push((e.id, next.at));
        } else if !systems.has_order(e) {
            orders.push((e.id, head.at));
        }
        true
    });
    if let Some(mission) = state.mission.as_mut() {
        mission.routes = routes;
    }
    for (id, at) in orders {
        let order = crate::orders::Order::Move {
            destination: crate::entity::Place::new(at.x / Milli::CELL, at.y / Milli::CELL),
            attack_move: true,
        };
        crate::orders::issue(state, id, order, false);
    }
}

/// Turns units toward their scripted facing; a unit leaves the list once it faces its
/// target, dies, or receives an order.
fn advance_facing(state: &mut State, catalog: &Catalog, systems: &dyn Systems) {
    let Some(mission) = state.mission.as_mut() else {
        return;
    };
    let mut facing = std::mem::take(&mut mission.facing);
    facing.retain(|target| {
        let Some(entity) = entity_by_placement_mut(state, &target.placement) else {
            return false;
        };
        if entity.unit.is_none() || !alive(entity) || systems.has_order(entity) {
            return false;
        }
        let rate = catalog
            .get(entity.definition)
            .behaviors
            .movement
            .as_ref()
            .map_or(systems::DEFAULT_TURN_RATE, |m| m.turn_rate);
        !systems::turn_toward(entity, target.target, rate)
    });
    if let Some(mission) = state.mission.as_mut() {
        mission.facing = facing;
    }
}

/// A unit given an order leaves the pose a mission scene held it in (`Unit.PlayAnimation`)
/// and wakes (`Unit.SetAsleep`): it walks or fights from here, as Warcraft III's units do.
pub fn released(state: &mut State, id: crate::entity::EntityId) {
    let held = state
        .mission
        .as_ref()
        .is_some_and(|m| !m.cinema.animations.is_empty() || !m.asleep.is_empty());
    let Some(name) = state.entities.get(id).filter(|_| held).map(script_name) else {
        return;
    };
    if let Some(mission) = state.mission.as_mut() {
        mission.cinema.animations.retain(|a| a.placement != name);
        mission.asleep.retain(|a| *a != name);
    }
}

fn alive(entity: &Entity) -> bool {
    entity.hp.is_none_or(|hp| hp > 0)
}

/// `#<n>` names entity `n` itself (D198): what a script calls an entity without a placement.
fn entity_number(name: &str) -> Option<crate::entity::EntityId> {
    name.strip_prefix('#')?
        .parse::<u32>()
        .ok()
        .map(crate::entity::EntityId)
}

/// Notes an event for the script's next run, when a handler listens for it and there is
/// room.
pub(crate) fn push_event(mission: &mut MissionState, event: state::MapEvent) {
    // The match's end is heard even past a full queue.
    let room = mission.events.len() < state::MAX_EVENTS || event.kind() == Event::MatchEnded;
    let name = event.kind().name();
    if mission.listening.iter().any(|l| l == name) && room {
        mission.events.push(event);
    }
}

/// Notes a unit or building that came into the match (`UnitCreated`), once the script has
/// started.
pub fn record_created(state: &mut State, catalog: &Catalog, id: crate::entity::EntityId) {
    let Some(m) = state.mission.as_ref() else {
        return;
    };
    if !m.started || !m.listening.iter().any(|l| l == Event::UnitCreated.name()) {
        return;
    }
    let Some(e) = state.entities.get(id) else {
        return;
    };
    if !matches!(
        catalog.kind(e.definition),
        canopy_content::game::Kind::Unit | canopy_content::game::Kind::Building
    ) {
        return;
    }
    let event = state::MapEvent::Created {
        unit: script_name(e),
        owner: e.owner,
        definition: catalog.id(e.definition).clone(),
    };
    if let Some(m) = state.mission.as_mut() {
        push_event(m, event);
    }
}

/// Notes a death for the script's `UnitDied` (D198), on maps with a script.
pub fn record_death(
    state: &mut State,
    catalog: &Catalog,
    id: crate::entity::EntityId,
    killer: Option<canopy_content::placement::Owner>,
    killer_unit: Option<crate::entity::EntityId>,
) {
    if state.mission.is_none() {
        return;
    }
    let Some(e) = state.entities.get(id) else {
        return;
    };
    // An image only vanishes: scripts never see it fall (D212).
    if crate::abilities::actor::illusion(e).is_some() {
        return;
    }
    let cell = f64::from(crate::entity::Milli::CELL);
    let event = state::MapEvent::Death {
        unit: script_name(e),
        owner: e.owner,
        definition: catalog.id(e.definition).clone(),
        killer,
        killer_unit: killer_unit
            .and_then(|k| state.entities.get(k))
            .map(script_name),
        x: f64::from(e.position.x) / cell,
        y: f64::from(e.position.y) / cell,
    };
    if let Some(m) = state.mission.as_mut() {
        push_event(m, event);
    }
}

/// Notes damage a unit took (`UnitDamaged`), when the script listens: the amount dealt and
/// who dealt it.
pub fn record_damage(
    state: &mut State,
    catalog: &Catalog,
    source: Option<crate::entity::EntityId>,
    target: crate::entity::EntityId,
    amount: u32,
    attack: bool,
) {
    if amount == 0 || !listens(state, Event::UnitDamaged) {
        return;
    }
    let Some(e) = state.entities.get(target) else {
        return;
    };
    let source = source.and_then(|s| state.entities.get(s));
    let event = state::MapEvent::Damaged {
        unit: script_name(e),
        owner: e.owner,
        definition: catalog.id(e.definition).clone(),
        amount,
        source: source.map(script_name),
        source_owner: source.map(|s| s.owner),
        attack,
    };
    if let Some(m) = state.mission.as_mut() {
        push_event(m, event);
    }
}

/// Notes an ability a unit released (`AbilityCast`), at its target or point.
pub fn record_cast(
    state: &mut State,
    caster: crate::entity::EntityId,
    ability: &canopy_content::Id,
    target: Option<crate::entity::EntityId>,
    point: Option<crate::entity::Milli>,
    item: Option<canopy_content::Id>,
) {
    if !listens(state, Event::AbilityCast) {
        return;
    }
    let Some(e) = state.entities.get(caster) else {
        return;
    };
    let target = target.and_then(|t| state.entities.get(t));
    let at = target.map(|t| t.position).or(point).unwrap_or(e.position);
    let cell = f64::from(crate::entity::Milli::CELL);
    let event = state::MapEvent::Cast {
        unit: script_name(e),
        owner: e.owner,
        ability: ability.clone(),
        target: target.map(script_name),
        x: f64::from(at.x) / cell,
        y: f64::from(at.y) / cell,
        item,
    };
    if let Some(m) = state.mission.as_mut() {
        push_event(m, event);
    }
}

/// Notes a finished research (`ResearchCompleted`).
pub fn record_research(
    state: &mut State,
    owner: canopy_content::placement::Owner,
    research: &canopy_content::Id,
    building: crate::entity::EntityId,
) {
    if !listens(state, Event::ResearchCompleted) {
        return;
    }
    let Some(b) = state.entities.get(building) else {
        return;
    };
    let event = state::MapEvent::Researched {
        player: owner,
        research: research.clone(),
        building: script_name(b),
    };
    if let Some(m) = state.mission.as_mut() {
        push_event(m, event);
    }
}

/// Notes a unit a building trained (`UnitTrained`).
pub fn record_trained(
    state: &mut State,
    catalog: &Catalog,
    unit: crate::entity::EntityId,
    building: crate::entity::EntityId,
) {
    if !listens(state, Event::UnitTrained) {
        return;
    }
    let (Some(u), Some(b)) = (state.entities.get(unit), state.entities.get(building)) else {
        return;
    };
    let event = state::MapEvent::Trained {
        unit: script_name(u),
        owner: u.owner,
        definition: catalog.id(u.definition).clone(),
        building: script_name(b),
    };
    if let Some(m) = state.mission.as_mut() {
        push_event(m, event);
    }
}

/// Notes a building whose construction finished (`ConstructionFinished`).
pub fn record_constructed(state: &mut State, catalog: &Catalog, id: crate::entity::EntityId) {
    if !listens(state, Event::ConstructionFinished) {
        return;
    }
    let Some(e) = state.entities.get(id) else {
        return;
    };
    let event = state::MapEvent::Constructed {
        unit: script_name(e),
        owner: e.owner,
        definition: catalog.id(e.definition).clone(),
    };
    if let Some(m) = state.mission.as_mut() {
        push_event(m, event);
    }
}

/// Notes a hero's new level for the script (`HeroLeveled`).
pub fn record_level(
    state: &mut State,
    _catalog: &Catalog,
    id: crate::entity::EntityId,
    level: u32,
) {
    let Some(e) = state.entities.get(id) else {
        return;
    };
    let event = state::MapEvent::Leveled {
        unit: script_name(e),
        owner: e.owner,
        level,
    };
    if let Some(m) = state.mission.as_mut() {
        push_event(m, event);
    }
}

/// Notes an item a hero picked up for the script (`ItemPickedUp`).
pub fn record_pickup(
    state: &mut State,
    catalog: &Catalog,
    hero: crate::entity::EntityId,
    item: crate::catalog::Def,
) {
    let Some(e) = state.entities.get(hero) else {
        return;
    };
    let event = state::MapEvent::PickedUp {
        unit: script_name(e),
        owner: e.owner,
        item: catalog.id(item).clone(),
    };
    if let Some(m) = state.mission.as_mut() {
        push_event(m, event);
    }
}

/// Notes the players out of the match the script has not heard of (`PlayerDefeated`).
pub fn record_defeats(state: &mut State, out: &[canopy_content::placement::Owner]) {
    let Some(m) = state.mission.as_mut() else {
        return;
    };
    for &player in out {
        if !m.defeated.contains(&player) {
            m.defeated.push(player);
            push_event(m, state::MapEvent::Defeated { player });
        }
    }
}

/// The match was decided: `MatchEnded` for a script that listens, heard in one last run;
/// a script that does not is done. `winners`: the winner and its allies.
pub fn match_ended(state: &mut State, winners: Vec<canopy_content::placement::Owner>) {
    let Some(m) = state.mission.as_mut() else {
        return;
    };
    if m.ended || m.error.is_some() {
        return;
    }
    if m.listening.iter().any(|l| l == Event::MatchEnded.name()) {
        push_event(m, state::MapEvent::Ended { winners });
    } else {
        m.ended = true;
    }
}

/// Hands the script player `player`'s persistent store (D203), read by the game from the
/// player's file, before the match's first tick: what the match leaves in it is the
/// player's to keep. Values a store may not hold (handles, oversized text, keys past the
/// limit) are left out; returns how many.
pub fn load_persistent(
    state: &mut State,
    player: u8,
    entries: BTreeMap<String, sandbox::Scalar>,
) -> usize {
    let Some(m) = state.mission.as_mut() else {
        return entries.len();
    };
    let total = entries.len();
    let kept: BTreeMap<_, _> = entries
        .into_iter()
        .filter(|(k, v)| k.len() <= 120 && api::persistent_valid(v))
        .take(state::MAX_PERSISTENT)
        .collect();
    let dropped = total - kept.len();
    m.persistent.insert(
        player,
        state::PlayerStore {
            loaded: true,
            entries: kept,
        },
    );
    dropped
}

/// Player `player`'s persistent store as the match leaves it, when the game loaded it.
pub fn persistent(state: &State, player: u8) -> Option<&BTreeMap<String, sandbox::Scalar>> {
    let store = state.mission.as_ref()?.persistent.get(&player)?;
    store.loaded.then_some(&store.entries)
}

/// A player pressed a node of the map's interface (`UIAction`): heard once until the
/// script's next run, however often it was pressed.
pub fn interface_action(
    state: &mut State,
    owner: canopy_content::placement::Owner,
    node: &str,
    action: &str,
    index: Option<u32>,
) -> Result<(), String> {
    if node.is_empty() || node.len() > ui::MAX_PATH || action.len() > 64 {
        return Err("message.invalid-request".into());
    }
    let Some(m) = state.mission.as_mut() else {
        return Ok(());
    };
    let event = state::MapEvent::Interface {
        player: owner,
        node: node.to_string(),
        action: action.to_string(),
        index,
    };
    if !m.events.contains(&event) {
        push_event(m, event);
    }
    Ok(())
}

/// Longest chat line a script hears.
pub const MAX_SAID: usize = 200;

/// A player typed a chat line (`ChatMessage`, D204).
pub fn said(
    state: &mut State,
    owner: canopy_content::placement::Owner,
    text: &str,
) -> Result<(), String> {
    if text.is_empty() || text.chars().count() > MAX_SAID {
        return Err("message.invalid-request".into());
    }
    if let Some(m) = state.mission.as_mut() {
        push_event(
            m,
            state::MapEvent::Said {
                player: owner,
                text: text.to_string(),
            },
        );
    }
    Ok(())
}

/// Whether the script listens for an event.
pub fn listens(state: &State, event: Event) -> bool {
    state
        .mission
        .as_ref()
        .is_some_and(|m| m.listening.iter().any(|l| l == event.name()))
}

/// Notes a sale for the script's `ItemSold` (D198): `ware` is the hire's name, or the item's
/// definition.
pub fn record_sale(
    state: &mut State,
    _catalog: &Catalog,
    ware: &str,
    buyer: crate::entity::EntityId,
    shop: crate::entity::EntityId,
    owner: canopy_content::placement::Owner,
) {
    if state.mission.is_none() {
        return;
    }
    let name = |id| state.entities.get(id).map(script_name).unwrap_or_default();
    let event = state::MapEvent::Sold {
        ware: ware.to_string(),
        buyer: name(buyer),
        shop: name(shop),
        player: owner,
    };
    if let Some(m) = state.mission.as_mut() {
        push_event(m, event);
    }
}

/// The prefix of the names of what a script creates (`created.<n>`, D198).
pub const CREATED: &str = "created.";

/// The entity a script names (a placement or `#<n>`).
pub fn entity_named(state: &State, name: &str) -> Option<crate::entity::EntityId> {
    entity_by_placement(state, name).map(|e| e.id)
}

/// The script's name for an entity: its placement, else `#<n>`.
pub fn script_name(entity: &Entity) -> String {
    // A unit the engine made itself may carry an empty placement id: it goes by its number.
    entity
        .placement
        .clone()
        .filter(|p| !p.is_empty())
        .unwrap_or_else(|| format!("#{}", entity.id.0))
}

fn entity_by_placement<'a>(state: &'a State, placement: &str) -> Option<&'a Entity> {
    if let Some(id) = entity_number(placement) {
        return state.entities.get(id);
    }
    state
        .entities
        .iter()
        .find(|e| e.placement.as_deref() == Some(placement))
}

fn entity_by_placement_mut<'a>(state: &'a mut State, placement: &str) -> Option<&'a mut Entity> {
    if let Some(id) = entity_number(placement) {
        return state.entities.get_mut(id);
    }
    state
        .entities
        .iter_mut()
        .find(|e| e.placement.as_deref() == Some(placement))
}
