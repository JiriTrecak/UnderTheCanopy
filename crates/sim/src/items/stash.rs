//! Stashes (D214): what a player buys at a shop with a stash while none of their carriers
//! stands near it waits in their stash, and the first unit of theirs with an inventory and
//! room that comes near any such shop takes it (a hero walking home, a courier).

use super::{ItemRuntime, effects, equipment};
use crate::{
    catalog::{Catalog, Def},
    entity::{Entity, EntityId},
    state::State,
};
use canopy_content::placement::Owner;
use serde::{Deserialize, Serialize};

/// An item waiting in a stash.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Stashed {
    pub item: Def,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runtime: Option<ItemRuntime>,
}

/// The stash slots `shop` gives each player, if it has a stash.
pub fn slots(catalog: &Catalog, shop: &Entity) -> Option<u32> {
    catalog.get(shop.definition).shop.as_ref()?.stash
}

/// The items in `owner`'s stash, as slots for buying whole (D208).
pub fn as_slots(state: &State, owner: Owner) -> Vec<Option<Def>> {
    state
        .stashes
        .get(&owner)
        .map(|s| s.iter().map(|x| Some(x.item)).collect())
        .unwrap_or_default()
}

/// Puts `item` in `owner`'s stash, joining a stacking one there (D213).
pub fn deposit(catalog: &Catalog, state: &mut State, owner: Owner, item: Def) {
    let stash = state.stashes.entry(owner).or_default();
    let rules = catalog
        .items
        .get(item)
        .and_then(|d| d.effect.charge_rules());
    if let Some(r) = rules.filter(|r| r.stacks)
        && let Some(held) = stash.iter_mut().find(|s| s.item == item)
    {
        let have = held
            .runtime
            .as_ref()
            .and_then(|x| x.charges)
            .unwrap_or(r.initial);
        let to = have
            .saturating_add(r.initial)
            .min(r.max.unwrap_or(u32::MAX));
        held.runtime
            .get_or_insert(ItemRuntime {
                ready_tick: 0,
                hits: 0,
                charges: None,
                regain_at: 0,
            })
            .charges = Some(to);
        return;
    }
    stash.push(Stashed {
        item,
        runtime: None,
    });
}

/// Whether `owner` has room in their stash for one more item.
pub fn room(state: &State, owner: Owner, slots: u32) -> bool {
    state.stashes.get(&owner).map_or(0, Vec::len) < slots as usize
}

/// Units with an inventory near a shop with a stash take their owner's stashed items, in
/// order, into free slots (or onto a stack they hold).
pub fn collect(catalog: &Catalog, state: &mut State) {
    if state.stashes.values().all(Vec::is_empty) {
        return;
    }
    let shops: Vec<EntityId> = state
        .entities
        .iter()
        .filter(|e| e.shop.is_some() && slots(catalog, e).is_some())
        .map(|e| e.id)
        .collect();
    let tick = state.tick;
    let mut takers: Vec<(Owner, EntityId)> = Vec::new();
    for e in state.entities.iter() {
        if !state.stashes.get(&e.owner).is_some_and(|s| !s.is_empty())
            || e.unit.is_none()
            || e.fallen
            || e.ready_tick > tick
            || !crate::spatial::present(e)
            || !crate::abilities::actor::alive(e)
            || crate::abilities::actor::illusion(e).is_some()
            || catalog.get(e.definition).behaviors.inventory.is_none()
        {
            continue;
        }
        let near = shops.iter().any(|&s| {
            let shop = state.entities.get(s).expect("shop");
            let range = catalog
                .get(shop.definition)
                .shop
                .as_ref()
                .map_or(0.0, |x| x.range)
                + catalog
                    .get(e.definition)
                    .dimensions
                    .as_ref()
                    .map_or(0.0, |d| d.radius);
            crate::neutrals::footprint_distance2(catalog, shop, e.position) <= range * range
        });
        if near {
            takers.push((e.owner, e.id));
        }
    }
    for (owner, taker) in takers {
        // An earlier taker of the same owner may have emptied the stash (a hero and its
        // courier both at the shop).
        let Some(stash) = state.stashes.get_mut(&owner) else {
            continue;
        };
        let items = std::mem::take(stash);
        let mut left = Vec::new();
        for s in items {
            let e = state.entities.get_mut(taker).expect("taker");
            let charges = s.runtime.as_ref().and_then(|r| r.charges);
            if effects::stack_into(catalog, e, s.item, charges) {
                continue;
            }
            let q = equipment(e);
            match q.slots.iter().position(Option::is_none) {
                Some(slot) => {
                    q.slots[slot] = Some(s.item);
                    if q.runtime.len() != q.slots.len() {
                        q.runtime.resize(q.slots.len(), None);
                    }
                    q.runtime[slot] = s.runtime;
                }
                None => left.push(s),
            }
        }
        if left.is_empty() {
            state.stashes.remove(&owner);
        } else {
            state.stashes.insert(owner, left);
        }
    }
}
