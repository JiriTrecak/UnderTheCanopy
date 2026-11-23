//! Hero inventories (old `inventory.ts`, the item branches of `Game.command`): pickup
//! orders walk to an item and take it into a free slot, drop puts a slot's item on the
//! ground with its charges, use runs its effect, and units other than heroes drop what they
//! carry when they die.

use super::{effects, equipment};
use crate::{
    abilities::{Ctx, actor},
    action::Action,
    catalog::Def,
    entity::Place,
    entity::{Entity, EntityId, Milli},
    orders::{Handover, Order, discard_navigation},
    spatial::Spot,
    state::{FactKind, State},
    stats::Stats,
};
use canopy_content::{
    items::ItemEffect,
    placement::{InitialState, Owner, Placement, Point},
};

/// Whether `action` is an item command.
pub fn handles(action: &Action) -> bool {
    matches!(
        action,
        Action::Pickup { .. } | Action::DropItem { .. } | Action::UseItem { .. }
    )
}

/// Why `hero` cannot pick `target` up (old `pickupError`).
pub fn pickup_error(
    ctx: &Ctx,
    state: &State,
    hero: EntityId,
    target: EntityId,
) -> Option<&'static str> {
    let catalog = ctx.catalog();
    let h = state.entities.get(hero)?;
    let slots = h
        .equipment
        .as_ref()
        .map(|q| &q.slots)
        .filter(|s| !s.is_empty());
    let Some(slots) = slots.filter(|_| catalog.get(h.definition).behaviors.inventory.is_some())
    else {
        return Some("message.this-unit-has-no-inventory");
    };
    let t = state.entities.get(target);
    let effect = t.and_then(|t| catalog.items.get(t.definition));
    let valid = t.is_some_and(|t| {
        t.item.as_ref().is_some_and(|i| i.quantity == 1)
            && (t.owner == Owner::Nobody || t.owner == h.owner)
    }) && effect.is_some();
    if !valid {
        return Some("message.cannot-pick-up-this-item");
    }
    if let ItemEffect::Consumable {
        on_pickup: Some(true),
        ..
    } = &effect.expect("effect").effect
    {
        return if h.progression.is_some() {
            None
        } else {
            Some("message.only-a-hero-can-use-this")
        };
    }
    if !slots.contains(&None)
        && !t.is_some_and(|t| crate::neutrals::stacks_on(catalog, h, t.definition))
    {
        return Some("message.inventory-is-full");
    }
    None
}

/// Whether `target` lies within the hero's pickup range of its body's edge: a wide hero
/// cannot stand over an item lying against a wall or a building, so its centre stays
/// further off.
fn within_reach(ctx: &Ctx, hero: &Entity, target: &Entity) -> bool {
    let range = ctx
        .catalog()
        .get(hero.definition)
        .behaviors
        .inventory
        .as_ref()
        .map_or(0.0, |i| i.pickup_range)
        + ctx.spatial.body_of(hero).radius;
    let (dx, dy) = (
        f64::from(hero.position.x - target.position.x) / 1000.0,
        f64::from(hero.position.y - target.position.y) / 1000.0,
    );
    if dx * dx + dy * dy > range * range {
        return false;
    }
    let terrain = ctx.senses.terrain;
    if terrain.surfaces().is_none() {
        return true;
    }
    let point = |e: &Entity| crate::terrain::SurfacePoint {
        x: f64::from(e.position.x) / 1000.0,
        y: f64::from(e.position.y) / 1000.0,
        deck: e.surface.as_deref().and_then(|s| terrain.deck_id(s)),
        elevation: 0.0,
    };
    terrain.melee_clear(point(hero), point(target))
}

fn stop(state: &mut State, hero: EntityId, message: Option<&str>) {
    let Some(e) = state.entities.get_mut(hero) else {
        return;
    };
    let owner = e.owner;
    if let Some(u) = &mut e.unit {
        u.order = None;
        discard_navigation(u);
    }
    if let Some(m) = message {
        state.fact(owner, FactKind::Error, m);
    }
}

fn busy(ctx: &Ctx, e: &Entity) -> bool {
    e.unit.as_ref().is_some_and(|u| u.taunt.is_some())
        || crate::abilities::statuses::stunned(ctx.catalog(), e)
        || e.caster.as_ref().is_some_and(|c| c.pending.is_some())
}

fn pickers(state: &State) -> Vec<(EntityId, EntityId)> {
    let tick = state.tick;
    state
        .entities
        .iter()
        .filter(|e| actor::alive(e) && e.ready_tick <= tick && crate::spatial::present(e))
        .filter_map(|e| match e.unit.as_ref()?.order.as_ref()? {
            Order::Pickup { target } => Some((e.id, *target)),
            _ => None,
        })
        .collect()
}

/// Walks pickup orders toward their items (old `Inventory.plan`, step 5).
pub fn plan(ctx: &mut Ctx, state: &mut State) {
    let _span = tracing::trace_span!("item pickups").entered();
    plan_deliveries(ctx, state);
    let tick = state.tick;
    for (hero, target) in pickers(state) {
        if let Some(error) = pickup_error(ctx, state, hero, target) {
            stop(state, hero, Some(error));
            continue;
        }
        let e = state.entities.get(hero).expect("hero");
        if busy(ctx, e) {
            continue;
        }
        let t = state.entities.get(target).expect("item");
        if within_reach(ctx, e, t) {
            let u = state
                .entities
                .get_mut(hero)
                .and_then(|e| e.unit.as_mut())
                .expect("unit");
            u.route.clear();
            u.goal = None;
            u.detour = None;
            continue;
        }
        let u = e.unit.as_ref().expect("unit");
        if u.route.is_empty() && u.retry_at <= tick {
            let deck = t.surface.as_deref().and_then(|s| ctx.spatial.deck_id(s));
            let at = Spot::new(
                crate::abilities::cell_round(t.position.x),
                crate::abilities::cell_round(t.position.y),
                deck,
            );
            let goal = ctx.spatial.nearest(at, 4, Some(hero), None, None, None);
            let routed = match goal {
                Some(goal) => {
                    let e = state.entities.get_mut(hero).expect("hero");
                    ctx.spatial.route(e, goal, false)
                }
                None => false,
            };
            if !routed {
                stop(state, hero, Some("message.item-is-unreachable"));
                continue;
            }
            state
                .entities
                .get_mut(hero)
                .and_then(|e| e.unit.as_mut())
                .expect("unit")
                .retry_at = tick + 20;
        }
    }
}

/// Takes items in reach (old `Inventory.advance`, step 9).
pub fn advance(ctx: &mut Ctx, state: &mut State) {
    advance_deliveries(ctx, state);
    for (hero, target) in pickers(state) {
        if pickup_error(ctx, state, hero, target).is_some() {
            continue;
        }
        let e = state.entities.get(hero).expect("hero");
        if busy(ctx, e) {
            continue;
        }
        let t = state.entities.get(target).expect("item");
        if !within_reach(ctx, e, t) {
            continue;
        }
        let item = t.definition;
        let runtime = t.item.as_ref().and_then(|i| i.runtime.clone());
        let on_pickup = matches!(
            ctx.catalog().items.get(item).map(|d| &d.effect),
            Some(ItemEffect::Consumable {
                on_pickup: Some(true),
                ..
            })
        );
        if on_pickup {
            if effects::power_up(ctx, state, hero, item) {
                crate::mission::record_pickup(state, ctx.catalog(), hero, item);
                remove(ctx, state, target);
                stop(state, hero, None);
            }
            continue;
        }
        let e = state.entities.get_mut(hero).expect("hero");
        let charges = runtime.as_ref().and_then(|r| r.charges);
        if effects::stack_into(ctx.catalog(), e, item, charges) {
            crate::mission::record_pickup(state, ctx.catalog(), hero, item);
            remove(ctx, state, target);
            stop(state, hero, None);
            continue;
        }
        let q = equipment(e);
        let slot = q.slots.iter().position(Option::is_none).expect("free slot");
        q.slots[slot] = Some(item);
        if q.runtime.len() != q.slots.len() {
            q.runtime.resize(q.slots.len(), None);
        }
        q.runtime[slot] = runtime;
        crate::mission::record_pickup(state, ctx.catalog(), hero, item);
        remove(ctx, state, target);
        stop(state, hero, None);
    }
}

/// Heroes holding every part of a recipe have them replaced by its item (D198), the item
/// in the first part's slot; one recipe after another until none applies.
pub fn combine(catalog: &crate::catalog::Catalog, state: &mut State) {
    if catalog.items.recipes.is_empty() {
        return;
    }
    let holders: Vec<EntityId> = state
        .entities
        .iter()
        .filter(|e| e.equipment.is_some() && e.unit.is_some() && !e.fallen)
        .map(|e| e.id)
        .collect();
    for hero in holders {
        // Each combination takes at least two items out, so this ends.
        for _ in 0..8 {
            let slots = state
                .entities
                .get(hero)
                .and_then(|e| e.equipment.as_ref())
                .map(|q| q.slots.clone())
                .unwrap_or_default();
            let found = catalog.items.recipes.iter().find_map(|(result, parts)| {
                let mut free = slots.clone();
                let mut used = Vec::new();
                for part in parts {
                    let at = free.iter().position(|s| *s == Some(*part))?;
                    free[at] = None;
                    used.push(at);
                }
                Some((*result, used))
            });
            let Some((result, used)) = found else {
                break;
            };
            for &slot in &used {
                set_slot(catalog, state, hero, slot, None);
            }
            set_slot(catalog, state, hero, used[0], Some(result));
        }
    }
}

fn remove(ctx: &mut Ctx, state: &mut State, id: EntityId) {
    let mut ectx = ctx.economy.ctx(state, ctx.senses.catalog, ctx.spatial);
    crate::economy::work::remove(&mut ectx, id, false);
}

/// Puts a slot's item on the ground (old `Inventory.drop`).
pub fn drop(
    ctx: &mut Ctx,
    state: &mut State,
    hero: EntityId,
    slot: usize,
) -> Result<(), &'static str> {
    drop_at(ctx, state, hero, slot, None)
}

/// Puts a slot's item on the ground at the free spot nearest `at` (the hero's feet when
/// none).
fn drop_at(
    ctx: &mut Ctx,
    state: &mut State,
    hero: EntityId,
    slot: usize,
    at: Option<&Place>,
) -> Result<(), &'static str> {
    let Some(e) = state.entities.get(hero) else {
        return Err("message.inventory-slot-is-empty");
    };
    let Some(item) = e
        .equipment
        .as_ref()
        .and_then(|q| q.slots.get(slot).copied().flatten())
    else {
        return Err("message.inventory-slot-is-empty");
    };
    let origin = match at {
        Some(p) => (p.x, p.y, p.surface.clone()),
        None => {
            let (x, y) = e.position.cell();
            (x, y, e.surface.clone())
        }
    };
    let (px, py) = crate::camps::drop_position(state, ctx.spatial, origin.clone(), hero);
    let placement = Placement {
        activation: None,
        id: String::new(),
        map_knowledge: None,
        definition: ctx.catalog().id(item).clone(),
        position: Point {
            x: f64::from(px),
            y: f64::from(py),
            surface: origin.2,
        },
        rotation: 0.0,
        owner: Owner::Nobody,
        initial_state: Some(InitialState {
            quantity: Some(1),
            ..Default::default()
        }),
        appearance: None,
        locked: None,
        vital: None,
    };
    let dropped = crate::spawn::create(state, ctx.catalog(), &placement).expect("item definition");
    let tick = state.tick;
    let runtime = {
        let q = state
            .entities
            .get_mut(hero)
            .and_then(|e| e.equipment.as_mut())
            .expect("equipment");
        let r = q.runtime.get_mut(slot).and_then(Option::take);
        q.slots[slot] = None;
        r
    };
    let d = state.entities.get_mut(dropped).expect("dropped");
    d.placement = None;
    d.ready_tick = tick + 1;
    if let Some(i) = &mut d.item {
        i.runtime = runtime;
    }
    ctx.spatial.sync_entity(state, dropped);
    let e = state.entities.get(hero).expect("hero");
    let stats = Stats::of(ctx.catalog(), e, crate::stats::research(state, e.owner));
    let e = state.entities.get_mut(hero).expect("hero");
    if let Some(hp) = &mut e.hp {
        *hp = (*hp).min(stats.max_hp);
    }
    if let Some(c) = &mut e.caster {
        c.mana = c.mana.min(stats.max_mana);
    }
    Ok(())
}

/// A unit other than a hero drops every item when it dies (old `onDeath`).
pub fn on_death(ctx: &mut Ctx, state: &mut State, id: EntityId) {
    let Some(e) = state.entities.get(id) else {
        return;
    };
    if ctx.catalog().get(e.definition).is_hero() {
        return;
    }
    // A courier's load goes home to its owner's stash (D214).
    let to_stash = ctx
        .catalog()
        .get(e.definition)
        .behaviors
        .inventory
        .as_ref()
        .is_some_and(|i| i.stash_on_death);
    if to_stash {
        let owner = e.owner;
        let held: Vec<super::stash::Stashed> = e
            .equipment
            .as_ref()
            .map(|q| {
                q.slots
                    .iter()
                    .enumerate()
                    .filter_map(|(i, s)| {
                        Some(super::stash::Stashed {
                            item: (*s)?,
                            runtime: q.runtime.get(i).cloned().flatten(),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        if !held.is_empty() {
            state.stashes.entry(owner).or_default().extend(held);
        }
        if let Some(q) = state
            .entities
            .get_mut(id)
            .and_then(|e| e.equipment.as_mut())
        {
            q.slots.iter_mut().for_each(|s| *s = None);
            q.runtime.clear();
        }
        return;
    }
    let count = e.equipment.as_ref().map_or(0, |q| q.slots.len());
    for slot in 0..count {
        let filled = state
            .entities
            .get(id)
            .and_then(|e| e.equipment.as_ref())
            .is_some_and(|q| q.slots[slot].is_some());
        if filled {
            let _ = drop(ctx, state, id, slot);
        }
    }
}

/// Applies an item command (old `pickup`, `dropItem`, `useItem` branches).
pub fn apply(
    ctx: &mut Ctx,
    state: &mut State,
    owner: Owner,
    action: &Action,
) -> Result<(), String> {
    match action {
        Action::Pickup {
            actor,
            target,
            append,
        } => {
            let hero = crate::abilities::orders::actor_of(ctx, state, owner, *actor)?;
            let target = EntityId(*target);
            let seen = state
                .entities
                .get(target)
                .is_some_and(|t| ctx.senses.sight(state).seen(owner, t));
            if !seen {
                return Err("message.item-is-not-visible".into());
            }
            if let Some(error) = pickup_error(ctx, state, hero, target) {
                return Err(error.into());
            }
            if !crate::orders::issue(
                state,
                hero,
                Order::Pickup { target },
                append.unwrap_or(false),
            ) {
                return Err("message.order-queue-is-full".into());
            }
            Ok(())
        }
        Action::DropItem {
            actor,
            slot,
            position,
            target,
            to_slot,
        } => {
            let hero = crate::abilities::orders::actor_of(ctx, state, owner, *actor)?;
            let slot = *slot as usize;
            let item = held(state, hero, slot).ok_or("message.inventory-slot-is-empty")?;
            if let Some(to) = to_slot {
                return swap(state, hero, slot, *to as usize).map_err(str::to_string);
            }
            let to = match (position, target) {
                (Some(p), _) => Handover::Ground(Place {
                    x: p.x as i32,
                    y: p.y as i32,
                    surface: p.surface.clone(),
                }),
                (None, Some(t)) => {
                    let t = EntityId(*t);
                    let seen = state
                        .entities
                        .get(t)
                        .is_some_and(|e| ctx.senses.sight(state).seen(owner, e));
                    if !seen {
                        return Err("message.target-is-not-visible".into());
                    }
                    Handover::Unit(t)
                }
                (None, None) => return drop(ctx, state, hero, slot).map_err(str::to_string),
            };
            if let Some(error) = handover_error(ctx, state, hero, slot as u8, item, &to) {
                return Err(error.into());
            }
            let order = Order::Deliver {
                slot: slot as u8,
                item,
                to,
            };
            if !crate::orders::issue(state, hero, order, false) {
                return Err("message.order-queue-is-full".into());
            }
            Ok(())
        }
        Action::UseItem { actor, slot } => {
            let hero = crate::abilities::orders::actor_of(ctx, state, owner, *actor)?;
            effects::use_item(ctx, state, hero, *slot as usize).map_err(str::to_string)
        }
        _ => Err("message.invalid-request".into()),
    }
}

/// What slot `slot` of `hero` holds.
fn held(state: &State, hero: EntityId, slot: usize) -> Option<Def> {
    state
        .entities
        .get(hero)?
        .equipment
        .as_ref()?
        .slots
        .get(slot)
        .copied()
        .flatten()
}

/// Moves slot `from`'s item to slot `to` of the same hero, swapping with what is there.
fn swap(state: &mut State, hero: EntityId, from: usize, to: usize) -> Result<(), &'static str> {
    let Some(q) = state.entities.get_mut(hero).map(equipment) else {
        return Err("message.inventory-slot-is-empty");
    };
    if to >= q.slots.len() || from >= q.slots.len() {
        return Err("message.inventory-slot-is-empty");
    }
    if q.runtime.len() != q.slots.len() {
        q.runtime.resize(q.slots.len(), None);
    }
    q.slots.swap(from, to);
    q.runtime.swap(from, to);
    Ok(())
}

/// Why `hero` cannot carry slot `slot`'s `item` to `to` (checked when ordered and each
/// step): the item is gone, the unit is gone, or it neither buys it nor holds items.
fn handover_error(
    ctx: &Ctx,
    state: &State,
    hero: EntityId,
    slot: u8,
    item: Def,
    to: &Handover,
) -> Option<&'static str> {
    if held(state, hero, usize::from(slot)) != Some(item) {
        return Some("message.inventory-slot-is-empty");
    }
    let Handover::Unit(target) = to else {
        return None;
    };
    let catalog = ctx.catalog();
    let h = state.entities.get(hero)?;
    let Some(t) = state
        .entities
        .get(*target)
        .filter(|t| actor::alive(t) && !t.fallen)
    else {
        return Some("message.target-is-not-visible");
    };
    if *target == hero {
        return Some("message.cannot-give-items-to-this-unit");
    }
    if t.shop.is_some() {
        let charges = h
            .equipment
            .as_ref()
            .and_then(|q| q.runtime.get(usize::from(slot)).cloned().flatten())
            .and_then(|r| r.charges);
        let value = crate::neutrals::sale_value(catalog, t.shop.as_deref(), item, charges);
        return value.is_empty().then_some("message.cannot-sell-this-item");
    }
    let holds = catalog.get(t.definition).behaviors.inventory.is_some()
        && t.equipment.as_ref().is_some_and(|q| !q.slots.is_empty());
    if !holds || !ctx.senses.teams.allied(h.owner, t.owner) {
        return Some("message.cannot-give-items-to-this-unit");
    }
    None
}

/// Whether `hero` stands where it lets its item go to `to`.
fn at_handover(ctx: &Ctx, state: &State, hero: &Entity, to: &Handover) -> bool {
    let catalog = ctx.catalog();
    match to {
        Handover::Ground(p) => {
            let range = catalog
                .get(hero.definition)
                .behaviors
                .inventory
                .as_ref()
                .map_or(0.0, |i| i.pickup_range)
                + ctx.spatial.body_of(hero).radius;
            let (dx, dy) = (
                f64::from(hero.position.x - p.x * 1000) / 1000.0,
                f64::from(hero.position.y - p.y * 1000) / 1000.0,
            );
            dx * dx + dy * dy <= range * range
        }
        Handover::Unit(t) => {
            let Some(t) = state.entities.get(*t) else {
                return false;
            };
            if t.shop.is_some() {
                return crate::neutrals::in_reach(catalog, t, hero);
            }
            let radius = catalog
                .get(t.definition)
                .dimensions
                .as_ref()
                .map_or(0.0, |d| d.radius);
            let range = catalog
                .get(hero.definition)
                .behaviors
                .inventory
                .as_ref()
                .map_or(0.0, |i| i.pickup_range)
                + ctx.spatial.body_of(hero).radius
                + radius;
            let (dx, dy) = (
                f64::from(hero.position.x - t.position.x) / 1000.0,
                f64::from(hero.position.y - t.position.y) / 1000.0,
            );
            dx * dx + dy * dy <= range * range
        }
    }
}

/// Units carrying an item somewhere, with the order's parts.
fn deliverers(state: &State) -> Vec<(EntityId, u8, Def, Handover)> {
    let tick = state.tick;
    state
        .entities
        .iter()
        .filter(|e| actor::alive(e) && e.ready_tick <= tick && crate::spatial::present(e))
        .filter_map(|e| match e.unit.as_ref()?.order.as_ref()? {
            Order::Deliver { slot, item, to } => Some((e.id, *slot, *item, to.clone())),
            _ => None,
        })
        .collect()
}

/// Walks deliveries toward where their items go (step 5, beside pickups).
fn plan_deliveries(ctx: &mut Ctx, state: &mut State) {
    let tick = state.tick;
    for (hero, slot, item, to) in deliverers(state) {
        if let Some(error) = handover_error(ctx, state, hero, slot, item, &to) {
            stop(state, hero, Some(error));
            continue;
        }
        let e = state.entities.get(hero).expect("hero");
        if busy(ctx, e) {
            continue;
        }
        if at_handover(ctx, state, e, &to) {
            let u = state
                .entities
                .get_mut(hero)
                .and_then(|e| e.unit.as_mut())
                .expect("unit");
            u.route.clear();
            u.goal = None;
            u.detour = None;
            continue;
        }
        let u = e.unit.as_ref().expect("unit");
        if !(u.route.is_empty() && u.retry_at <= tick) {
            continue;
        }
        let at = match &to {
            Handover::Ground(p) => {
                let deck = p.surface.as_deref().and_then(|s| ctx.spatial.deck_id(s));
                Spot::new(p.x, p.y, deck)
            }
            Handover::Unit(t) => {
                let t = state.entities.get(*t).expect("target");
                let deck = t.surface.as_deref().and_then(|s| ctx.spatial.deck_id(s));
                Spot::new(
                    crate::abilities::cell_round(t.position.x),
                    crate::abilities::cell_round(t.position.y),
                    deck,
                )
            }
        };
        let goal = ctx.spatial.nearest(at, 6, Some(hero), None, None, None);
        let routed = match goal {
            Some(goal) => {
                let e = state.entities.get_mut(hero).expect("hero");
                ctx.spatial.route(e, goal, false)
            }
            None => false,
        };
        if !routed {
            stop(state, hero, Some("message.target-is-unreachable"));
            continue;
        }
        state
            .entities
            .get_mut(hero)
            .and_then(|e| e.unit.as_mut())
            .expect("unit")
            .retry_at = tick + 20;
    }
}

/// Lets items go where their carriers arrived (step 9, beside pickups): dropped, given or
/// sold.
fn advance_deliveries(ctx: &mut Ctx, state: &mut State) {
    for (hero, slot, item, to) in deliverers(state) {
        if handover_error(ctx, state, hero, slot, item, &to).is_some() {
            continue;
        }
        let e = state.entities.get(hero).expect("hero");
        if busy(ctx, e) || !at_handover(ctx, state, e, &to) {
            continue;
        }
        let slot = usize::from(slot);
        let done = match &to {
            Handover::Ground(p) => drop_at(ctx, state, hero, slot, Some(p)),
            Handover::Unit(t) if state.entities.get(*t).is_some_and(|t| t.shop.is_some()) => {
                crate::neutrals::sell(ctx, state, hero, *t, slot)
            }
            Handover::Unit(t) => give(ctx, state, hero, *t, slot),
        };
        stop(state, hero, done.err());
    }
}

/// Hands slot `slot`'s item of `hero` to `target`'s inventory, with its charges and
/// cooldown.
fn give(
    ctx: &mut Ctx,
    state: &mut State,
    hero: EntityId,
    target: EntityId,
    slot: usize,
) -> Result<(), &'static str> {
    let catalog = ctx.catalog();
    let (item, runtime) = {
        let q = state
            .entities
            .get(hero)
            .and_then(|e| e.equipment.as_ref())
            .ok_or("message.inventory-slot-is-empty")?;
        let item = q
            .slots
            .get(slot)
            .copied()
            .flatten()
            .ok_or("message.inventory-slot-is-empty")?;
        (item, q.runtime.get(slot).cloned().flatten())
    };
    let t = state
        .entities
        .get_mut(target)
        .ok_or("message.target-is-not-visible")?;
    let charges = runtime.as_ref().and_then(|r| r.charges);
    if !effects::stack_into(catalog, t, item, charges) {
        let q = equipment(t);
        let free = q
            .slots
            .iter()
            .position(Option::is_none)
            .ok_or("message.inventory-is-full")?;
        q.slots[free] = Some(item);
        if q.runtime.len() != q.slots.len() {
            q.runtime.resize(q.slots.len(), None);
        }
        q.runtime[free] = runtime;
    }
    set_slot(catalog, state, hero, slot, None);
    Ok(())
}

/// Sets a slot from a mission (old `missionInventory` operations): giving clears the
/// slot's runtime; taking clamps pools.
pub fn set_slot(
    catalog: &crate::catalog::Catalog,
    state: &mut State,
    hero: EntityId,
    slot: usize,
    item: Option<Def>,
) {
    let Some(e) = state.entities.get_mut(hero) else {
        return;
    };
    let q = equipment(e);
    if slot >= q.slots.len() {
        return;
    }
    q.slots[slot] = item;
    if let Some(r) = q.runtime.get_mut(slot) {
        *r = None;
    }
    if item.is_none() {
        let e = state.entities.get(hero).expect("hero");
        let stats = Stats::of(catalog, e, crate::stats::research(state, e.owner));
        let e = state.entities.get_mut(hero).expect("hero");
        if let Some(hp) = &mut e.hp {
            *hp = (*hp).min(stats.max_hp);
        }
        if let Some(c) = &mut e.caster {
            c.mana = c.mana.min(stats.max_mana);
        }
    }
}

/// The milli position of a cell (for drops).
pub fn cell_point(x: i32, y: i32) -> Milli {
    Milli {
        x: x * 1000,
        y: y * 1000,
    }
}
