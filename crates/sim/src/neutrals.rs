//! Neutral map features (Warcraft III's destructibles, fountains and shops), all neutral
//! buildings a map places:
//!
//! - **Breakables** (crates, barrels, rubble closing a path) are attacked only when ordered
//!   to, and drop what they hold when they break. What they hold is fixed when they are
//!   made: the placement's items, else a roll of a loot pool on the state's generator.
//! - **Springs** restore health and mana to every living unit near them, of any owner, on a
//!   fixed pulse.
//! - **Shops** are stocked here when they are made and grow their wares back on the same
//!   pulse; buying, selling and hiring are [`crate::items::shop`]'s.

use crate::{
    catalog::Catalog,
    entity::{Entity, EntityId},
    spatial::Spatial,
    state::State,
    stats::Stats,
};
use canopy_content::{
    Id,
    placement::{InitialState, Owner, Placement, Point},
};

/// The parts a new entity of `def` takes from this module: a shop's stock, and what a
/// breakable holds (rolled now when it holds nothing named).
pub fn furnish(state: &mut State, catalog: &Catalog, entity: &mut Entity, initial: &InitialState) {
    let d = catalog.get(entity.definition);
    if let Some(shop) = &d.shop {
        let wares = initial.wares.as_deref().unwrap_or(&shop.wares);
        entity.shop = Some(Box::new(crate::items::shop::Shop::new(wares)));
    }
    let Some(breakable) = &d.breakable else {
        return;
    };
    if initial.inventory.is_some() {
        return;
    }
    let pool = initial
        .loot_pool
        .as_ref()
        .or(breakable.loot_pool.as_ref())
        .and_then(|id| catalog.content.rules.loot_pools.get(id));
    let items = match pool {
        Some(pool) => crate::camps::roll(state, pool),
        None => breakable.drops.clone().unwrap_or_default(),
    };
    for item in items {
        crate::economy::stock::add(&mut entity.inventory, &item, 1);
    }
}

/// A breakable that broke drops what it holds around where it stood.
pub fn on_death(state: &mut State, catalog: &Catalog, spatial: &Spatial, dead: EntityId) {
    let Some(e) = state.entities.get(dead) else {
        return;
    };
    if catalog.get(e.definition).breakable.is_none() {
        return;
    }
    let held: Vec<(Id, u32)> = e.inventory.iter().map(|(i, &n)| (i.clone(), n)).collect();
    let (x, y) = e.position.cell();
    let origin = (x, y, e.surface.clone());
    state
        .entities
        .get_mut(dead)
        .expect("dead")
        .inventory
        .clear();
    let tick = state.tick;
    for (item, count) in held {
        for _ in 0..count {
            let (px, py) = crate::camps::drop_position(state, spatial, origin.clone(), dead);
            let placement = Placement {
                activation: None,
                id: String::new(),
                map_knowledge: None,
                definition: item.clone(),
                position: Point {
                    x: f64::from(px),
                    y: f64::from(py),
                    surface: origin.2.clone(),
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
            if let Ok(id) = crate::spawn::create(state, catalog, &placement) {
                let e = state.entities.get_mut(id).expect("created");
                e.placement = None;
                e.ready_tick = tick + 1;
            }
        }
    }
}

/// Squared distance in cells from `p` to the footprint of `e` (0 inside it).
pub(crate) fn footprint_distance2(catalog: &Catalog, e: &Entity, p: crate::entity::Milli) -> f64 {
    let (hx, hy) = crate::combat::senses::half_extents(catalog, e);
    let dx = (f64::from(p.x - e.position.x) / 1000.0).abs() - hx;
    let dy = (f64::from(p.y - e.position.y) / 1000.0).abs() - hy;
    let (dx, dy) = (dx.max(0.0), dy.max(0.0));
    dx * dx + dy * dy
}

/// Step 3, after regeneration: springs pulse and shops grow their wares back.
pub fn tick(catalog: &Catalog, state: &mut State) {
    let _span = tracing::trace_span!("neutral features").entered();
    let tick = state.tick;
    let mut springs = Vec::new();
    crate::items::shop::restock(state);
    for e in state.entities.iter() {
        if let Some(r) = &catalog.get(e.definition).restoration
            && e.ready_tick <= tick
            && e.hp.is_none_or(|hp| hp > 0)
            && e.construction.is_none()
            && tick.is_multiple_of(r.interval_ticks)
        {
            springs.push(e.id);
        }
    }
    for spring in springs {
        restore(catalog, state, spring);
    }
}

/// One pulse of a spring.
fn restore(catalog: &Catalog, state: &mut State, spring: EntityId) {
    let s = state.entities.get(spring).expect("spring");
    let r = catalog
        .get(s.definition)
        .restoration
        .as_ref()
        .expect("spring");
    let reach = r.radius * r.radius;
    let tick = state.tick;
    let near: Vec<EntityId> = state
        .entities
        .iter()
        .filter(|e| {
            e.ready_tick <= tick
                && !e.fallen
                && crate::spatial::present(e)
                && e.unit.as_ref().is_some_and(|u| u.garrison.is_none())
                && footprint_distance2(catalog, s, e.position) <= reach
        })
        .map(|e| e.id)
        .collect();
    let gain = |flat: Option<u32>, permille: Option<u32>, max: u32| {
        flat.unwrap_or(0) + (u64::from(max) * u64::from(permille.unwrap_or(0)) / 1000) as u32
    };
    for id in near {
        let e = state.entities.get(id).expect("unit");
        let stats = Stats::of(catalog, e, crate::stats::research(state, e.owner));
        let health = gain(r.health, r.health_permille, stats.max_hp);
        let mana = gain(r.mana, r.mana_permille, stats.max_mana);
        let e = state.entities.get_mut(id).expect("unit");
        if let Some(hp) = &mut e.hp {
            *hp = hp.saturating_add(health).min(stats.max_hp).max(*hp);
        }
        if let Some(c) = &mut e.caster {
            c.mana = c.mana.saturating_add(mana).min(stats.max_mana).max(c.mana);
        }
    }
}
