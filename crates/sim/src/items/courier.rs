//! Couriers (D214): a unit with an inventory sent on a round by an ability's `courier`
//! operation fetches its owner's stash at the nearest shop with one (the stash empties into
//! it there, `stash::collect`), carries what it holds to its owner's hero and hands over
//! whatever the hero has room for, then walks home.

use super::{effects, equipment};
use crate::{
    abilities::{Ctx, actor},
    entity::{Entity, EntityId, Milli},
    orders::{CourierStage, Order, discard_navigation},
    spatial::Spot,
    state::State,
};
use canopy_content::abilities::CourierTask;

/// How near (cells, between bodies) a courier comes to hand items over.
const HANDOVER: f64 = 2.5;
/// Ticks between re-routes toward a hero who keeps moving.
const REROUTE: u32 = 20;

/// Starts a courier's round; 1 when its order was given.
pub fn start(state: &mut State, courier: EntityId, task: CourierTask) -> i64 {
    let Some(u) = state
        .entities
        .get_mut(courier)
        .and_then(|e| e.unit.as_mut())
    else {
        return 0;
    };
    let stage = match task {
        CourierTask::Deliver => CourierStage::Fetch,
        CourierTask::Home => CourierStage::Home,
    };
    discard_navigation(u);
    u.order = Some(Order::Courier { stage });
    u.order_queue.clear();
    1
}

fn stage_of(e: &Entity) -> Option<CourierStage> {
    match e.unit.as_ref()?.order.as_ref()? {
        Order::Courier { stage } => Some(*stage),
        _ => None,
    }
}

fn set_stage(state: &mut State, id: EntityId, stage: Option<CourierStage>) {
    if let Some(u) = state.entities.get_mut(id).and_then(|e| e.unit.as_mut()) {
        discard_navigation(u);
        u.order = stage.map(|stage| Order::Courier { stage });
        u.retry_at = 0;
    }
}

/// The nearest shop with a stash, and whether `e` stands within its range.
fn home(ctx: &Ctx, state: &State, e: &Entity) -> Option<(EntityId, bool)> {
    let catalog = ctx.catalog();
    let radius = catalog
        .get(e.definition)
        .dimensions
        .as_ref()
        .map_or(0.0, |d| d.radius);
    state
        .entities
        .iter()
        .filter(|s| s.shop.is_some() && super::stash::slots(catalog, s).is_some())
        .map(|s| {
            let d2 = crate::neutrals::footprint_distance2(catalog, s, e.position);
            let range = catalog
                .get(s.definition)
                .shop
                .as_ref()
                .map_or(0.0, |x| x.range)
                + radius;
            (d2, s.id, d2 <= range * range)
        })
        .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)))
        .map(|(_, id, near)| (id, near))
}

/// The hero `e` carries for: its owner's nearest living hero with an inventory.
fn hero_of(ctx: &Ctx, state: &State, e: &Entity) -> Option<EntityId> {
    let catalog = ctx.catalog();
    state
        .entities
        .iter()
        .filter(|h| {
            h.owner == e.owner
                && h.id != e.id
                && h.progression.is_some()
                && actor::alive(h)
                && h.unit.is_some()
                && crate::spatial::present(h)
                && actor::illusion(h).is_none()
                && catalog.get(h.definition).behaviors.inventory.is_some()
        })
        .min_by_key(|h| (actor::distance2(h.position, e.position), h.id))
        .map(|h| h.id)
}

fn carries(e: &Entity) -> bool {
    e.equipment
        .as_ref()
        .is_some_and(|q| q.slots.iter().any(Option::is_some))
}

fn has_room(e: &Entity) -> bool {
    e.equipment.as_ref().is_none_or(|q| q.slots.contains(&None))
}

fn within(ctx: &Ctx, a: &Entity, b: &Entity, reach: f64) -> bool {
    let r = reach + ctx.spatial.body_of(a).radius + ctx.spatial.body_of(b).radius;
    actor::within(a.position, b.position, (r * 1000.0) as i64)
}

/// Walks a courier toward `at` (re-routing now and then for a moving goal).
fn walk(ctx: &mut Ctx, state: &mut State, id: EntityId, at: Milli, deck: Option<String>) {
    let tick = state.tick;
    let e = state.entities.get(id).expect("courier");
    let u = e.unit.as_ref().expect("unit");
    if !u.route.is_empty() && u.retry_at > tick {
        return;
    }
    if u.retry_at > tick {
        return;
    }
    let deck = deck.as_deref().and_then(|s| ctx.spatial.deck_id(s));
    let spot = Spot::new(
        crate::abilities::cell_round(at.x),
        crate::abilities::cell_round(at.y),
        deck,
    );
    let goal = ctx.spatial.nearest(spot, 6, Some(id), None, None, None);
    if let Some(goal) = goal {
        let e = state.entities.get_mut(id).expect("courier");
        ctx.spatial.route(e, goal, false);
    }
    if let Some(u) = state.entities.get_mut(id).and_then(|e| e.unit.as_mut()) {
        u.retry_at = tick + REROUTE;
    }
}

fn couriers(state: &State) -> Vec<EntityId> {
    let tick = state.tick;
    state
        .entities
        .iter()
        .filter(|e| actor::alive(e) && e.ready_tick <= tick && stage_of(e).is_some())
        .map(|e| e.id)
        .collect()
}

/// Moves couriers along their rounds (step 5).
pub fn plan(ctx: &mut Ctx, state: &mut State) {
    let _span = tracing::trace_span!("couriers").entered();
    for id in couriers(state) {
        let e = state.entities.get(id).expect("courier");
        if crate::abilities::statuses::stunned(ctx.catalog(), e) {
            continue;
        }
        let stage = stage_of(e).expect("courier");
        match stage {
            CourierStage::Fetch => {
                let waiting = state.stashes.get(&e.owner).is_some_and(|s| !s.is_empty());
                match home(ctx, state, e) {
                    Some((_, true)) | None => set_stage(state, id, Some(CourierStage::Carry)),
                    Some(_) if !waiting || !has_room(e) => {
                        set_stage(state, id, Some(CourierStage::Carry))
                    }
                    Some((shop, false)) => {
                        let s = state.entities.get(shop).expect("shop");
                        let (at, deck) = (s.position, s.surface.clone());
                        walk(ctx, state, id, at, deck);
                    }
                }
            }
            CourierStage::Carry => {
                let target = hero_of(ctx, state, e);
                match target {
                    Some(h) if carries(e) => {
                        let hero = state.entities.get(h).expect("hero");
                        if !within(ctx, e, hero, HANDOVER) {
                            let (at, deck) = (hero.position, hero.surface.clone());
                            walk(ctx, state, id, at, deck);
                        }
                    }
                    _ => set_stage(state, id, Some(CourierStage::Home)),
                }
            }
            CourierStage::Home => match home(ctx, state, e) {
                Some((_, true)) | None => set_stage(state, id, None),
                Some((shop, false)) => {
                    let s = state.entities.get(shop).expect("shop");
                    let (at, deck) = (s.position, s.surface.clone());
                    walk(ctx, state, id, at, deck);
                }
            },
        }
    }
}

/// Hands items over where a courier reached its hero (step 9): everything the hero has
/// room for, then home.
pub fn advance(ctx: &mut Ctx, state: &mut State) {
    let catalog = ctx.catalog();
    for id in couriers(state) {
        let e = state.entities.get(id).expect("courier");
        if stage_of(e) != Some(CourierStage::Carry) {
            continue;
        }
        let Some(h) = hero_of(ctx, state, e) else {
            continue;
        };
        let hero = state.entities.get(h).expect("hero");
        if !within(ctx, e, hero, HANDOVER) {
            continue;
        }
        let held: Vec<(usize, crate::catalog::Def, Option<super::ItemRuntime>)> = e
            .equipment
            .as_ref()
            .map(|q| {
                q.slots
                    .iter()
                    .enumerate()
                    .filter_map(|(i, s)| Some((i, (*s)?, q.runtime.get(i).cloned().flatten())))
                    .collect()
            })
            .unwrap_or_default();
        for (slot, item, runtime) in held {
            let hero = state.entities.get_mut(h).expect("hero");
            let charges = runtime.as_ref().and_then(|r| r.charges);
            let given = if effects::stack_into(catalog, hero, item, charges) {
                true
            } else {
                let q = equipment(hero);
                match q.slots.iter().position(Option::is_none) {
                    Some(free) => {
                        q.slots[free] = Some(item);
                        if q.runtime.len() != q.slots.len() {
                            q.runtime.resize(q.slots.len(), None);
                        }
                        q.runtime[free] = runtime;
                        true
                    }
                    None => false,
                }
            };
            if given {
                effects::consume(state, id, slot);
            }
        }
        set_stage(state, id, Some(CourierStage::Home));
    }
}
