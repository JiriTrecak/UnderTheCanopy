//! Colony-wide research bought at buildings (old `Research`, `src/sim/game/research.ts`)
//! and the effects the economy owns.

use super::{
    Ctx, ResearchEntry, alive,
    lane::{self, Lane},
    ready, stock, supply,
};
use crate::{
    catalog::Catalog,
    entity::EntityId,
    state::{FactKind, State},
};
use canopy_content::{Id, placement::Owner};

/// The `research` command (old `Research.enqueue`).
pub fn enqueue(ctx: &mut Ctx, b: EntityId, id: &Id) -> Result<(), String> {
    let e = ctx.state.entities.get(b).expect("building");
    let owner = e.owner;
    let policy = ctx.catalog.get(e.definition).behaviors.research.as_ref();
    let recipe = ctx.catalog.content.rules.research.get(id.as_str());
    let (Some(policy), Some(recipe)) = (policy, recipe) else {
        return Err("message.select-a-completed-research-building".into());
    };
    if !policy.outputs.contains(id) || e.research.is_none() || e.construction.is_some() {
        return Err("message.select-a-completed-research-building".into());
    }
    if ctx.state.economy.researched(owner).contains(id) {
        return Err("message.already-researched".into());
    }
    // A campaign's tech (`campaign`).
    if let Some(reason) = crate::campaign::refused(ctx.state, owner, id.as_str()) {
        return Err(reason);
    }
    let queued = ctx.index.buildings.iter().any(|&other| {
        ctx.state.entities.get(other).is_some_and(|o| {
            o.owner == owner
                && alive(o)
                && o.research
                    .as_ref()
                    .is_some_and(|r| r.queue.iter().any(|q| &q.id == id))
        })
    });
    if queued {
        return Err("message.research-already-queued".into());
    }
    let capacity = policy.queue_capacity as usize;
    if e.research.as_ref().map_or(0, |r| r.queue.len()) >= capacity {
        return Err("message.research-queue-is-full".into());
    }
    if let Some(reason) = supply::prerequisite(ctx, owner, recipe.requires.as_deref()) {
        return Err(reason);
    }
    let Some(payment) = stock::reserve(ctx.state, ctx.catalog, ctx.index, owner, &recipe.items)
    else {
        return Err("message.insufficient-resources".into());
    };
    stock::pay(ctx.state, &payment);
    let order = lane::next(ctx.state);
    ctx.state
        .entities
        .get_mut(b)
        .and_then(|e| e.research.as_mut())
        .expect("research")
        .queue
        .push(ResearchEntry {
            id: id.clone(),
            progress: 0,
            order,
        });
    Ok(())
}

/// The `cancelResearch` command (old `Research.cancel`): the bill comes back.
pub fn cancel(ctx: &mut Ctx, b: EntityId, id: &Id) -> Result<(), String> {
    let index = ctx
        .state
        .entities
        .get(b)
        .and_then(|e| e.research.as_ref())
        .and_then(|r| r.queue.iter().position(|q| &q.id == id))
        .ok_or("message.research-is-not-queued-here")?;
    let items = ctx
        .catalog
        .content
        .rules
        .research
        .get(id.as_str())
        .map(|r| r.items.clone())
        .unwrap_or_default();
    stock::refund_cost(ctx, b, &items);
    if let Some(r) = ctx
        .state
        .entities
        .get_mut(b)
        .and_then(|e| e.research.as_mut())
    {
        r.queue.remove(index);
    }
    Ok(())
}

/// Maximum health a research adds to `unit` (its `maxHp` effects).
fn hp_bonus(catalog: &Catalog, research: &Id, unit: &Id) -> u32 {
    catalog
        .content
        .rules
        .research
        .get(research.as_str())
        .map_or(0, |r| {
            r.effects
                .iter()
                .filter(|e| e.units.contains(unit))
                .map(|e| e.max_hp.unwrap_or(0))
                .sum()
        })
}

/// A map script grants `owner` research `id` as if finished (D204): the colony knows it
/// and its living units gain its ranks and health. False when already known or unknown.
pub fn grant(state: &mut State, catalog: &Catalog, owner: Owner, id: &Id) -> bool {
    if !catalog.content.rules.research.contains_key(id.as_str())
        || state.economy.researched(owner).contains(id)
    {
        return false;
    }
    let list = state.economy.research.entry(owner).or_default();
    list.push(id.clone());
    list.sort();
    for e in state.entities.iter_mut().filter(|e| e.owner == owner) {
        crate::abilities::research_ranks(catalog, std::slice::from_ref(id), e);
        let bonus = hp_bonus(catalog, id, catalog.id(e.definition));
        if let Some(hp) = e.hp.as_mut()
            && *hp > 0
        {
            *hp += bonus;
        }
    }
    true
}

/// A map script takes research `id` from `owner` (D204): its bonuses end and health over
/// the new most is lost; ranks it raised stay.
pub fn revoke(state: &mut State, catalog: &Catalog, owner: Owner, id: &Id) -> bool {
    let Some(list) = state.economy.research.get_mut(&owner) else {
        return false;
    };
    let before = list.len();
    list.retain(|r| r != id);
    if list.len() == before {
        return false;
    }
    let research = state.economy.researched(owner).to_vec();
    for e in state.entities.iter_mut().filter(|e| e.owner == owner) {
        let most = crate::stats::Stats::pools(catalog, e, &research).max_hp;
        if let Some(hp) = e.hp.as_mut() {
            *hp = (*hp).min(most);
        }
    }
    true
}

/// Step 9 (old `Research.tick`): each building's first research advances when it leads the
/// building's queue (D72); on completion the colony learns it and living units gain its
/// health.
pub fn advance(ctx: &mut Ctx) {
    let tick = ctx.state.tick;
    for b in ctx.index.buildings.clone() {
        let Some(e) = ctx.state.entities.get(b) else {
            continue;
        };
        if !alive(e)
            || !ready(e, tick)
            || e.construction.is_some()
            || e.upgrade.is_some()
            || ctx.network.unpowered(b)
            || lane::head(e) != Some(Lane::Research)
        {
            continue;
        }
        let owner = e.owner;
        let Some(entry) = e.research.as_ref().and_then(|r| r.queue.first()).cloned() else {
            continue;
        };
        let Some(recipe) = ctx.catalog.content.rules.research.get(entry.id.as_str()) else {
            continue;
        };
        let progress = entry.progress + 1;
        if let Some(head) = ctx
            .state
            .entities
            .get_mut(b)
            .and_then(|e| e.research.as_mut())
            .and_then(|r| r.queue.first_mut())
        {
            head.progress = progress;
        }
        if progress < recipe.work_ticks {
            continue;
        }
        for cost in &recipe.items {
            stock::record(
                ctx.state,
                owner,
                FactKind::Consumed,
                "message.research-completed",
                Some((&cost.item, cost.amount)),
            );
        }
        let list = ctx.state.economy.research.entry(owner).or_default();
        list.push(entry.id.clone());
        list.sort();
        crate::mission::record_research(ctx.state, owner, &entry.id, b);
        for &u in &ctx.index.units {
            let Some(e) = ctx.state.entities.get_mut(u) else {
                continue;
            };
            if e.owner != owner {
                continue;
            }
            crate::abilities::research_ranks(ctx.catalog, std::slice::from_ref(&entry.id), e);
            let bonus = hp_bonus(ctx.catalog, &entry.id, ctx.catalog.id(e.definition));
            if let Some(hp) = e.hp.as_mut()
                && *hp > 0
            {
                *hp += bonus;
            }
        }
        if let Some(r) = ctx
            .state
            .entities
            .get_mut(b)
            .and_then(|e| e.research.as_mut())
        {
            r.queue.remove(0);
        }
        stock::record(
            ctx.state,
            owner,
            FactKind::Command,
            crate::msg!(
                "message.researched",
                name = canopy_content::text::name(&entry.id)
            ),
            None,
        );
    }
}
