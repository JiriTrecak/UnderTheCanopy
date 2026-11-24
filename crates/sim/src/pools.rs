//! Health and mana pools: regeneration (old `regeneration.ts` and the caster pass of
//! `spellRuntime.ts`). Every tick a unit adds its regeneration in milli-points per second to
//! an integer accumulator; [`POINT`] of it make a point.

use crate::{
    abilities::{Ctx, forms},
    entity::EntityId,
    state::State,
    stats::Stats,
};

/// Accumulator units per point of health or mana: milli-points over a second's ticks.
pub const POINT: u32 = 40_000;

/// Adds `amount` health to `e`, up to `max`; the change (negative where it stood above a
/// lowered maximum, none without a health pool). Every heal goes through here.
pub fn heal(e: &mut crate::entity::Entity, amount: u64, max: u32) -> i64 {
    let Some(hp) = &mut e.hp else {
        return 0;
    };
    let before = *hp;
    *hp = (u64::from(before) + amount).min(u64::from(max)) as u32;
    i64::from(*hp) - i64::from(before)
}

/// Health and mana follow their maxima down: carried items and statuses change them.
pub fn follow_maxima(catalog: &crate::catalog::Catalog, state: &mut State) {
    let tick = state.tick;
    let economy = &state.economy;
    for e in state.entities.iter_mut().filter(|e| e.active(tick)) {
        let pools = Stats::pools(catalog, e, economy.researched(e.owner));
        if let Some(hp) = &mut e.hp {
            *hp = (*hp).min(pools.max_hp);
        }
        if let Some(c) = &mut e.caster {
            c.mana = c.mana.min(pools.max_mana);
        }
    }
}

/// Health regeneration, step 3 (old `Regeneration.tick`). Lapsed flight forms land and
/// health follows its maximum first.
pub fn regenerate_health(ctx: &mut Ctx, state: &mut State) {
    let _span = tracing::trace_span!("regeneration").entered();
    let tick = state.tick;
    let units: Vec<EntityId> = state
        .entities
        .iter()
        .filter(|e| e.unit.is_some() && e.alive())
        .map(|e| e.id)
        .collect();
    for id in units {
        forms::reconcile_flight(ctx, state, id);
        forms::reconcile_weapon(ctx.catalog(), state, id);
        let e = state.entities.get(id).expect("unit");
        let stats = Stats::pools(ctx.catalog(), e, crate::stats::research(state, e.owner));
        let e = state.entities.get_mut(id).expect("unit");
        if let Some(hp) = &mut e.hp {
            *hp = (*hp).min(stats.max_hp);
        }
        let held = e
            .unit
            .as_ref()
            .is_some_and(|u| u.contained.is_some() || u.release.is_some());
        if e.ready_tick > tick || held {
            continue;
        }
        let Some(hp) = e.hp else {
            continue;
        };
        let u = e.unit.as_mut().expect("unit");
        let mut hp = hp;
        if stats.health_regen < 0.0 {
            // A health drain takes health down to 1, never lower.
            u.regeneration +=
                crate::math::add_half_floor(-stats.health_regen * 1000.0).max(0.0) as u32;
            hp = hp.saturating_sub(u.regeneration / POINT).max(1).min(hp);
            u.regeneration %= POINT;
            e.hp = Some(hp);
            continue;
        }
        if hp < stats.max_hp {
            u.regeneration +=
                crate::math::add_half_floor(stats.health_regen * 1000.0).max(0.0) as u32;
            hp = stats.max_hp.min(hp + u.regeneration / POINT);
            u.regeneration %= POINT;
        }
        if hp == stats.max_hp {
            u.regeneration = 0;
        }
        e.hp = Some(hp);
    }
}

/// Mana regeneration of one caster pass. Reserved mana still occupies pool capacity:
/// regeneration cannot top up a refund.
pub fn regenerate_mana(
    state: &mut State,
    id: EntityId,
    active: bool,
    max_mana: u32,
    mana_regen: f64,
) {
    if !active {
        return;
    }
    let regen = crate::math::add_half_floor(mana_regen * 1000.0) as u32;
    let c = state
        .entities
        .get_mut(id)
        .and_then(|e| e.caster.as_mut())
        .expect("caster");
    let limit = max_mana.saturating_sub(c.escrow());
    c.regeneration += regen;
    let amount = c.regeneration / POINT;
    c.regeneration %= POINT;
    c.mana = limit.min(c.mana + amount);
    if c.mana == limit {
        c.regeneration = 0;
    }
}
