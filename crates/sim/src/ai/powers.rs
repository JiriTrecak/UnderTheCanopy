//! Abilities and items for AI players (old `abilityActions` in `ai/tactics.ts` with the
//! scoring of `abilities/ai.ts`): what its units are doing with spells and items, hero
//! skill learning, and which spell to cast at what.
//!
//! Scoring is the ability runtime's (`abilities::ai`), which autocast and camp casters
//! share: the release program is predicted in order on copies of the units the player
//! observes. For the player AI every operation chooses its recipients from the units as
//! the earlier operations left them; the old scorer did that only for operations with a
//! query and chose everyone else from the units as they were when the cast began, so a
//! later operation was judged against a world the earlier ones had already changed
//! (docs/decisions.md D27).

use super::{
    Beat,
    frame::{Frame, Known},
    geography::{Pt, dist, round},
};
use crate::{
    abilities::{
        self, Caster,
        actor::{self, Actor, Side},
        cast, library,
    },
    action::{Action, CastTarget, PlainPoint},
    catalog::Def,
    entity::{Entity, EntityId, Milli},
    orders::Order,
};
use canopy_content::abilities::{AiIntent, Control, TargetingKind};

/// A hero's carried items as its player knows them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Gear {
    /// Item definition per slot.
    pub slots: Vec<Option<Def>>,
    /// First tick each slot's active use is ready again.
    pub ready: Vec<u32>,
    pub mana: u32,
    /// Ticks at which its abilities come off cooldown.
    pub cooldowns: Vec<u32>,
}

/// Whether an own unit is casting: a cast whose preparation has begun.
pub fn casting(f: &Frame, e: &Entity) -> bool {
    e.caster
        .as_ref()
        .and_then(|c| c.pending.as_ref())
        .is_some_and(|p| p.start_tick <= f.tick)
}

/// Whether an own unit is stunned.
pub fn stunned(f: &Frame, e: &Entity) -> bool {
    abilities::statuses::stunned(f.catalog(), e)
}

/// An own hero's carried items, when it can carry any.
pub fn gear(f: &Frame, hero: &Known) -> Option<Gear> {
    let e = f.own_entity(hero)?;
    let equipment = e.equipment.as_ref().filter(|q| !q.slots.is_empty())?;
    let caster = e.caster.as_deref();
    Some(Gear {
        slots: equipment.slots.clone(),
        ready: (0..equipment.slots.len())
            .map(|i| {
                equipment
                    .runtime
                    .get(i)
                    .and_then(Option::as_ref)
                    .map_or(0, |r| r.ready_tick)
            })
            .collect(),
        mana: caster.map_or(0, |c| c.mana),
        cooldowns: caster.map_or_else(Vec::new, |c| c.cooldowns.values().copied().collect()),
    })
}

/// The item an own unit's current order picks up.
pub fn pickup_target(f: &Frame, e: &Known) -> Option<u32> {
    match f.order(e)? {
        Order::Pickup { target } => Some(target.0),
        _ => None,
    }
}

/// A unit as the scorer sees it, from what its player knows: an enemy's mana is private,
/// so it counts as full (as the old AI read the missing value).
fn observed(f: &Frame, k: &Known) -> Option<Actor> {
    let e = f.input.state.entities.get(EntityId(k.id))?;
    let mut a = actor::of(&f.input.spells.senses, f.input.state, e);
    if k.owner != f.me {
        a.mana = a.max_mana;
    }
    Some(a)
}

/// Learning and casting for every own caster, in id order, before anything else claims
/// the units (old `abilityActions`).
pub fn ability_actions(b: &mut Beat) {
    let f = b.f;
    let catalog = f.catalog();
    // What the player observes: its own living units and buildings and the hostiles in
    // sight.
    let mut seen: Vec<&Known> = f
        .own
        .iter()
        .chain(&f.hostiles)
        .map(|&i| f.at(i))
        .filter(|k| !k.remembered && k.hp.is_some_and(|hp| hp > 0))
        .collect();
    seen.sort_by_key(|k| k.id);
    seen.dedup_by_key(|k| k.id);
    let mut actors: Option<Vec<Actor>> = None;
    for &i in &f.own {
        let k = f.at(i);
        let Some(e) = f.own_entity(k) else {
            continue;
        };
        let (Some(caster_state), Some(policy)) =
            (e.caster.as_deref(), catalog.spells.caster(e.definition))
        else {
            continue;
        };
        if caster_state.pending.is_some() || caster_state.weapon_order.is_some() || stunned(f, e) {
            continue;
        }
        let level = f.stats(k).map_or(1, |s| s.level);
        let rank_of = |index: usize| caster_state.ranks.get(index).copied().unwrap_or(0);
        // Learn through the ordinary command: breadth first (an ability not yet known,
        // the one unlocked latest first, so an ultimate comes as soon as it may), then
        // newly unlocked ranks, then the order the hero lists its abilities in; no ability
        // names in the planner. A learn-only binding (one without a command, as an attribute
        // bonus) takes a point only when no other binding's next rank is learnable.
        let declared = f.def(k).behaviors.abilities.as_ref();
        let learn_only = |d: &library::BindingDecl| {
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
        let learn = policy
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
            });
        if spent < level
            && let Some((_, d, _)) = learn
            && b.emit(
                Action::LearnAbility {
                    actor: k.id,
                    ability: d.id.clone(),
                },
                "Learn an available hero ability",
            )
        {
            continue;
        }
        let actors =
            actors.get_or_insert_with(|| seen.iter().filter_map(|k| observed(f, k)).collect());
        cast_one(b, k, e, caster_state, actors);
    }
}

/// Casts the first useful AI-controlled spell of one caster; true when one was issued.
fn cast_one(
    b: &mut Beat,
    k: &Known,
    entity: &Entity,
    caster_state: &Caster,
    observed: &[Actor],
) -> bool {
    let f = b.f;
    let spells = f.input.spells;
    let state = f.input.state;
    let Some(me) = observed.iter().find(|a| a.id.0 == k.id) else {
        return false;
    };
    let side = |t: &Actor| {
        if f.get(t.id.0).is_some_and(|k| k.hostile == Some(true)) {
            Side::Enemy
        } else {
            Side::Ally
        }
    };
    let here = Pt::of(me.position, None);
    // Abilities learned later (an ultimate) are tried first: a cheaper spell cast first
    // would spend the mana the strongest one needs.
    let unlocked_at = |d: &library::BindingDecl| {
        d.learning
            .as_ref()
            .and_then(|l| l.first().copied())
            .unwrap_or(0)
    };
    // The hero's own bindings and its items' uses (D207), each cast by its binding id.
    let mut order: Vec<(u8, String, u8, &library::BindingDecl)> =
        abilities::bound::all(f.catalog(), entity)
            .into_iter()
            .map(|x| {
                let id = x.slot.map_or_else(
                    || x.decl.id.clone(),
                    |slot| abilities::bound::item_binding(usize::from(slot)),
                );
                (x.index, id, x.rank, x.decl)
            })
            .collect();
    order.sort_by(|a, b| unlocked_at(b.3).cmp(&unlocked_at(a.3)).then(a.0.cmp(&b.0)));
    // An ultimate (unlocked latest, past the first level) that is learned and ready but
    // short of mana keeps its cost: cheaper spells wait rather than spend it.
    let ultimate = order.first().map_or(0, |(.., d)| unlocked_at(d)).max(2);
    let mut reserve = 0u32;
    // Hero play (D219) weighs enemy heroes above creeps and keeps ultimates for heroes.
    let hero_play = super::bots::hero_only(f);
    // A retreating hero (OpenHyperAI) casts at enemies only to stop a chaser right on it.
    let retreating = hero_play
        && b.s
            .heroes
            .plans
            .iter()
            .any(|p| p.hero == k.id && p.mode == super::bots::Mode::Retreat && p.desire > 500);
    let chased = observed.iter().any(|t| {
        t.unit
            && f.get(t.id.0)
                .is_some_and(|x| x.hostile == Some(true) && f.def(x).is_hero())
            && abilities::actor::within(t.position, me.position, 4000)
    });
    for (_, binding, rank, d) in order {
        let Some(ai) = d.ai.as_ref().filter(|_| d.allows(Control::Ai)) else {
            continue;
        };
        let spell = spells.ability(d.ability);
        if library::passive(spell) || spell.autocast.is_some() {
            continue;
        }
        let cost = library::value(spell, rank, &spell.cast.cost.amount).max(0) as u32;
        let cooling = caster_state
            .cooldowns
            .get(&d.ability)
            .is_some_and(|&t| t > f.tick);
        if rank > 0 && !cooling && caster_state.mana < cost && unlocked_at(d) >= ultimate {
            reserve = reserve.max(cost);
        }
        if rank == 0 || cooling || caster_state.mana < cost + reserve {
            continue;
        }
        if retreating
            && !chased
            && ai.preference == canopy_content::abilities::AiPreference::Enemy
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
                .any(|i| i.source.0 == k.id && i.ability == d.ability)
        {
            if let Some(radius) = ai.threat_radius {
                let reach = i64::from(radius + radius / 2) * 1000;
                let near = observed.iter().any(|t| {
                    t.unit
                        && f.get(t.id.0).is_some_and(|k| k.hostile == Some(true))
                        && abilities::actor::within(t.position, me.position, reach)
                });
                if !near
                    && b.emit(
                        cast_action(k.id, &binding, cast::Aim::Unit(me.id)),
                        "Lower a toggled stance with no enemy near",
                    )
                {
                    return true;
                }
            }
            continue;
        }
        let range = library::value(spell, rank, &spell.targeting.range) as f64;
        if let Some(intent) = ai.intent.filter(|&i| i != AiIntent::Utility) {
            let size = f.geo.size;
            // An escape lands on known open ground.
            let usable = |x: i32, y: i32| {
                intent != AiIntent::Escape || {
                    let cell = y as u32 * size + x as u32;
                    f.land(cell) && !f.blocked(cell)
                }
            };
            let aims = abilities::ai::player_strategic(
                spells, state, intent, d.ability, rank, me, observed, &usable,
            );
            if let Some(&aim) = aims.first()
                && b.emit(
                    cast_action(k.id, &binding, aim),
                    "Use a declared tactical ability",
                )
            {
                return true;
            }
            continue;
        }
        let corpses = abilities::corpses::visible(spells, state, me);
        let own = binding == d.id;
        let focus = if hero_play {
            abilities::ai::Focus {
                heroes: 3.0,
                heroes_only: own && unlocked_at(d) >= ultimate,
            }
        } else {
            abilities::ai::Focus::default()
        };
        let score_with = |aim: &abilities::program::Aim, focus: abilities::ai::Focus| {
            abilities::ai::player_score(
                spells,
                state,
                me,
                d.ability,
                rank,
                aim,
                observed,
                ai.preference,
                &corpses,
                ai.threat_radius,
                focus,
            )
        };
        let score = |aim: &abilities::program::Aim| score_with(aim, focus);
        let t = &spell.targeting;
        let pool: Vec<&Actor> = if t.kind == TargetingKind::Caster {
            vec![me]
        } else {
            observed.iter().collect()
        };
        let mut candidates: Vec<(u32, Milli, f64)> = pool
            .into_iter()
            .filter(|e| {
                let s = side(e);
                (t.kind == TargetingKind::Point
                    || (cast::matches_target(spell, e, me, s) && cast::accepts(spell, e, s)))
                    && (e.unit || t.include_buildings == Some(true))
                    && (e.id != me.id || t.allow_self || t.kind == TargetingKind::Caster)
                    && dist(Pt::of(e.position, None), here) <= range
                    && (t.kind == TargetingKind::Caster || s.is(&t.relations))
            })
            .map(|e| {
                let (aim, at) = match t.kind {
                    TargetingKind::Point => {
                        let p = Milli {
                            x: round(e.x()) as i32 * 1000,
                            y: round(e.y()) as i32 * 1000,
                        };
                        (abilities::program::Aim::Point(p), p)
                    }
                    _ => (
                        abilities::program::Aim::Unit(Box::new(e.clone())),
                        e.position,
                    ),
                };
                (e.id.0, at, score(&aim))
            })
            .filter(|c| c.2 > 0.0)
            .collect();
        if t.kind == TargetingKind::Point {
            for (id, point) in abilities::ai::corpse_points(spell, &corpses) {
                let p = Pt::of(point, None);
                if dist(p, here) > range || !f.geo.inside(p) || (t.visible && !f.visible(p)) {
                    continue;
                }
                let value = score(&abilities::program::Aim::Point(point));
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
        if hero_play
            && own
            && cost > 0
            && ai.preference == canopy_content::abilities::AiPreference::Enemy
        {
            let aim = if t.kind == TargetingKind::Point {
                abilities::program::Aim::Point(at)
            } else {
                match observed.iter().find(|a| a.id.0 == id) {
                    Some(a) => abilities::program::Aim::Unit(Box::new(a.clone())),
                    None => continue,
                }
            };
            let only = abilities::ai::Focus {
                heroes: 1.0,
                heroes_only: true,
            };
            let left = u64::from(caster_state.mana.saturating_sub(cost));
            if score_with(&aim, only) <= 0.0
                && (left * 100 < u64::from(me.max_mana) * 39 || retreating)
            {
                continue;
            }
        }
        let (aim, reason) = if t.kind == TargetingKind::Point {
            (
                cast::Aim::Point(Milli {
                    x: round(f64::from(at.x) / 1000.0) as i32 * 1000,
                    y: round(f64::from(at.y) / 1000.0) as i32 * 1000,
                }),
                "Cast a declared ability at a visible useful area",
            )
        } else {
            (
                cast::Aim::Unit(EntityId(id)),
                "Cast a declared ability on a visible useful target",
            )
        };
        if b.emit(cast_action(k.id, &binding, aim), reason) {
            return true;
        }
    }
    false
}

fn cast_action(actor: u32, binding: &str, aim: cast::Aim) -> Action {
    Action::CastAbility {
        actor,
        binding: binding.to_string(),
        target: match aim {
            cast::Aim::Unit(id) => CastTarget::Unit { entity: id.0 },
            cast::Aim::Point(p) => CastTarget::Point {
                position: PlainPoint {
                    x: (p.x / 1000).max(0) as u32,
                    y: (p.y / 1000).max(0) as u32,
                },
            },
        },
    }
}
