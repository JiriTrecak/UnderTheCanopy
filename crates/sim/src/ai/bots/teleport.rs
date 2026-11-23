//! Teleports (OpenHyperAI's `item_tpscroll` consideration in `ability_item_usage_generic`):
//! a carried use that teleports the hero to a friendly unit or building far away (a map's
//! scroll or travel boots: found by the ability's shape, never by name).
//!
//! After the decision picks a mode, the mode gives a goal: the structure it defends, the
//! front it pushes, the ally whose fight it joins, the lane it ganks, its lane or farm after
//! healing, the fountain when it retreats far from it, a shop it walks to. When that goal is
//! far (OpenHyperAI's 5500 units, scaled to the map) it teleports to the friendly unit or
//! building nearest the goal that the use may target, if the landing saves most of the walk.
//! Never with an enemy hero near it or hitting it lately, by an enemy tower, onto an enemy
//! hero, with the use cooling down or short of mana; never to a fight or a push where
//! allies already outnumber the enemy. A channel is cancelled (refunded) when an enemy hero
//! comes near or hits it.

use super::{Bot, Ctx, Mode, Want, far, near};
use crate::{
    abilities,
    action::{Action, CastTarget},
    ai::{
        Beat,
        frame::{Frame, Known},
        geography::{Pt, dist},
    },
};
use canopy_content::abilities::{Ability, Anchor, Effect, Operation, TargetingKind};
use canopy_content::conditions::Subject;

/// Whether `spell` teleports its caster to the friendly unit or building it targets.
pub fn teleports(spell: &Ability) -> bool {
    spell.targeting.kind == TargetingKind::Unit
        && spell
            .on_release
            .iter()
            .flat_map(Operation::effects)
            .any(|e| {
                matches!(e, Effect::Teleport(t)
                if t.target == Subject::Caster && t.destination == Anchor::Target)
            })
}

/// A teleport the hero carries and may use now.
struct Use<'a> {
    slot: usize,
    spell: &'a Ability,
}

/// The ready teleport the hero carries, the quickest to channel.
fn ready<'a>(f: &Frame<'a>, hero: &Known) -> Option<Use<'a>> {
    let e = f.own_entity(hero)?;
    let caster = e.caster.as_deref();
    let mana = caster.map_or(0, |c| c.mana);
    let gear = super::super::powers::gear(f, hero)?;
    let spells = f.input.spells;
    abilities::bound::all(f.catalog(), e)
        .into_iter()
        .filter_map(|x| {
            let slot = usize::from(x.slot?);
            let spell = spells.ability(x.decl.ability);
            if !teleports(spell) {
                return None;
            }
            let rank = x.rank.max(1);
            let cost =
                abilities::library::value(spell, rank, &spell.cast.cost.amount).max(0) as u32;
            let cooling = caster.is_some_and(|c| {
                c.cooldowns
                    .get(&x.decl.ability)
                    .is_some_and(|&t| t > f.tick)
            }) || gear.ready.get(slot).is_some_and(|&t| t > f.tick);
            (!cooling && mana >= cost).then_some(Use { slot, spell })
        })
        .min_by_key(|u| (u.spell.cast.prepare_ticks, u.slot))
}

/// Whether the use may land on `k`: its target filter (buildings only, no heroes).
fn may_target(f: &Frame, spell: &Ability, k: &Known) -> bool {
    let building = f.def(k).kind == canopy_content::game::Kind::Building;
    let t = &spell.targeting;
    if building && t.include_buildings != Some(true) {
        return false;
    }
    match &t.filter {
        Some(filter) => {
            filter.buildings.is_none_or(|b| b == building)
                && (building || filter.heroes.is_none_or(|h| h == f.def(k).is_hero()))
        }
        None => true,
    }
}

/// The goal of the mode `want` won with, and whether the side's group there matters (a
/// fight, a defence, a push: not when allies already outnumber the enemy there).
fn goal(c: &Ctx, bot: &Bot, want: Want) -> Option<(Pt, bool)> {
    let (f, p) = (c.f, c.p);
    let front = |lane: u8| {
        let l = &p.lanes[usize::from(lane)];
        l.front().map(|s| l.at(s))
    };
    match want.mode {
        Mode::Retreat if want.desire > 500 && bot.level >= 3 => Some((p.heal_at, false)),
        Mode::Shop => f.get(want.target).map(|k| (k.p, false)),
        Mode::Defend if want.desire > 500 => want.at.map(|at| (at, true)),
        Mode::Push if want.desire > 500 => front(want.target as u8).map(|at| (at, true)),
        Mode::Attack => want.at.map(|at| (at, true)),
        Mode::Roam => want.at.map(|at| (at, true)),
        Mode::Laning => front(bot.lane).map(|at| (at, false)),
        Mode::Farm => want.at.map(|at| (at, false)),
        _ => None,
    }
}

/// Teleports `bot` toward its mode's far goal when that is worth it; true when it did.
pub fn consider(b: &mut Beat, c: &Ctx, bot: &Bot, want: Want) -> bool {
    let (f, p) = (c.f, c.p);
    let here = bot.k.p;
    let Some((to, group)) = goal(c, bot, want) else {
        return false;
    };
    let walk = dist(here, to);
    if walk <= far(p, 5500.0) {
        return false;
    }
    // Safe to channel: no enemy hero near or hitting it, no enemy tower over it.
    if p.foes_near(here, near(1600.0)).count() > 0
        || bot.hit_by_hero(f.tick, 3)
        || p.foe_towers
            .iter()
            .any(|t| dist(t.k.p, here) <= t.reach + near(888.0) - 12.0)
    {
        return false;
    }
    // Not into a defence already lost: the structure nearly down, outnumbered there.
    if want.mode == Mode::Defend
        && let Some(k) = f.get(want.target)
        && super::picture::share(f, k) < 0.3
        && p.foes_near(to, near(1600.0)).count() > p.allies_near(to, near(1600.0)).count() + 1
    {
        return false;
    }
    // Enough allies there already.
    if group
        && p.allies_near(to, near(1600.0))
            .filter(|a| a.k.id != bot.k.id)
            .count()
            > p.foes_near(to, near(1600.0)).count()
    {
        return false;
    }
    let Some(tp) = ready(f, bot.k) else {
        return false;
    };
    let landing = p
        .ally_structures
        .iter()
        .copied()
        .chain(p.ally_creeps.iter().map(|x| x.k))
        .chain(p.allies.iter().map(|h| h.k))
        .filter(|k| k.id != bot.k.id && k.alive() && may_target(f, tp.spell, k))
        .filter(|k| p.foes_near(k.p, near(1200.0)).count() == 0)
        .filter(|k| {
            p.foe_towers
                .iter()
                .all(|t| t.k.remembered || dist(t.k.p, k.p) > t.reach)
        })
        .min_by(|a, b| {
            dist(a.p, to)
                .total_cmp(&dist(b.p, to))
                .then(a.id.cmp(&b.id))
        });
    let Some(dest) = landing else {
        return false;
    };
    // The landing must save most of the walk.
    if dist(dest.p, to) + far(p, 1500.0) > walk * 0.5 {
        return false;
    }
    b.emit(
        Action::CastAbility {
            actor: bot.k.id,
            binding: abilities::bound::item_binding(tp.slot),
            target: CastTarget::Unit { entity: dest.id },
        },
        "Teleport toward the goal",
    )
}

/// A hero channelling a teleport stops it (refunded) when an enemy hero comes near or hits
/// it.
pub fn guard(b: &mut Beat, p: &super::picture::Picture, s: &super::HeroPlay, hero: &Known) {
    let f = b.f;
    let Some(pending) = f
        .own_entity(hero)
        .and_then(|e| e.caster.as_deref())
        .and_then(|c| c.pending.as_ref())
    else {
        return;
    };
    if !teleports(f.input.spells.ability(pending.ability)) || pending.release_tick <= f.tick {
        return;
    }
    let hit = s
        .watch
        .iter()
        .find(|w| w.id == hero.id)
        .is_some_and(|w| w.by_hero > 0 && w.by_hero + super::ticks(1) >= f.tick);
    if hit || p.foes_near(hero.p, near(1000.0)).count() > 0 {
        let away = super::offset(hero.p, p.heal_at, 4.0);
        b.emit(
            Action::Move {
                actors: vec![hero.id],
                destination: f.geo.cell_point(away),
                attack_move: Some(false),
                append: None,
            },
            "Break off the teleport",
        );
    }
}

/// Whether `item` carries a teleport use.
pub fn item_teleports(f: &Frame, item: crate::catalog::Def) -> bool {
    use canopy_content::items::ItemEffect;
    let list = match &f.definition(item).item_effect {
        Some(ItemEffect::Consumable {
            abilities: Some(list),
            ..
        })
        | Some(ItemEffect::Equipment {
            abilities: Some(list),
            ..
        }) => list,
        _ => return false,
    };
    list.iter().any(|id| {
        f.catalog()
            .spells
            .find(id.as_str())
            .is_some_and(|a| teleports(f.input.spells.ability(a)))
    })
}
