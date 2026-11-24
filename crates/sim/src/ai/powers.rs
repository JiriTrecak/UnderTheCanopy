//! Abilities and items for AI players (old `abilityActions` in `ai/tactics.ts`): what its
//! units are doing with spells and items, and the player's side of the one caster decision
//! ([`abilities::decide`], shared with neutrals and the mission's computer players): what
//! its player knows, and its commands' limits.

use super::{
    Beat,
    frame::{Frame, Known},
    geography::Pt,
};
use crate::{
    abilities::{
        self,
        actor::{self, Actor},
        cast,
    },
    action::{Action, CastTarget, PlainPoint},
    catalog::Def,
    entity::{Entity, EntityId, Milli},
    orders::Order,
};

/// A hero's carried items as its player knows them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Gear {
    /// Item definition per slot.
    pub slots: Vec<Option<Def>>,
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
    Some(Gear {
        slots: equipment.slots.clone(),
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
        let Some(caster_state) = e.caster.as_deref() else {
            continue;
        };
        if catalog.spells.caster(e.definition).is_none()
            || caster_state.pending.is_some()
            || caster_state.weapon_order.is_some()
            || stunned(f, e)
        {
            continue;
        }
        let level = f.stats(k).map_or(1, |s| s.level);
        if let Some(d) = abilities::decide::next_to_learn(catalog, e, level)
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
        cast_one(b, k, e, actors);
    }
}

/// Casts the first useful AI-controlled spell or item use of one caster, as the player
/// sees the field; true when one was issued.
fn cast_one(b: &mut Beat, k: &Known, entity: &Entity, observed: &[Actor]) -> bool {
    let f = b.f;
    let Some(me) = observed.iter().find(|a| a.id.0 == k.id) else {
        return false;
    };
    let hostile = |t: &Actor| f.get(t.id.0).is_some_and(|k| k.hostile == Some(true));
    let size = f.geo.size;
    // An escape lands on known open ground.
    let open = |x: i32, y: i32| {
        let cell = y as u32 * size + x as u32;
        f.land(cell) && !f.blocked(cell)
    };
    let aimable = |p: Milli, visible: bool| {
        let p = Pt::of(p, None);
        f.geo.inside(p) && (!visible || f.visible(p))
    };
    // Hero play (D219); a retreating hero (OpenHyperAI) casts at enemies only to stop a
    // chaser right on it.
    let hero_play = super::bots::hero_only(f).then(|| abilities::decide::HeroPlay {
        retreating: b
            .s
            .heroes
            .plans
            .iter()
            .any(|p| p.hero == k.id && p.mode == super::bots::Mode::Retreat && p.desire > 500),
    });
    let seat = abilities::decide::Seat {
        observed,
        hostile: &hostile,
        open: &open,
        aimable: &aimable,
        due: &|_| true,
        hero_play,
    };
    abilities::decide::choose(f.input.spells, f.input.state, entity, me, &seat, &mut |c| {
        b.emit(cast_action(k.id, &c.binding, c.aim), c.reason)
    })
    .is_some()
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
