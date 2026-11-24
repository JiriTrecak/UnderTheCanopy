//! Item charges and uses (old `itemEffects.ts`): an item's use is its ability (D207), or a
//! power-up's permanent bonus; charges are spent, stacked and regained (D213). Weapon
//! lifesteal and melee reflection answer every damaging blow.

use super::{Bonuses, ItemRuntime, equipment};
use crate::{
    abilities::{Ctx, actor},
    catalog::{Catalog, Def},
    entity::{Entity, EntityId},
    state::State,
    stats::Stats,
};
use canopy_content::items::{ChargeRules, ItemEffect};

/// The charge rules of the item in `slot` of `e` (D213).
fn rules_at(catalog: &Catalog, e: &Entity, slot: usize) -> Option<ChargeRules> {
    let d = e.equipment.as_ref()?.slots.get(slot).copied().flatten()?;
    catalog.items.get(d)?.effect.charge_rules()
}

/// The charges the item in `slot` holds (D213): its runtime's, else a new one's.
pub fn charges(catalog: &Catalog, e: &Entity, slot: usize) -> Option<u32> {
    let rules = rules_at(catalog, e, slot)?;
    let kept = e
        .equipment
        .as_ref()
        .and_then(|q| q.runtime.get(slot).cloned().flatten())
        .and_then(|r| r.charges);
    Some(kept.unwrap_or(rules.initial))
}

/// Whether the item in `slot` holds charges enough for its use (always, without charges).
pub fn charged_enough(catalog: &Catalog, e: &Entity, slot: usize) -> bool {
    let Some(rules) = rules_at(catalog, e, slot) else {
        return true;
    };
    let have = charges(catalog, e, slot).unwrap_or(0);
    if rules.all {
        have > 0
    } else {
        have >= rules.cost
    }
}

/// Adds `amount` charges to the item in `slot` (D213), up to its most; what it adds.
pub fn add_charges(catalog: &Catalog, e: &mut Entity, slot: usize, amount: u32) -> u32 {
    let Some(rules) = rules_at(catalog, e, slot) else {
        return 0;
    };
    let have = charges(catalog, e, slot).unwrap_or(0);
    let to = have
        .saturating_add(amount)
        .min(rules.max.unwrap_or(u32::MAX));
    let r = equipment(e).runtimes()[slot].get_or_insert_with(ItemRuntime::default);
    r.charges = Some(to);
    to.saturating_sub(have)
}

/// Another of `item` with `charges` joins one `hero` holds, when it stacks (D213): its
/// charges added to the first such slot. Whether it did.
pub fn stack_into(catalog: &Catalog, e: &mut Entity, item: Def, charges_in: Option<u32>) -> bool {
    let Some(rules) = catalog
        .items
        .get(item)
        .and_then(|d| d.effect.charge_rules())
    else {
        return false;
    };
    if !rules.stacks {
        return false;
    }
    let Some(slot) = e
        .equipment
        .as_ref()
        .and_then(|q| q.slots.iter().position(|s| *s == Some(item)))
    else {
        return false;
    };
    add_charges(catalog, e, slot, charges_in.unwrap_or(rules.initial));
    true
}

/// Charges coming back over time (D213: `regainTicks`), step 3.
pub fn regain(catalog: &Catalog, state: &mut State) {
    let tick = state.tick;
    for e in state.entities.iter_mut() {
        let Some(q) = e.equipment.as_ref() else {
            continue;
        };
        let due: Vec<(usize, ChargeRules)> = q
            .slots
            .iter()
            .enumerate()
            .filter_map(|(i, s)| {
                let r = catalog.items.get((*s)?)?.effect.charge_rules()?;
                r.regain_ticks.map(|_| (i, r))
            })
            .collect();
        for (slot, rules) in due {
            let every = rules.regain_ticks.expect("regains");
            let most = rules.max.unwrap_or(rules.initial);
            let have = charges(catalog, e, slot).unwrap_or(0);
            let r = equipment(e).runtimes()[slot].get_or_insert(ItemRuntime {
                charges: Some(have),
                regain_at: 0,
            });
            if have >= most {
                r.regain_at = 0;
                continue;
            }
            if r.regain_at == 0 {
                r.regain_at = tick + every;
            } else if tick >= r.regain_at {
                r.charges = Some(have + 1);
                r.regain_at = if have + 1 < most { tick + every } else { 0 };
            }
        }
    }
}

/// A permanent power-up (old `applyPowerup`).
pub fn power_up(ctx: &Ctx, state: &mut State, hero: EntityId, item: Def) -> bool {
    let catalog = ctx.catalog();
    let Some(e) = state.entities.get(hero) else {
        return false;
    };
    let permanent = match catalog.items.get(item).map(|d| &d.effect) {
        Some(ItemEffect::Consumable {
            permanent: Some(p), ..
        }) => p.clone(),
        _ => return false,
    };
    if !e.alive() || e.progression.is_none() {
        return false;
    }
    let e = state.entities.get_mut(hero).expect("hero");
    let b = equipment(e).bonuses.get_or_insert_with(Bonuses::default);
    b.max_hp += permanent.max_hp.unwrap_or(0);
    b.damage += permanent.damage.unwrap_or(0);
    b.armor += permanent.armor.unwrap_or(0);
    b.max_mana += permanent.max_mana.unwrap_or(0);
    let kept = &mut equipment(e).upgrades;
    for upgrade in permanent.upgrades.iter().flatten() {
        if !kept.contains(upgrade) {
            kept.push(upgrade.clone());
        }
    }
    let e = state.entities.get(hero).expect("hero");
    let stats = Stats::of(catalog, e, crate::stats::research(state, e.owner));
    let e = state.entities.get_mut(hero).expect("hero");
    if let Some(hp) = &mut e.hp {
        *hp = stats.max_hp.min(*hp + permanent.max_hp.unwrap_or(0));
    }
    if let Some(c) = &mut e.caster {
        c.mana = stats.max_mana.min(c.mana + permanent.max_mana.unwrap_or(0));
    }
    true
}

/// Uses the item in `slot` (old `ItemEffects.use`): its ability, cast at once on itself or
/// aimed by the player (the binding `item-<slot>`, D207), or a power-up's bonus.
pub fn use_item(
    ctx: &mut Ctx,
    state: &mut State,
    hero: EntityId,
    slot: usize,
) -> Result<(), &'static str> {
    const CANNOT: &str = "message.this-item-cannot-be-used";
    let catalog = ctx.catalog();
    let Some(e) = state.entities.get(hero) else {
        return Err(CANNOT);
    };
    let item = e
        .equipment
        .as_ref()
        .and_then(|q| q.slots.get(slot).copied().flatten());
    let Some(decl) = item.and_then(|item| catalog.items.get(item)) else {
        return Err(CANNOT);
    };
    let binding = crate::abilities::bound::item_binding(slot);
    if let Some(b) = crate::abilities::bound::find(catalog, e, &binding) {
        let ability = &catalog.content.abilities.abilities[usize::from(b.decl.ability.0)];
        if ability.targeting.kind != canopy_content::abilities::TargetingKind::Caster {
            return Err("message.choose-a-target");
        }
        return crate::abilities::cast::cast(
            ctx,
            state,
            hero,
            &binding,
            crate::abilities::cast::Aim::Unit(hero),
            canopy_content::abilities::Control::Player,
        );
    }
    let ItemEffect::Consumable {
        permanent: Some(_), ..
    } = &decl.effect
    else {
        return Err(CANNOT);
    };
    if !e.alive()
        || actor::illusion(e).is_some()
        || crate::abilities::statuses::stunned(catalog, e)
        || crate::abilities::statuses::item_blocked(catalog, e)
        || e.caster.as_ref().is_some_and(|c| c.pending.is_some())
    {
        return Err("message.cannot-use-items-while-busy-or");
    }
    if !power_up(ctx, state, hero, item.expect("item")) {
        return Err("message.only-a-hero-can-use-this");
    }
    consume(state, hero, slot);
    Ok(())
}

/// The item in `slot` gave a cast its ability (D207): it spends its use's charges.
pub fn spend(ctx: &Ctx, state: &mut State, hero: EntityId, slot: usize) {
    let catalog = ctx.catalog();
    let Some(rules) = state
        .entities
        .get(hero)
        .and_then(|e| rules_at(catalog, e, slot))
    else {
        return;
    };
    take_charges(
        catalog,
        state,
        hero,
        slot,
        (!rules.all).then_some(rules.cost),
    );
}

/// Takes `cost` charges from the item in `slot` (every one with `None`); a consumable is
/// gone with its last.
pub fn take_charges(
    catalog: &Catalog,
    state: &mut State,
    hero: EntityId,
    slot: usize,
    cost: Option<u32>,
) {
    let Some(e) = state.entities.get_mut(hero) else {
        return;
    };
    let Some(rules) = rules_at(catalog, e, slot) else {
        return;
    };
    let have = charges(catalog, e, slot).unwrap_or(0);
    let left = cost.map_or(0, |cost| have.saturating_sub(cost));
    equipment(e).runtimes()[slot]
        .get_or_insert_with(ItemRuntime::default)
        .charges = Some(left);
    if left == 0 && rules.consumed {
        consume(state, hero, slot);
    }
}

/// The slot of the first item `e` carries that gives `ability`.
pub fn slot_giving(
    catalog: &Catalog,
    e: &Entity,
    ability: crate::abilities::library::AbilityId,
) -> Option<usize> {
    e.equipment.as_ref()?.slots.iter().position(|s| {
        s.is_some_and(|d| catalog.spells.item(d).iter().any(|b| b.ability == ability))
    })
}

/// Empties a slot (old `consume`).
pub fn consume(state: &mut State, hero: EntityId, slot: usize) {
    if let Some(q) = state
        .entities
        .get_mut(hero)
        .and_then(|e| e.equipment.as_mut())
    {
        if let Some(s) = q.slots.get_mut(slot) {
            *s = None;
        }
        if let Some(r) = q.runtime.get_mut(slot) {
            *r = None;
        }
    }
}

/// What a damaging weapon blow sets off (old `onHit`): the target's melee reflection,
/// returned as a hit, and the striker's lifesteal.
pub fn on_hit(
    ctx: &mut Ctx,
    state: &mut State,
    source: EntityId,
    target: EntityId,
    damage: u32,
) -> Vec<crate::combat::resolve::Hit> {
    let mut hits = Vec::new();
    let catalog = ctx.catalog();
    let (Some(s), Some(t)) = (state.entities.get(source), state.entities.get(target)) else {
        return hits;
    };
    if damage == 0 || ctx.senses.allied(s.owner, t.owner) {
        return hits;
    }
    let stats = Stats::of(catalog, s, crate::stats::research(state, s.owner));
    let profile = crate::abilities::forms::weapon_def(catalog, s);
    let melee = catalog
        .get(profile)
        .behaviors
        .combat
        .as_ref()
        .is_some_and(|c| c.projectile.is_none() && c.shell.is_none());
    if melee {
        let reflection =
            Stats::of(catalog, t, crate::stats::research(state, t.owner)).melee_reflection_permille;
        let reflected = u64::from(damage) * u64::from(reflection) / 1000;
        if reflected > 0 {
            hits.push(crate::combat::resolve::Hit {
                source: target,
                owner: t.owner,
                target: source,
                damage_milli: reflected * 1000,
                damage_type: ctx.senses.combat.spell,
                weapon: false,
                ..crate::combat::resolve::Hit::default()
            });
        }
    }
    let healed =
        u64::from(t.hp.unwrap_or(0).min(damage)) * u64::from(stats.lifesteal_permille) / 1000;
    let s = state.entities.get_mut(source).expect("source");
    if let Some(hp) = &mut s.hp {
        *hp = stats.max_hp.min(*hp + healed as u32);
    }
    hits
}
