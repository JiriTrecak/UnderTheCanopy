//! The one decision of a computer-controlled caster: which ability a hero learns next, and
//! which spell or item use a unit casts at what. Skirmish players ask it through what their
//! player knows ([`crate::ai::powers`]); neutrals and the mission's computer players through
//! what their units see ([`super::ai::ambient`]). Autocast is a unit's own behaviour, not a
//! decision, and stays apart.
//!
//! Spells are tried in the order a hero unlocks them, latest first, so an ultimate's mana is
//! not spent on cheaper spells; each is aimed where the release program, predicted in order
//! on copies of the units the caster's side sees, does the most good (D27).

use super::{
    Ctx,
    actor::{Actor, Side},
    cast, library,
    library::BindingDecl,
};
use crate::{
    catalog::Catalog,
    entity::{Entity, Milli},
    math::round_half_up,
    state::State,
};
use canopy_content::abilities::{AiIntent, AiPreference, Control, TargetingKind};

/// The binding `e`, at `level`, learns next: breadth first (an ability not yet known, the
/// one unlocked latest first, so an ultimate comes as soon as it may), then newly unlocked
/// ranks, then the order the hero lists its abilities in; no ability names. A learn-only
/// binding (one without a command, as an attribute bonus) takes a point only when no other
/// binding's next rank is learnable. `None` without a point to spend.
pub fn next_to_learn<'a>(catalog: &'a Catalog, e: &Entity, level: u32) -> Option<&'a BindingDecl> {
    let caster = e.caster.as_deref()?;
    let policy = catalog.spells.caster(e.definition)?;
    let rank_of = |index: usize| caster.ranks.get(index).copied().unwrap_or(0);
    let declared = catalog.get(e.definition).behaviors.abilities.as_ref();
    let learn_only = |d: &BindingDecl| {
        declared
            .and_then(|a| a.bindings.iter().find(|x| x.id == d.id))
            .is_some_and(|x| x.command.is_none())
    };
    let spent: u32 = policy
        .bindings
        .iter()
        .enumerate()
        .map(|(index, d)| u32::from(rank_of(index).saturating_sub(d.initial_rank)))
        .sum();
    if spent >= level {
        return None;
    }
    policy
        .bindings
        .iter()
        .enumerate()
        .filter_map(|(index, d)| {
            let required = *d.learning.as_ref()?.get(usize::from(rank_of(index)))?;
            (d.allows(Control::Ai) && required <= level).then_some((index, d, required))
        })
        .min_by(|a, b| {
            learn_only(a.1)
                .cmp(&learn_only(b.1))
                .then((rank_of(b.0) == 0).cmp(&(rank_of(a.0) == 0)))
                .then(b.2.cmp(&a.2))
                .then(rank_of(a.0).cmp(&rank_of(b.0)))
                .then(a.0.cmp(&b.0))
        })
        .map(|(_, d, _)| d)
}

/// How a computer seat sees the field while one of its casters decides.
pub struct Seat<'s> {
    /// The units its side sees, as it knows them (an enemy's mana counts as full).
    pub observed: &'s [Actor],
    /// Whether a seen unit is hostile to the caster.
    pub hostile: &'s dyn Fn(&Actor) -> bool,
    /// Whether a cell is ground an escape may land on.
    pub open: &'s dyn Fn(i32, i32) -> bool,
    /// Whether a point may be aimed at (inside the map, in sight for a spell that needs it).
    pub aimable: &'s dyn Fn(Milli, bool) -> bool,
    /// The bindings it thinks about now (a neutral's whose interval is due).
    pub due: &'s dyn Fn(&BindingDecl) -> bool,
    /// Hero play (D219): enemy heroes weigh above creeps, ultimates wait for heroes, and a
    /// hero spends little mana on creeps.
    pub hero_play: Option<HeroPlay>,
}

/// What hero play adds to a hero's decision.
#[derive(Debug, Clone, Copy)]
pub struct HeroPlay {
    /// Retreating: it casts at enemies only to stop a hero chasing it.
    pub retreating: bool,
}

/// A cast to make: the binding (an item's use as `item-<slot>`), its aim and why.
#[derive(Debug, Clone)]
pub struct Choice {
    pub binding: String,
    pub aim: cast::Aim,
    pub reason: &'static str,
}

/// What `entity` (`me` as its seat sees it) casts now, if anything: the first useful
/// AI-controlled spell or item use, in the order above, that `accept` takes (a player's
/// command limits may refuse one, and the next is tried).
pub fn choose(
    ctx: &Ctx,
    state: &State,
    entity: &Entity,
    me: &Actor,
    seat: &Seat,
    accept: &mut dyn FnMut(&Choice) -> bool,
) -> Option<Choice> {
    let catalog = ctx.catalog();
    let caster = entity.caster.as_deref()?;
    let tick = state.tick;
    let side = |t: &Actor| {
        if (seat.hostile)(t) {
            Side::Enemy
        } else {
            Side::Ally
        }
    };
    let unlocked_at = |d: &BindingDecl| {
        d.learning
            .as_ref()
            .and_then(|l| l.first().copied())
            .unwrap_or(0)
    };
    // The unit's own bindings and its items' uses (D207), each cast by its binding id.
    let mut order: Vec<(u8, String, u8, &BindingDecl)> = super::bound::all(catalog, entity)
        .into_iter()
        .map(|x| {
            let id = x.slot.map_or_else(
                || x.decl.id.clone(),
                |slot| super::bound::item_binding(usize::from(slot)),
            );
            (x.index, id, x.rank, x.decl)
        })
        .collect();
    order.sort_by(|a, b| unlocked_at(b.3).cmp(&unlocked_at(a.3)).then(a.0.cmp(&b.0)));
    // An ultimate (unlocked latest, past the first level) that is learned and ready but
    // short of mana keeps its cost: cheaper spells wait rather than spend it.
    let ultimate = order.first().map_or(0, |(.., d)| unlocked_at(d)).max(2);
    let mut reserve = 0u32;
    let chased = seat.observed.iter().any(|t| {
        t.unit && t.hero && (seat.hostile)(t) && super::actor::within(t.position, me.position, 4000)
    });
    let corpses = super::corpses::visible(ctx, state, me);
    for (_, binding, rank, d) in order {
        let Some(ai) = d.ai.as_ref().filter(|_| d.allows(Control::Ai)) else {
            continue;
        };
        let spell = ctx.ability(d.ability);
        if library::passive(spell) || spell.autocast.is_some() || !(seat.due)(d) {
            continue;
        }
        let cost = library::value(spell, rank, &spell.cast.cost.amount).max(0) as u32;
        let cooling = caster.cooldowns.get(&d.ability).is_some_and(|&t| t > tick);
        if rank > 0 && !cooling && caster.mana < cost && unlocked_at(d) >= ultimate {
            reserve = reserve.max(cost);
        }
        if rank == 0 || cooling || caster.mana < cost + reserve {
            continue;
        }
        let retreating = seat.hero_play.is_some_and(|h| h.retreating);
        if retreating
            && !chased
            && ai.preference == AiPreference::Enemy
            && ai.intent.is_none_or(|i| i != AiIntent::Escape)
        {
            continue;
        }
        // An active toggle stays on while the fight is near; a stance with a declared
        // threat radius (a locked shield wall, a slowing barrier) comes down without one.
        if spell.persistent.as_ref().is_some_and(|p| p.toggle)
            && state
                .abilities
                .instances
                .iter()
                .any(|i| i.source == entity.id && i.ability == d.ability)
        {
            if let Some(radius) = ai.threat_radius {
                let reach = i64::from(radius + radius / 2) * 1000;
                let near = seat.observed.iter().any(|t| {
                    t.unit
                        && (seat.hostile)(t)
                        && super::actor::within(t.position, me.position, reach)
                });
                let choice = Choice {
                    binding,
                    aim: cast::Aim::Unit(me.id),
                    reason: "Lower a toggled stance with no enemy near",
                };
                if !near && accept(&choice) {
                    return Some(choice);
                }
            }
            continue;
        }
        let range = library::value(spell, rank, &spell.targeting.range) as f64;
        if let Some(intent) = ai.intent.filter(|&i| i != AiIntent::Utility) {
            let usable = |x: i32, y: i32| intent != AiIntent::Escape || (seat.open)(x, y);
            let aims = super::ai::player_strategic(
                ctx,
                state,
                intent,
                d.ability,
                rank,
                me,
                seat.observed,
                &usable,
            );
            if let Some(&aim) = aims.first() {
                let choice = Choice {
                    binding,
                    aim,
                    reason: "Use a declared tactical ability",
                };
                if accept(&choice) {
                    return Some(choice);
                }
            }
            continue;
        }
        let own = binding == d.id;
        let focus = match seat.hero_play {
            Some(_) => super::ai::Focus {
                heroes: 3.0,
                heroes_only: own && unlocked_at(d) >= ultimate,
            },
            None => super::ai::Focus::default(),
        };
        let score_with = |aim: &super::program::Aim, focus: super::ai::Focus| {
            super::ai::player_score(
                ctx,
                state,
                me,
                d.ability,
                rank,
                aim,
                seat.observed,
                ai.preference,
                &corpses,
                ai.threat_radius,
                focus,
            )
        };
        let t = &spell.targeting;
        let pool: Vec<&Actor> = if t.kind == TargetingKind::Caster {
            vec![me]
        } else {
            seat.observed.iter().collect()
        };
        let here = me.position;
        let within_range = |p: Milli| {
            let (dx, dy) = (
                f64::from(p.x - here.x) / 1000.0,
                f64::from(p.y - here.y) / 1000.0,
            );
            (dx * dx + dy * dy).sqrt() <= range
        };
        let mut candidates: Vec<(u32, Milli, f64)> = pool
            .into_iter()
            .filter(|e| {
                let s = side(e);
                (t.kind == TargetingKind::Point
                    || (cast::matches_target(spell, e, me, s) && cast::accepts(spell, e, s)))
                    && (e.unit || t.include_buildings == Some(true))
                    && (e.id != me.id || t.allow_self || t.kind == TargetingKind::Caster)
                    && within_range(e.position)
                    && (t.kind == TargetingKind::Caster || s.is(&t.relations))
            })
            .map(|e| {
                let (aim, at) = match t.kind {
                    TargetingKind::Point => {
                        let p = Milli {
                            x: round_half_up(e.x()) as i32 * 1000,
                            y: round_half_up(e.y()) as i32 * 1000,
                        };
                        (super::program::Aim::Point(p), p)
                    }
                    _ => (super::program::Aim::Unit(Box::new(e.clone())), e.position),
                };
                (e.id.0, at, score_with(&aim, focus))
            })
            .filter(|c| c.2 > 0.0)
            .collect();
        if t.kind == TargetingKind::Point {
            for (id, point) in super::ai::corpse_points(spell, &corpses) {
                if !within_range(point) || !(seat.aimable)(point, t.visible) {
                    continue;
                }
                let value = score_with(&super::program::Aim::Point(point), focus);
                if value > 0.0 {
                    candidates.push((id.0, point, value));
                }
            }
        }
        candidates.sort_by(|a, b| b.2.total_cmp(&a.2).then(a.0.cmp(&b.0)));
        let Some(&(id, at, _)) = candidates.first() else {
            continue;
        };
        // In hero play a spell of its own that reaches no enemy hero (farming creeps) is
        // cast only while 39% of the mana pool stays after it (OpenHyperAI's
        // `IsAllowedToSpam`); a retreating hero spends nothing on creeps.
        if seat.hero_play.is_some() && own && cost > 0 && ai.preference == AiPreference::Enemy {
            let aim = if t.kind == TargetingKind::Point {
                super::program::Aim::Point(at)
            } else {
                match seat.observed.iter().find(|a| a.id.0 == id) {
                    Some(a) => super::program::Aim::Unit(Box::new(a.clone())),
                    None => continue,
                }
            };
            let only = super::ai::Focus {
                heroes: 1.0,
                heroes_only: true,
            };
            let left = u64::from(caster.mana.saturating_sub(cost));
            if score_with(&aim, only) <= 0.0
                && (left * 100 < u64::from(me.max_mana) * 39 || retreating)
            {
                continue;
            }
        }
        let choice = if t.kind == TargetingKind::Point {
            Choice {
                binding,
                aim: cast::Aim::Point(Milli {
                    x: round_half_up(f64::from(at.x) / 1000.0) as i32 * 1000,
                    y: round_half_up(f64::from(at.y) / 1000.0) as i32 * 1000,
                }),
                reason: "Cast a declared ability at a visible useful area",
            }
        } else {
            Choice {
                binding,
                aim: cast::Aim::Unit(crate::entity::EntityId(id)),
                reason: "Cast a declared ability on a visible useful target",
            }
        };
        if accept(&choice) {
            return Some(choice);
        }
    }
    None
}
