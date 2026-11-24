//! The ability passes of the tick (old `AbilityRuntime.tick`, `ambient`, `resolve`,
//! `auras`, `SpellStatuses.tick` and the ability lines of `Game.tick`).

use super::{
    Ctx, actor, ai, cast, deliveries, library, orders, persistent,
    program::{self, Aim, Ops, Run},
    reactions, status_ops, summons, taunt, weapons, world_ops,
};
use crate::state::State;
use canopy_content::abilities::{Activation, Anchor, Operation};

/// Step 2: the ability lifecycle, cast orders, autocast and taunts.
pub fn begin(ctx: &mut Ctx, state: &mut State) {
    let _span = tracing::trace_span!("ability lifecycle").entered();
    lifecycle(ctx, state);
    orders::tick(ctx, state, true);
    ai::ambient(ctx, state);
    taunt::reconcile_all(ctx, state);
}

/// Statuses and links, auras, weapon orders, casts and mana (old `tick`).
pub fn lifecycle(ctx: &mut Ctx, state: &mut State) {
    world_ops::tick_containment(ctx, state);
    world_ops::tick_splits(ctx, state);
    let tick = state.tick;
    let alive_source = |state: &State, id| {
        state
            .entities
            .get(id)
            .is_some_and(crate::entity::Entity::alive)
    };
    let visions: Vec<bool> = state
        .knowledge
        .spells
        .iter()
        .map(|v| v.expires > tick && v.caster.is_none_or(|c| alive_source(state, c)))
        .collect();
    let mut keep = visions.into_iter();
    state
        .knowledge
        .spells
        .retain(|_| keep.next().unwrap_or(false));
    crate::combat::deaths::expire_corpses(&mut state.combat, tick);
    summons::tick(ctx, state);
    status_ops::tick(ctx, state);
    world_ops::tick_motions(ctx, state);
    freeze_cooldowns(ctx, state);
    if tick.is_multiple_of(40) {
        state.abilities.forget(tick);
    }
    {
        let _span = tracing::trace_span!("auras").entered();
        auras(ctx, state);
        innate(ctx, state);
    }
    weapons::tick(ctx, state);
    cast::tick_casters(ctx, state);
}

/// Step 6: cast orders whose casters arrived in range during movement.
pub fn after_movement(ctx: &mut Ctx, state: &mut State) {
    let _span = tracing::trace_span!("cast approach").entered();
    orders::tick(ctx, state, false);
}

/// Step 8: reactions, persistent pulses, deliveries, releases and channels, then taunts.
pub fn resolve(ctx: &mut Ctx, state: &mut State) {
    let _span = tracing::trace_span!("ability delivery").entered();
    {
        let _span = tracing::trace_span!("ability reactions").entered();
        reactions::resolve(ctx, state);
    }
    persistent::tick(ctx, state);
    deliveries::tick(ctx, state);
    cast::resolve_casters(ctx, state);
    taunt::reconcile_all(ctx, state);
}

/// Holders of a `freezeCooldowns` status keep every running cooldown where it is (D215).
fn freeze_cooldowns(ctx: &mut Ctx, state: &mut State) {
    let tick = state.tick;
    let catalog = ctx.catalog();
    let frozen: Vec<crate::entity::EntityId> = state
        .entities
        .iter()
        .filter(|e| e.caster.is_some() && !e.statuses.is_empty())
        .filter(|e| super::statuses::cooldowns_frozen(catalog, e, tick))
        .map(|e| e.id)
        .collect();
    for id in frozen {
        if let Some(c) = state.entities.get_mut(id).and_then(|e| e.caster.as_mut()) {
            for ready in c.cooldowns.values_mut() {
                if *ready > tick {
                    *ready += 1;
                }
            }
        }
    }
}

/// Whether an ability keeps innate statuses on its holder while learned (D215).
pub fn innate_ability(spell: &canopy_content::abilities::Ability) -> bool {
    spell.innate.as_ref().is_some_and(|i| !i.is_empty())
}

/// Innate statuses (D215): a learned ability's `innate` statuses stay on its holder at its
/// rank; they leave with the ability (an item dropped, a rank lost).
fn innate(ctx: &mut Ctx, state: &mut State) {
    let catalog = ctx.catalog();
    for id in cast::casters(state) {
        let Some(e) = state.entities.get(id) else {
            continue;
        };
        if !e.alive() || !actor::targetable(e) {
            continue;
        }
        let bound: Vec<(library::AbilityId, u8)> = super::bound::all(catalog, e)
            .iter()
            .filter(|b| b.rank > 0 && innate_ability(ctx.ability(b.decl.ability)))
            .map(|b| (b.decl.ability, b.rank))
            .collect();
        // Innate statuses of abilities it no longer has, or at another rank, go.
        let stale = |s: &super::Status| {
            let spell = ctx.ability(s.key.ability);
            s.source == id
                && !s.aura
                && spell
                    .innate
                    .iter()
                    .flatten()
                    .any(|x| x.id == catalog.spells.status(s.key).name)
                && !bound
                    .iter()
                    .any(|&(a, r)| a == s.key.ability && r == s.rank)
        };
        if e.statuses.iter().any(stale) {
            let e = state.entities.get_mut(id).expect("holder");
            e.statuses.retain(|s| !stale(s));
            status_ops::after_status_change(ctx, state, id, true);
        }
        for (ability, rank) in bound {
            let spell = ctx.ability(ability);
            let e = state.entities.get(id).expect("holder");
            let missing: Vec<Operation> = spell
                .innate
                .iter()
                .flatten()
                .filter(|x| {
                    let key = catalog.spells.status_named(ability, &x.id);
                    !e.statuses
                        .iter()
                        .any(|s| Some(s.key) == key && s.source == id && s.rank == rank)
                })
                .map(|x| {
                    Operation::Effect(canopy_content::abilities::Effect::Status(Box::new(
                        x.clone(),
                    )))
                })
                .collect();
            if missing.is_empty() || library::parameters(spell, rank).is_none() {
                continue;
            }
            let Some(h) = actor::get(&ctx.senses, state, id) else {
                break;
            };
            program::run(
                ctx,
                state,
                Run {
                    caster: h.clone(),
                    aim: Aim::Unit(Box::new(h)),
                    cast: 1,
                    ability,
                    rank,
                    power: 1000,
                    aura: false,
                    area_defaults: false,
                    operations: Ops::List(
                        missing.into_iter().map(std::borrow::Cow::Owned).collect(),
                    ),
                    origin_viewers: None,
                    visual_origin: None,
                    creation_grant: true,
                    item_charges: None,
                    origin: None,
                    carry: None,
                    live: None,
                },
            );
        }
    }
}

/// Passive auras (old `auras`): source and query statuses once per holder, then each unit
/// in radius; every aura status lasts one tick and is rebuilt.
fn auras(ctx: &mut Ctx, state: &mut State) {
    // Statuses move nobody: while only they are applied, positions taken once serve every
    // holder's search.
    let mut standing = deliveries::Standing::default();
    let still = |ops: &[&Operation]| {
        ops.iter().all(|op| match op {
            Operation::Effect(e) => matches!(e, canopy_content::abilities::Effect::Status(_)),
            Operation::Branch(b) => b
                .then
                .iter()
                .chain(&b.otherwise)
                .all(|e| matches!(e, canopy_content::abilities::Effect::Status(_))),
        })
    };
    for id in cast::casters(state) {
        let Some(e) = state.entities.get(id) else {
            continue;
        };
        let bound: Vec<(library::AbilityId, u8)> = super::bound::all(ctx.catalog(), e)
            .iter()
            .map(|b| (b.decl.ability, b.rank))
            .collect();
        if bound.is_empty() {
            continue;
        }
        let mut holder: Option<actor::Actor> = None;
        // The holder's current snapshot, while nothing has changed it since.
        let mut holder_now: Option<actor::Actor> = None;
        for &(ability, rank) in &bound {
            let spell = ctx.ability(ability);
            let Some(aura) = &spell.aura else {
                continue;
            };
            if rank == 0
                || spell.activation != Activation::Passive
                || library::parameters(spell, rank).is_none()
            {
                continue;
            }
            let h = match &holder {
                Some(h) => h.clone(),
                None => {
                    let Some(a) = actor::get(&ctx.senses, state, id) else {
                        break;
                    };
                    holder = Some(a.clone());
                    a
                }
            };
            if !h.alive || !h.targetable {
                break;
            }
            let once: Vec<&Operation> = spell
                .on_release
                .iter()
                .filter(|op| match op {
                    Operation::Effect(e) => e.target() == Anchor::Caster || e.query().is_some(),
                    Operation::Branch(_) => false,
                })
                .collect();
            if !once.is_empty() {
                run(
                    ctx,
                    state,
                    &h,
                    Aim::Unit(Box::new(h.clone())),
                    ability,
                    rank,
                    Ops::Picked(&once),
                    None,
                );
                holder_now = None;
                if !still(&once) {
                    standing.forget();
                }
            }
            let per: Vec<&Operation> = spell
                .on_release
                .iter()
                .filter(|op| match op {
                    Operation::Effect(e) => !(e.target() == Anchor::Caster || e.query().is_some()),
                    Operation::Branch(_) => true,
                })
                .collect();
            if per.is_empty() {
                continue;
            }
            let center = (h.x(), h.y());
            let moves = !still(&per);
            // While only statuses are applied, a run touches its own recipient alone: a
            // unit the aura has settled already stays settled until its turn, so it is
            // left out before its snapshot is taken.
            let settled = |t: crate::entity::EntityId| {
                !moves && status_ops::aura_settled(ctx, state, ability, rank, h.id, t, &per)
            };
            // (Checked in debug builds once the holder's runs are done.)
            let left: Vec<crate::entity::EntityId> = if cfg!(debug_assertions) {
                state
                    .entities
                    .iter()
                    .map(|e| e.id)
                    .filter(|&t| settled(t))
                    .collect()
            } else {
                Vec::new()
            };
            let near = deliveries::candidates_among(
                ctx,
                state,
                &h,
                spell,
                center,
                aura.radius,
                standing.of(state),
                settled,
            );
            for target in near {
                if aura.melee_only && !target.melee {
                    continue;
                }
                // A run that would change nothing is not made.
                if status_ops::aura_settled(ctx, state, ability, rank, h.id, target.id, &per) {
                    continue;
                }
                // A status run changes its own recipient alone: the snapshots of the
                // others, and the holder's unless it is the recipient, stay current.
                let live = (!moves).then(|| program::Live {
                    caster: holder_now
                        .get_or_insert_with(|| program::current(ctx, state, &h))
                        .clone(),
                    target: Some(target.clone()),
                });
                if moves || target.id == h.id {
                    holder_now = None;
                }
                run(
                    ctx,
                    state,
                    &h,
                    Aim::Unit(Box::new(target)),
                    ability,
                    rank,
                    Ops::Picked(&per),
                    live,
                );
                if moves {
                    standing.forget();
                }
            }
            debug_assert!(
                left.iter()
                    .all(|&t| status_ops::aura_settled(ctx, state, ability, rank, h.id, t, &per)),
                "an aura's run changed another recipient"
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn run(
    ctx: &mut Ctx,
    state: &mut State,
    holder: &actor::Actor,
    aim: Aim,
    ability: library::AbilityId,
    rank: u8,
    ops: Ops,
    live: Option<program::Live>,
) {
    program::run(
        ctx,
        state,
        Run {
            caster: holder.clone(),
            aim,
            cast: 1,
            ability,
            rank,
            power: 1000,
            aura: true,
            area_defaults: false,
            operations: ops,
            origin_viewers: None,
            visual_origin: None,
            creation_grant: false,
            item_charges: None,
            origin: None,
            carry: None,
            live,
        },
    );
}
