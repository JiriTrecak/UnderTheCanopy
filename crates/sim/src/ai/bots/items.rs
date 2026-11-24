//! Items (the generic rules of OpenHyperAI's `item_purchase_generic`, with this game's
//! shops): equipment that suits the hero (damage and attack for fighters, mana and cooldowns
//! for casters; see [`item_worth`]) from a shop in reach, or from a home shop with a stash
//! wherever it stands, the courier carrying it; with no slot free it sells its weakest item
//! at a shop in reach for one worth twice as much. Consumables as OpenHyperAI buys them: a
//! healing one in the laning phase when low far from home with none carried; a teleport
//! kept at hand from the second minute; the support's ward when it carries none and has
//! room. A core values travel (equipment that teleports) double past the early game. Walking to a shop is a mode of its own, wanted
//! little and only with no enemy near. Hiring at a tavern without a hero stays as it was.

use super::{Bot, Ctx, Mode, Want, laning_phase, near};
use crate::{
    action::Action,
    ai::{
        Beat,
        frame::{Frame, Known},
        geography::dist,
        tactics::item_value,
    },
    catalog::Def,
};
use canopy_content::{game::Kind, items::ItemEffect, placement::Owner};

/// A hero with a free slot and the price walks to a shop this near (cells).
const SHOP_REACH: f64 = 36.0;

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
                .filter(|s| s.stock > 0 && !s.ware.hidden)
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

/// What a hero holding `slots` pays for `ware` at `shop`, and whether it has room for it: an
/// item with a recipe is bought whole, the parts it holds going into it (D208).
fn price_for(
    f: &Frame,
    shop: &Known,
    ware: Def,
    slots: &[Option<Def>],
) -> Option<(Vec<(canopy_content::Id, u32)>, bool)> {
    let e = f
        .input
        .state
        .entities
        .get(crate::entity::EntityId(shop.id))?;
    let stalls = e.shop.as_ref()?;
    let catalog = f.catalog();
    let price_of = |d: Def| {
        let id = catalog.id(d);
        stalls
            .stalls
            .iter()
            .find(|s| &s.ware.item == id)
            .map(|s| s.ware.price.clone())
    };
    let room = slots.contains(&None);
    if let Some(whole) = crate::items::shop::whole(catalog, slots, ware, &price_of) {
        let price = whole
            .price
            .into_iter()
            .map(|c| (c.item, c.amount))
            .collect();
        return Some((price, room || !whole.used.is_empty()));
    }
    price(f, shop, ware).map(|p| (p, room))
}

fn affordable(f: &Frame, price: &[(canopy_content::Id, u32)]) -> bool {
    price
        .iter()
        .all(|(item, amount)| f.balance(item.as_str()) >= *amount)
}

/// The player's net worth (OpenHyperAI's): the goods it holds and its hero's items at their
/// listed price.
pub fn worth(f: &Frame, hero: &Known) -> u32 {
    let goods: u32 = f.bank.iter().map(|(_, n)| *n).sum();
    let known = shops(f);
    let items: u32 = super::super::powers::gear(f, hero).map_or(0, |g| {
        g.slots
            .iter()
            .flatten()
            .map(|&d| listed(f, &known, d))
            .sum()
    });
    goods + items
}

/// Hires a hero at the nearest known shop that hires them, walking a unit there first.
pub fn hire(b: &mut Beat) {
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
        super::go(b, buyer, tavern.p, false, "Walk to the tavern");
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
        Owner::Player(p) => usize::from(p),
        Owner::Nobody => 0,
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

/// Sends an idle courier off with what waits in the stash (D214): any own unit whose
/// ability carries a courier's round.
pub fn courier(b: &mut Beat) {
    let f = b.f;
    if f.input
        .state
        .stashes
        .get(&f.me)
        .is_none_or(|s| s.is_empty())
    {
        return;
    }
    let spells = f.input.spells;
    for &i in &f.own {
        let k = f.at(i);
        let Some(e) = f.own_entity(k) else {
            continue;
        };
        if f.def(k).is_hero() || f.order(k).is_some() || f.casting(k) {
            continue;
        }
        let Some(policy) = f.catalog().spells.caster(e.definition) else {
            continue;
        };
        let round = policy.bindings.iter().find(|d| {
            d.allows(canopy_content::abilities::Control::Ai)
                && spells
                    .ability(d.ability)
                    .on_release
                    .iter()
                    .flat_map(canopy_content::abilities::Operation::effects)
                    .any(|x| matches!(x, canopy_content::abilities::Effect::Courier(_)))
        });
        let Some(d) = round else {
            continue;
        };
        if e.caster
            .as_deref()
            .is_some_and(|c| c.cooldowns.get(&d.ability).is_some_and(|&t| t > f.tick))
        {
            continue;
        }
        b.emit(
            Action::CastAbility {
                actor: k.id,
                binding: d.id.clone(),
                target: crate::action::CastTarget::Unit { entity: k.id },
            },
            "Send the courier with the stash",
        );
    }
}

/// How well `item` suits a hero: its stats weighed for a fighter (damage, attack speed,
/// life steal, attack range) or a caster (mana, its regeneration, cooldowns, spell life
/// steal), as a factor of about 0.6 to 1.5; 1 for an item without stats.
fn fit(f: &Frame, item: Def, caster: bool) -> f64 {
    let Some(ItemEffect::Equipment {
        damage,
        armor,
        max_hp,
        modifiers,
        ..
    }) = &f.definition(item).item_effect
    else {
        return 1.0;
    };
    let m = modifiers.clone().unwrap_or_default();
    let n = |v: Option<i32>| f64::from(v.unwrap_or(0).max(0));
    let u = |v: Option<u32>| f64::from(v.unwrap_or(0));
    let x = |v: Option<f64>| v.unwrap_or(0.0).max(0.0);
    let fighter = f64::from(*damage) * 8.0
        + n(m.damage) * 8.0
        + n(m.attack_speed_permille) * 0.5
        + n(m.damage_permille) * 0.5
        + u(m.lifesteal_permille) * 0.5
        + x(m.attack_range) * 20.0;
    let spells = u(m.max_mana) * 0.5
        + x(m.mana_regen_per_second) * 40.0
        + u(m.cooldown_reduction_permille)
        + u(m.spell_lifesteal_permille) * 0.5
        + x(m.cast_range) * 10.0;
    let both = f64::from(*max_hp)
        + u(m.max_hp)
        + (f64::from(*armor) + n(m.armor)) * 20.0
        + x(m.health_regen_per_second) * 30.0
        + n(m.move_speed_permille);
    let (a, c) = if caster { (0.5, 1.5) } else { (1.5, 0.5) };
    (both + fighter * a + spells * c + 1.0) / (both + fighter + spells + 1.0)
}

/// What equipment is worth to a hero: its stats' value, or (for worth beyond flat stats:
/// modifiers, abilities, a map's own attributes) half its price, whichever is more, times
/// how well it suits the hero ([`fit`]).
fn item_worth(f: &Frame, item: Def, price: u32, caster: bool) -> f64 {
    let equipment = matches!(
        f.definition(item).item_effect,
        Some(ItemEffect::Equipment { .. })
    );
    let value = item_value(f, Some(item));
    if !equipment {
        return value;
    }
    value.max(f64::from(price) * 0.5) * fit(f, item, caster)
}

/// What `item` is worth to a hero holding `held`: its own worth, less for a second of one
/// already held, more for a part of a recipe (D198), the more of it the hero holds.
fn wanted(f: &Frame, held: &[Def], item: Def, value: &dyn Fn(Def) -> f64) -> f64 {
    let mut out = value(item);
    if held.contains(&item) {
        out *= 0.3;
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
        out = out.max(value(*result) * share * again);
    }
    out
}

/// The listed price of `item` at any known shop, in its total goods.
fn listed(f: &Frame, shops: &[(&Known, Vec<Def>)], item: Def) -> u32 {
    shops
        .iter()
        .find_map(|(s, _)| price(f, s, item))
        .map_or(0, |p| p.iter().map(|(_, n)| *n).sum())
}

/// Whether a hero lives by its spells: its mana pool is large for its health.
fn caster(f: &Frame, hero: &Known) -> bool {
    f.stats(hero)
        .is_some_and(|s| u64::from(s.max_mana) * 10 >= u64::from(s.max_hp) * 6)
}

/// Whether `item` is a ward: its use places sight on the ground.
fn is_ward(f: &Frame, item: Def) -> bool {
    let Some(ItemEffect::Consumable {
        abilities: Some(list),
        ..
    }) = &f.definition(item).item_effect
    else {
        return false;
    };
    let spells = f.input.spells;
    list.iter().any(|id| {
        f.catalog().spells.find(id.as_str()).is_some_and(|a| {
            spells
                .ability(a)
                .on_release
                .iter()
                .flat_map(canopy_content::abilities::Operation::effects)
                .any(|e| matches!(e, canopy_content::abilities::Effect::Vision(_)))
        })
    })
}

/// Whether `item` heals when used (a consumable with health in it).
fn heals(f: &Frame, item: Def) -> bool {
    let Some(ItemEffect::Consumable {
        abilities: Some(list),
        ..
    }) = &f.definition(item).item_effect
    else {
        return false;
    };
    let spells = f.input.spells;
    list.iter().any(|id| {
        f.catalog().spells.find(id.as_str()).is_some_and(|a| {
            spells
                .ability(a)
                .on_release
                .iter()
                .flat_map(canopy_content::abilities::Operation::effects)
                .any(|e| matches!(e, canopy_content::abilities::Effect::Heal(_)))
        })
    })
}

/// A purchase: the shop, the ware, whether there is room for it (else the weakest slot to
/// sell first), and whether it sells to the hero where it stands.
struct Pick<'f, 'a> {
    shop: &'f Known<'a>,
    ware: Def,
    sell: Option<usize>,
    here: bool,
}

/// What `bot` would buy now, if anything.
fn pick<'f, 'a>(c: &Ctx<'_, 'f, 'a>, bot: &Bot) -> Option<Pick<'f, 'a>> {
    let f = c.f;
    let hero = bot.k;
    let gear = super::super::powers::gear(f, hero)?;
    let known = shops(f);
    let stashed: Vec<Def> = f
        .input
        .state
        .stashes
        .get(&f.me)
        .map(|s| s.iter().map(|x| x.item).collect())
        .unwrap_or_default();
    let mut held: Vec<Def> = gear.slots.iter().flatten().copied().collect();
    held.extend(&stashed);
    let is_caster = caster(f, hero);
    // A core wants travel (equipment that teleports) past the early game, as OpenHyperAI's
    // builds put boots of travel mid-game.
    // Teleporting items among the wares and held, found once.
    let mut teleporting: Vec<Def> = known
        .iter()
        .flat_map(|(_, wares)| wares.iter().copied())
        .chain(held.iter().copied())
        .filter(|&d| super::teleport::item_teleports(f, d))
        .collect();
    teleporting.sort_unstable();
    teleporting.dedup();
    let travels = held.iter().any(|d| {
        teleporting.contains(d)
            && matches!(
                f.definition(*d).item_effect,
                Some(ItemEffect::Equipment { .. })
            )
    });
    let value = |d: Def| {
        let boost = bot.core() && !super::early(f.tick) && !travels && teleporting.contains(&d);
        item_worth(f, d, listed(f, &known, d), is_caster) * if boost { 2.0 } else { 1.0 }
    };
    let free = gear.slots.iter().filter(|s| s.is_none()).count();
    let weakest = gear
        .slots
        .iter()
        .enumerate()
        .filter_map(|(i, s)| s.map(|d| (i, value(d))))
        .min_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)));
    // Whether a shop sells to the hero where it stands: in range, or a home shop with a
    // stash it has room in.
    let home_shop = |s: &Known| {
        f.def(s)
            .shop
            .as_ref()
            .and_then(|x| x.stash)
            .is_some_and(|slots| stashed.len() < slots as usize && free > stashed.len())
    };
    let near_shop = |s: &Known| {
        let range = f.def(s).shop.as_ref().map_or(0.0, |x| x.range);
        let across = f
            .def(s)
            .footprint
            .as_ref()
            .map_or(0.0, |fp| f64::from(fp.width.max(fp.depth)) / 2.0);
        dist(hero.p, s.p) <= range + across
    };
    // Consumables first, as OpenHyperAI buys them.
    let ward_wanted = bot.support
        && f.tick > super::ticks(60)
        && free >= 2
        && !held.iter().any(|&d| is_ward(f, d));
    let heal_wanted = laning_phase(f.tick, bot.worth)
        && bot.level < 6
        && bot.hp < 0.5
        && free >= 1
        && bot.from_home(c.p) > super::far(c.p, 2000.0)
        && !held.iter().any(|&d| heals(f, d));
    // Full, it would sell for something much better wherever that is sold.
    let reach = |s: &Known| dist(s.p, hero.p) <= SHOP_REACH || home_shop(s) || free == 0;
    // One teleport kept at hand (OpenHyperAI's scroll), bought again after use.
    let tp_wanted =
        f.tick > super::ticks(90) && free >= 1 && !held.iter().any(|d| teleporting.contains(d));
    let consumable_tp = |f: &Frame, d: Def| {
        super::teleport::item_teleports(f, d)
            && matches!(
                f.definition(d).item_effect,
                Some(ItemEffect::Consumable { .. })
            )
    };
    for (wants, test) in [
        (heal_wanted, heals as fn(&Frame, Def) -> bool),
        (tp_wanted, consumable_tp),
        (ward_wanted, is_ward),
    ] {
        if !wants {
            continue;
        }
        let found = known
            .iter()
            .filter(|(s, _)| reach(s))
            .flat_map(|(s, wares)| wares.iter().map(move |&w| (*s, w)))
            .filter(|&(_, w)| test(f, w))
            .filter(|&(s, w)| price(f, s, w).is_some_and(|p| affordable(f, &p)))
            .min_by(|a, b| {
                listed(f, &known, a.1)
                    .cmp(&listed(f, &known, b.1))
                    .then(a.0.id.cmp(&b.0.id))
                    .then(a.1.0.cmp(&b.1.0))
            });
        if let Some((s, w)) = found {
            return Some(Pick {
                shop: s,
                ware: w,
                sell: None,
                here: near_shop(s) || home_shop(s),
            });
        }
    }
    let best = known
        .iter()
        .filter(|(s, _)| reach(s))
        .flat_map(|(s, wares)| wares.iter().map(move |&w| (*s, w)))
        .filter(|&(_, w)| {
            let d = f.definition(w);
            d.kind == Kind::Item && matches!(d.item_effect, Some(ItemEffect::Equipment { .. }))
        })
        .filter_map(|(s, w)| {
            let (p, room) = price_for(f, s, w, &gear.slots)?;
            // Without room, only worth selling for (below).
            (affordable(f, &p) && (room || free == 0)).then_some((s, w, room))
        })
        .map(|(s, w, room)| (s, w, room, wanted(f, &held, w, &value)))
        .filter(|&(_, _, _, v)| v > 0.0)
        .max_by(|a, b| {
            a.3.total_cmp(&b.3)
                .then(b.0.id.cmp(&a.0.id))
                .then(b.1.0.cmp(&a.1.0))
        });
    let (shop, ware, room, value_of) = best?;
    let low = weakest.map_or(0.0, |w| w.1);
    if !room {
        // Full: sell the weakest item at a shop in reach for one worth twice as much.
        // Away from every shop it walks to the nearest (OpenHyperAI goes home to buy).
        let (slot, _) = weakest?;
        if value_of < low * 2.0 {
            return None;
        }
        let here = known.iter().find(|(s, _)| near_shop(s));
        let seller = here.or_else(|| {
            known.iter().min_by(|a, b| {
                dist(a.0.p, hero.p)
                    .total_cmp(&dist(b.0.p, hero.p))
                    .then(a.0.id.cmp(&b.0.id))
            })
        })?;
        return Some(Pick {
            shop: seller.0,
            ware,
            sell: Some(slot),
            here: here.is_some(),
        });
    }
    // With few slots left, only what clearly beats the weakest item held.
    if free <= 2 && weakest.is_some() && value_of < low * 1.3 {
        return None;
    }
    Some(Pick {
        shop,
        ware,
        sell: None,
        here: near_shop(shop) || home_shop(shop),
    })
}

/// Walking to a shop: wanted a little, with no enemy hero near.
pub fn desire(c: &Ctx, bot: &Bot) -> Option<Want> {
    let p = c.p;
    if p.foes_near(bot.k.p, near(1600.0) + 6.0).count() > 0 || bot.hp < 0.5 {
        return None;
    }
    let x = pick(c, bot)?;
    if x.here {
        return None;
    }
    // A trip to sell for an upgrade is worth more than one to fill a slot.
    let d = if x.sell.is_some() { 450 } else { 300 };
    Some(Want::new(Mode::Shop, d).on(x.shop.id))
}

pub fn think(b: &mut Beat, c: &Ctx, bot: &Bot, _want: Want) {
    let Some(x) = pick(c, bot) else {
        return;
    };
    if let Some(slot) = x.sell
        && x.here
    {
        b.emit(
            Action::DropItem {
                actor: bot.k.id,
                slot: slot as u32,
                position: None,
                target: Some(x.shop.id),
                to_slot: None,
            },
            "Sell the weakest item for a better one",
        );
        return;
    }
    if !x.here {
        super::go(b, bot.k, x.shop.p, false, "Walk to the shop");
    }
}

/// Buys what `bot` wants where it stands (in a shop's range, or through the home shop's
/// stash): the shop acts, the hero's step is not spent. At a shop it first sells its
/// weakest item for a much better one, with no enemy hero near.
pub fn buy_here(b: &mut Beat, c: &Ctx, bot: &Bot) {
    let Some(x) = pick(c, bot) else {
        return;
    };
    if !x.here {
        return;
    }
    if let Some(slot) = x.sell {
        if c.p.foes_near(bot.k.p, near(1600.0)).count() == 0 {
            b.emit(
                Action::DropItem {
                    actor: bot.k.id,
                    slot: slot as u32,
                    position: None,
                    target: Some(x.shop.id),
                    to_slot: None,
                },
                "Sell the weakest item for a better one",
            );
        }
        return;
    }
    b.emit(
        Action::Produce {
            actor: x.shop.id,
            definition: c.f.catalog().id(x.ware).clone(),
        },
        "Buy what suits the hero",
    );
}
