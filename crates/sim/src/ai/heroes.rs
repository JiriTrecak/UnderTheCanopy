//! Hero play (D198): a computer player with neither workers nor buildings (a hero map's
//! seat: a selector, or only its hero) plays its heroes instead of a colony. Simple by
//! design, enough to test a map before anyone plays it:
//!
//! - **Hire**: without a hero, a unit of its own walks to the nearest known shop that hires
//!   heroes and hires one the roster admits, chosen from the player and the match seed.
//! - **Heal**: a hero under a third of its health walks home (its start) and waits there
//!   until nearly whole.
//! - **Power-ups**: a hero walks to an item taken on pickup (a map's rune) within reach.
//! - **Shop**: a hero buys the most valuable equipment it can afford from a shop within
//!   reach, while it has a free slot: a recipe's part is worth its share of the recipe, a
//!   second of what it holds less.
//! - **Push**: otherwise each hero joins its lane: allied units (its team's, not its own)
//!   sorted into lanes by their bearing from home toward the enemy (left, middle, right),
//!   the hero's lane by its player; it attack-moves to the lane's foremost allied unit.
//!   With no allies out, it holds at home.
//!
//! Learning, casting, potions and pickups stay with the skirmish AI's [`super::powers`]
//! and [`super::tactics::hero_actions`]. Everything here is plain arithmetic (D4).

use super::{
    Beat,
    frame::{Frame, Known},
    geography::{Pt, dist},
    tactics::item_value,
};
use crate::{action::Action, catalog::Def};
use canopy_content::game::Kind;
use serde::{Deserialize, Serialize};

/// A hero below this share of its health goes home.
const RETREAT_BELOW: f64 = 0.33;
/// It stays home until this share.
const HEALED_AT: f64 = 0.9;
/// A hero with a free slot and the price walks to a shop this near (cells).
const SHOP_REACH: f64 = 36.0;
/// A hero walks to a power-up (a rune) this near (cells).
const POWER_UP_REACH: f64 = 40.0;
/// An order is given again once its goal is this far from where it should be (cells).
const DRIFT: f64 = 6.0;
/// tan(25°): allies within this bearing of the line toward the enemy are the middle lane.
const MIDDLE: f64 = 0.466;

/// What hero play remembers (saved with the AI's memory).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HeroPlay {
    /// Where the player started, in cells.
    pub home: Option<(f64, f64)>,
    /// Heroes on their way home to heal, by id.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub healing: Vec<u32>,
}

/// Whether `f`'s player plays its heroes: it has neither workers nor buildings.
pub fn hero_only(f: &Frame) -> bool {
    f.workers.is_empty() && f.buildings.is_empty() && !f.own.is_empty()
}

/// One decision of hero play.
pub fn play(b: &mut Beat) {
    let f = b.f;
    let home = match b.s.heroes.home {
        Some((x, y)) => Pt::new(x, y),
        None => {
            // The start nearest its first units.
            let first = f.own.first().map(|&i| f.at(i).p).unwrap_or_default();
            let start = f
                .geo
                .starts
                .iter()
                .copied()
                .min_by(|a, b| dist(*a, first).total_cmp(&dist(*b, first)))
                .unwrap_or(first);
            b.s.heroes.home = Some((start.x, start.y));
            start
        }
    };
    let heroes: Vec<&Known> = f
        .own
        .iter()
        .map(|&i| f.at(i))
        .filter(|k| k.unit && k.alive() && f.def(k).is_hero())
        .collect();
    if heroes.is_empty() && f.fallen.is_empty() {
        hire(b);
        return;
    }
    let enemy = enemy_home(f, home);
    for hero in heroes {
        if f.casting(hero) || f.stunned(hero) {
            continue;
        }
        let share = f64::from(hero.hp.unwrap_or(0)) / f64::from(f.max_hp(hero).max(1));
        let healing = b.s.heroes.healing.contains(&hero.id);
        if share < RETREAT_BELOW || healing && share < HEALED_AT {
            if !healing {
                b.s.heroes.healing.push(hero.id);
            }
            go(b, hero, home, false, "Fall back home to heal");
            continue;
        }
        b.s.heroes.healing.retain(|&h| h != hero.id);
        if power_up(b, hero) {
            continue;
        }
        if shop(b, hero) {
            continue;
        }
        let lane = lane_of(f, home, enemy);
        match front(f, home, enemy, lane) {
            Some(at) => go(b, hero, at, true, "Push the lane with the allied wave"),
            None => go(b, hero, home, true, "Wait at home for the next wave"),
        }
    }
}

/// The enemy's home: the start farthest from ours.
fn enemy_home(f: &Frame, home: Pt) -> Pt {
    f.geo
        .starts
        .iter()
        .copied()
        .max_by(|a, b| dist(*a, home).total_cmp(&dist(*b, home)))
        .unwrap_or(home)
}

/// The player's lane: 0 middle, 1 left, 2 right, by its seat.
fn lane_of(f: &Frame, _home: Pt, _enemy: Pt) -> u8 {
    match f.me {
        canopy_content::placement::Owner::Player(p) => p % 3,
        canopy_content::placement::Owner::Nobody => 0,
    }
}

/// Which lane a point lies in, seen from home toward the enemy.
fn lane_at(home: Pt, enemy: Pt, p: Pt) -> u8 {
    let (ax, ay) = (enemy.x - home.x, enemy.y - home.y);
    let (px, py) = (p.x - home.x, p.y - home.y);
    let along = ax * px + ay * py;
    let across = ax * py - ay * px;
    if across.abs() <= MIDDLE * along.abs() {
        0
    } else if across > 0.0 {
        1
    } else {
        2
    }
}

/// The foremost allied unit (its team's, not the player's own) in `lane`: the one
/// furthest along from home toward the enemy.
fn front(f: &Frame, home: Pt, enemy: Pt, lane: u8) -> Option<Pt> {
    let (ax, ay) = (enemy.x - home.x, enemy.y - home.y);
    f.all
        .iter()
        .filter(|k| {
            k.unit
                && !k.remembered
                && k.alive()
                && k.owner != f.me
                && k.owner != canopy_content::placement::Owner::Nobody
                && k.hostile == Some(false)
                && !f.def(k).is_hero()
                && f.def(k).behaviors.combat.is_some()
                && lane_at(home, enemy, k.p) == lane
        })
        .map(|k| (ax * (k.p.x - home.x) + ay * (k.p.y - home.y), k.p, k.id))
        .max_by(|a, b| a.0.total_cmp(&b.0).then(b.2.cmp(&a.2)))
        .map(|(_, p, _)| p)
}

/// Orders `hero` to `to` unless it is already headed there.
fn go(b: &mut Beat, hero: &Known, to: Pt, attack_move: bool, why: &str) {
    let f = b.f;
    let headed = match f.order(hero) {
        Some(crate::orders::Order::Move { destination, .. }) => {
            let d = Pt::new(f64::from(destination.x), f64::from(destination.y));
            dist(d, to) <= DRIFT
        }
        _ => false,
    };
    if headed || dist(hero.p, to) <= 2.0 {
        return;
    }
    b.emit(
        Action::Move {
            actors: vec![hero.id],
            destination: f.geo.cell_point(to),
            attack_move: Some(attack_move),
            append: None,
        },
        why,
    );
}

/// Known shops: their entity and the wares they sell.
fn shops<'f, 'a>(f: &'f Frame<'a>) -> Vec<(&'f Known<'a>, Vec<Def>)> {
    f.all
        .iter()
        .filter(|k| !k.remembered && k.alive())
        .filter_map(|k| {
            let shop = f.input.state.entities.get(crate::entity::EntityId(k.id))?;
            let stalls = &shop.shop.as_ref()?.stalls;
            let wares = stalls
                .iter()
                .filter(|s| s.stock > 0)
                .filter_map(|s| f.find(s.ware.item.as_str()))
                .collect();
            Some((k, wares))
        })
        .collect()
}

/// The price of `ware` at `shop`, if it sells it.
fn price(f: &Frame, shop: &Known, ware: Def) -> Option<Vec<(canopy_content::Id, u32)>> {
    let e = f
        .input
        .state
        .entities
        .get(crate::entity::EntityId(shop.id))?;
    let id = f.catalog().id(ware);
    e.shop
        .as_ref()?
        .stalls
        .iter()
        .find(|s| &s.ware.item == id)
        .map(|s| {
            s.ware
                .price
                .iter()
                .map(|c| (c.item.clone(), c.amount))
                .collect()
        })
}

fn affordable(f: &Frame, price: &[(canopy_content::Id, u32)]) -> bool {
    price
        .iter()
        .all(|(item, amount)| f.balance(item.as_str()) >= *amount)
}

/// Hires a hero at the nearest known shop that hires them, walking a unit there first.
fn hire(b: &mut Beat) {
    let f = b.f;
    let Some(&buyer) = f.own.first() else {
        return;
    };
    let buyer = f.at(buyer);
    let tavern = shops(f)
        .into_iter()
        .filter(|(_, wares)| wares.iter().any(|&w| f.definition(w).is_hero()))
        .min_by(|a, b| {
            dist(a.0.p, buyer.p)
                .total_cmp(&dist(b.0.p, buyer.p))
                .then(a.0.id.cmp(&b.0.id))
        });
    let Some((tavern, wares)) = tavern else {
        return;
    };
    let range = f.def(tavern).shop.as_ref().map_or(0.0, |s| s.range);
    let across = f
        .def(tavern)
        .footprint
        .as_ref()
        .map_or(0.0, |fp| f64::from(fp.width.max(fp.depth)) / 2.0);
    if dist(buyer.p, tavern.p) > range + across {
        go(b, buyer, tavern.p, false, "Walk to the tavern");
        return;
    }
    let heroes: Vec<Def> = wares
        .into_iter()
        .filter(|&w| f.definition(w).is_hero() && f.definition(w).kind == Kind::Unit)
        .filter(|&w| price(f, tavern, w).is_some_and(|p| affordable(f, &p)))
        .collect();
    if heroes.is_empty() {
        return;
    }
    let seat = match f.me {
        canopy_content::placement::Owner::Player(p) => usize::from(p),
        canopy_content::placement::Owner::Nobody => 0,
    };
    let pick = heroes[(seat * 7 + b.s.placement_cursor as usize) % heroes.len()];
    b.emit(
        Action::Produce {
            actor: tavern.id,
            definition: f.catalog().id(pick).clone(),
        },
        "Hire a hero",
    );
}

/// Walks a hero to a power-up lying within reach (an item taken on pickup, a map's rune):
/// true when it goes for one.
fn power_up(b: &mut Beat, hero: &Known) -> bool {
    let f = b.f;
    let target = f
        .all
        .iter()
        .filter(|k| k.item && !k.remembered && dist(k.p, hero.p) <= POWER_UP_REACH)
        .filter(|k| {
            matches!(
                f.catalog().items.get(k.def).map(|d| &d.effect),
                Some(canopy_content::items::ItemEffect::Consumable {
                    on_pickup: Some(true),
                    ..
                })
            )
        })
        .min_by(|a, b| {
            dist(a.p, hero.p)
                .total_cmp(&dist(b.p, hero.p))
                .then(a.id.cmp(&b.id))
        });
    let Some(target) = target else {
        return false;
    };
    if matches!(f.order(hero), Some(crate::orders::Order::Pickup { target: t }) if t.0 == target.id)
    {
        return true;
    }
    b.emit(
        Action::Pickup {
            actor: hero.id,
            target: target.id,
            append: None,
        },
        "Take the power-up",
    )
}

/// What `item` is worth to a hero holding `held`: its own value, less for a second of one
/// already held, more for a part of a recipe (D198), the more of it the hero holds.
fn wanted(f: &Frame, held: &[Def], item: Def) -> f64 {
    let mut value = item_value(f, Some(item));
    if held.contains(&item) {
        value *= 0.3;
    }
    let count = |list: &[Def], d: Def| list.iter().filter(|&&x| x == d).count();
    for (result, parts) in &f.catalog().items.recipes {
        // Only a copy the recipe still lacks brings it closer.
        if count(parts, item) <= count(held, item) {
            continue;
        }
        let mut free = held.to_vec();
        let have = parts
            .iter()
            .filter(|p| {
                free.iter()
                    .position(|h| h == *p)
                    .map(|i| free.swap_remove(i))
                    .is_some()
            })
            .count();
        let share = (have + 1) as f64 / parts.len() as f64;
        let again = if held.contains(result) { 0.3 } else { 1.0 };
        value = value.max(item_value(f, Some(*result)) * share * again);
    }
    value
}

/// Buys the most valuable affordable equipment from a shop within reach; true when it did
/// (or walks there).
fn shop(b: &mut Beat, hero: &Known) -> bool {
    let f = b.f;
    let Some(gear) = super::powers::gear(f, hero) else {
        return false;
    };
    if !gear.slots.contains(&None) {
        return false;
    }
    let held: Vec<Def> = gear.slots.iter().flatten().copied().collect();
    // Equipment whose worth lies beyond flat stats (modifiers, abilities, a map's own
    // attributes) is judged by its price; what is worth nothing is never bought.
    let worth = |s: &Known, w: Def| {
        let value = wanted(f, &held, w);
        let equipment = matches!(
            f.definition(w).item_effect,
            Some(canopy_content::items::ItemEffect::Equipment { .. })
        );
        if value > 0.0 || !equipment {
            return value;
        }
        price(f, s, w).map_or(0.0, |p| {
            p.iter().map(|(_, n)| f64::from(*n)).sum::<f64>() * 0.5
        })
    };
    let best = shops(f)
        .into_iter()
        .filter(|(s, _)| dist(s.p, hero.p) <= SHOP_REACH)
        .flat_map(|(s, wares)| wares.into_iter().map(move |w| (s, w)))
        .filter(|&(_, w)| {
            let d = f.definition(w);
            d.kind == Kind::Item && d.item_effect.is_some()
        })
        .filter(|&(s, w)| price(f, s, w).is_some_and(|p| affordable(f, &p)))
        .map(|(s, w)| (s, w, worth(s, w)))
        .filter(|&(_, _, value)| value > 0.0)
        .max_by(|a, b| {
            a.2.total_cmp(&b.2)
                .then(b.0.id.cmp(&a.0.id))
                .then(b.1.0.cmp(&a.1.0))
        })
        .map(|(s, w, _)| (s, w));
    let Some((shop, ware)) = best else {
        return false;
    };
    let range = f.def(shop).shop.as_ref().map_or(0.0, |s| s.range);
    let across = f
        .def(shop)
        .footprint
        .as_ref()
        .map_or(0.0, |fp| f64::from(fp.width.max(fp.depth)) / 2.0);
    if dist(hero.p, shop.p) > range + across {
        go(b, hero, shop.p, false, "Walk to the shop");
        return true;
    }
    b.emit(
        Action::Produce {
            actor: shop.id,
            definition: f.catalog().id(ware).clone(),
        },
        "Buy equipment",
    )
}
