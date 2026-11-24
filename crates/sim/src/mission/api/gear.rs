//! What units carry and wield: hero items and their charges, shops' wares, abilities and
//! their cooldowns by binding, statuses by ability (a script may place any ability's), and
//! the script's own bonuses and stats.

use super::{Api, Arg, Args, Reply, alive, one, seconds_to_ticks};
use crate::{
    abilities::AbilityId,
    entity::EntityId,
    mission::{TICKS_PER_SECOND, effect::MissionEffect, sandbox::Scalar},
};
use canopy_content::{Id, game::Kind as DefKind};

impl Api<'_> {
    /// An item that fits a hero's inventory.
    fn item(&self, id: &str) -> Result<Id, String> {
        self.definition(id)
            .filter(|d| d.kind == DefKind::Item && d.item_effect.is_some())
            .map(|d| d.id.clone())
            .ok_or_else(|| format!("{id} is no item a hero carries"))
    }

    /// A living hero whose item slots this run has drafted (in `self.equipment`).
    fn inventory(&mut self, name: &str) -> Result<Option<EntityId>, String> {
        let Some(entity) = self.entity(name)?.filter(|e| alive(e)) else {
            return Ok(None);
        };
        if !self.equipment.contains_key(&entity.id) {
            let Some(slots) = self.systems.equipment(entity) else {
                return Ok(None);
            };
            self.equipment.insert(entity.id, slots);
        }
        Ok(Some(entity.id))
    }

    /// Puts `item` into the first slot holding `from`; false when there is none.
    fn exchange(&mut self, name: &str, from: Option<Id>, item: Option<Id>) -> Reply {
        let Some(entity) = self.inventory(name)? else {
            return one(Scalar::Boolean(false));
        };
        let slots = self.equipment.entry(entity).or_default();
        let Some(slot) = slots.iter().position(|s| *s == from) else {
            return one(Scalar::Boolean(false));
        };
        slots[slot] = item.clone();
        self.effects
            .push(MissionEffect::Equip { entity, slot, item });
        one(Scalar::Boolean(true))
    }

    /// The hero carrying `item` and the slot it is in.
    fn carried(&mut self, a: &Args) -> Result<(EntityId, usize), String> {
        let item = a.get(1).text()?;
        let entity = self
            .inventory(a.get(0).unit()?)?
            .ok_or("The unit carries no items")?;
        let slot = self.equipment[&entity]
            .iter()
            .position(|s| s.as_ref().is_some_and(|id| id.as_str() == item))
            .ok_or_else(|| format!("The unit carries no {item}"))?;
        Ok((entity, slot))
    }

    fn ability_id(&self, id: &str) -> Result<AbilityId, String> {
        self.catalog
            .spells
            .find(id)
            .ok_or_else(|| format!("No ability {id}"))
    }
}

pub fn get_items(api: &mut Api, a: &Args) -> Reply {
    let Some(entity) = api.inventory(a.get(0).unit()?)? else {
        return one(Scalar::List(Vec::new()));
    };
    one(Scalar::List(
        api.equipment[&entity]
            .iter()
            .flatten()
            .map(|id| Scalar::String(id.to_string()))
            .collect(),
    ))
}

pub fn has_item(api: &mut Api, a: &Args) -> Reply {
    let item = Some(api.item(a.get(1).text()?)?);
    let has = match api.inventory(a.get(0).unit()?)? {
        Some(entity) => api.equipment[&entity].contains(&item),
        None => false,
    };
    one(Scalar::Boolean(has))
}

pub fn add_item(api: &mut Api, a: &Args) -> Reply {
    let item = api.item(a.get(1).text()?)?;
    api.exchange(a.get(0).unit()?, None, Some(item))
}

pub fn remove_item(api: &mut Api, a: &Args) -> Reply {
    let item = api.item(a.get(1).text()?)?;
    api.exchange(a.get(0).unit()?, Some(item), None)
}

pub fn get_item_charges(api: &mut Api, a: &Args) -> Reply {
    let (entity, slot) = api.carried(a)?;
    let charges = api
        .state
        .entities
        .get(entity)
        .and_then(|e| e.equipment.as_ref())
        .and_then(|q| q.runtime.get(slot).cloned().flatten())
        .and_then(|r| r.charges);
    one(charges.map_or(Scalar::Nil, |c| Scalar::Integer(i64::from(c))))
}

pub fn set_item_charges(api: &mut Api, a: &Args) -> Reply {
    let (hero, slot) = api.carried(a)?;
    let charges = a.get(2).opt().map(Arg::integer).transpose()?;
    api.effect(MissionEffect::ItemCharges {
        hero,
        slot,
        charges: charges.map(|c| c as u32),
    })
}

/// A living shop and the stall selling `item`.
fn stall(api: &Api, a: &Args) -> Result<(EntityId, usize, u32), String> {
    let e = api.living(a.get(0).unit()?)?;
    let item = a.get(1).text()?;
    let shop = e.shop.as_ref().ok_or("The unit is not a shop")?;
    let stall = shop
        .stalls
        .iter()
        .position(|s| s.ware.item.as_str() == item)
        .ok_or_else(|| format!("The shop sells no {item}"))?;
    Ok((e.id, stall, shop.stalls[stall].stock))
}

pub fn get_ware_stock(api: &mut Api, a: &Args) -> Reply {
    let (_, _, stock) = stall(api, a)?;
    one(Scalar::Integer(i64::from(stock)))
}

pub fn set_ware_stock(api: &mut Api, a: &Args) -> Reply {
    let (shop, stall, _) = stall(api, a)?;
    let count = a.get(2).integer()? as u32;
    api.effect(MissionEffect::WareStock { shop, stall, count })
}

pub fn set_bonus(api: &mut Api, a: &Args) -> Reply {
    let e = api.living(a.get(0).unit()?)?;
    let bonus = a.get(1);
    let field = |name: &str| -> Result<f64, String> {
        Ok(bonus
            .field(name)
            .opt()
            .map(Arg::number)
            .transpose()?
            .unwrap_or(0.0))
    };
    let whole = |name: &str| -> Result<i64, String> { Ok(field(name)?.round() as i64) };
    let permille = |name: &str| -> Result<i64, String> { Ok((field(name)? * 10.0).round() as i64) };
    let bonus = crate::mission::unit::ScriptBonus {
        max_hp: whole("maxHealth")?,
        max_mana: whole("maxMana")?,
        damage: whole("damage")?,
        armor: whole("armour")?,
        health_regen: field("healthRegen")?,
        mana_regen: field("manaRegen")?,
        attack_speed_permille: permille("attackSpeed")?,
        move_speed_permille: permille("moveSpeed")?,
        damage_permille: permille("damagePercent")?,
    };
    api.effect(MissionEffect::Bonus {
        target: e.id,
        bonus,
    })
}

pub fn set_stat(api: &mut Api, a: &Args) -> Reply {
    let e = api.living(a.get(0).unit()?)?;
    let stat = a.get(1).text()?.to_string();
    if !api.script.mission.stats.iter().any(|s| s.id == stat) {
        return Err(format!("The map declares no stat {stat} (mission.stats)"));
    }
    let value = match a.get(2).opt() {
        None => None,
        Some(value) => {
            let bonus = a.get(3).opt().map(Arg::number).transpose()?.unwrap_or(0.0);
            Some((value.number()?.round() as i32, bonus.round() as i32))
        }
    };
    api.effect(MissionEffect::Stat {
        target: e.id,
        stat,
        value,
    })
}

/// A living unit's ability by its binding: the binding's index and declaration.
fn binding<'a>(
    api: &Api<'a>,
    a: &Args,
) -> Result<
    (
        &'a crate::entity::Entity,
        usize,
        &'a crate::abilities::library::BindingDecl,
    ),
    String,
> {
    let e = api.living(a.get(0).unit()?)?;
    let binding = a.get(1).text()?;
    let policy = api
        .catalog
        .spells
        .caster(e.definition)
        .ok_or("The unit has no abilities")?;
    let (index, decl) = policy
        .binding(binding)
        .ok_or_else(|| format!("The unit has no ability {binding}"))?;
    Ok((e, index, decl))
}

pub fn get_ability_rank(api: &mut Api, a: &Args) -> Reply {
    let (e, index, _) = binding(api, a)?;
    one(Scalar::Integer(i64::from(
        e.caster
            .as_ref()
            .and_then(|c| c.ranks.get(index).copied())
            .unwrap_or(0),
    )))
}

pub fn set_ability_rank(api: &mut Api, a: &Args) -> Reply {
    let (e, index, decl) = binding(api, a)?;
    let ranks = api.catalog.content.abilities.abilities[usize::from(decl.ability.0)]
        .ranks
        .len();
    let rank = a.get(2).integer()?;
    if !(0..=ranks as i64).contains(&rank) {
        return Err(format!("rank must be an integer in 0..{ranks}"));
    }
    api.effect(MissionEffect::Rank {
        target: e.id,
        binding: index,
        rank: rank as u8,
    })
}

/// An order to cast, as a player's: at a unit, a point, or the caster itself; under the
/// first control the binding allows of the scenario's, the computer's and the player's.
pub fn issue_cast(api: &mut Api, a: &Args) -> Reply {
    use crate::action::{CastTarget, PlainPoint};
    use canopy_content::abilities::Control;
    let (e, _, decl) = binding(api, a)?;
    let aim = match a.get(2).opt() {
        None => CastTarget::Unit { entity: e.id.0 },
        Some(unit) if unit.unit().is_ok() => CastTarget::Unit {
            entity: api.living(unit.unit()?)?.id.0,
        },
        Some(x) => {
            let y = a.get(3).opt().ok_or("y is missing")?;
            CastTarget::Point {
                position: PlainPoint {
                    x: x.number()? as u32,
                    y: y.number()? as u32,
                },
            }
        }
    };
    let control = [Control::Scenario, Control::Ai, Control::Player]
        .into_iter()
        .find(|c| decl.allows(*c))
        .ok_or("The ability cannot be ordered")?;
    api.effect(MissionEffect::Cast {
        target: e.id,
        binding: a.get(1).text()?.to_string(),
        aim,
        control,
    })
}

pub fn get_abilities(api: &mut Api, a: &Args) -> Reply {
    let e = api.living(a.get(0).unit()?)?;
    let Some(policy) = api.catalog.spells.caster(e.definition) else {
        return one(Scalar::List(Vec::new()));
    };
    let tick = api.state.tick;
    let list = policy
        .bindings
        .iter()
        .enumerate()
        .map(|(i, b)| {
            let caster = e.caster.as_ref();
            let rank = caster.and_then(|c| c.ranks.get(i).copied()).unwrap_or(0);
            let ready = caster
                .and_then(|c| c.cooldowns.get(&b.ability).copied())
                .unwrap_or(0);
            let id = &api.catalog.content.abilities.abilities[usize::from(b.ability.0)].id;
            Scalar::Table(vec![
                ("ability".into(), Scalar::String(id.to_string())),
                ("binding".into(), Scalar::String(b.id.clone())),
                ("cooldown".into(), seconds_until(ready, tick)),
                ("rank".into(), Scalar::Integer(i64::from(rank))),
            ])
        })
        .collect();
    one(Scalar::List(list))
}

fn seconds_until(ready: u32, tick: u32) -> Scalar {
    Scalar::number(f64::from(ready.saturating_sub(tick)) / f64::from(TICKS_PER_SECOND))
}

pub fn get_cooldown(api: &mut Api, a: &Args) -> Reply {
    let (e, _, decl) = binding(api, a)?;
    let ready = e
        .caster
        .as_ref()
        .and_then(|c| c.cooldowns.get(&decl.ability).copied())
        .unwrap_or(0);
    one(seconds_until(ready, api.state.tick))
}

pub fn reset_cooldown(api: &mut Api, a: &Args) -> Reply {
    let (target, ability) = match a.get(1).opt() {
        None => (api.living(a.get(0).unit()?)?.id, None),
        Some(_) => {
            let (e, _, decl) = binding(api, a)?;
            (e.id, Some(decl.ability))
        }
    };
    api.effect(MissionEffect::Cooldown { target, ability })
}

/// What a status call names: a living unit, an ability and, when named, one of its
/// statuses (by name and key).
struct Named<'a> {
    unit: &'a crate::entity::Entity,
    ability: AbilityId,
    status: Option<String>,
    key: Option<crate::abilities::StatusKey>,
}

fn status<'a>(api: &Api<'a>, a: &Args) -> Result<Named<'a>, String> {
    let e = api.living(a.get(0).unit()?)?;
    let ability = api.ability_id(a.get(1).text()?)?;
    let status = a.get(2).opt().map(Arg::text).transpose()?;
    let key = match status {
        Some(s) => Some(
            api.catalog
                .spells
                .status_named(ability, s)
                .ok_or_else(|| format!("The ability has no status {s}"))?,
        ),
        None => None,
    };
    Ok(Named {
        unit: e,
        ability,
        status: status.map(str::to_string),
        key,
    })
}

pub fn has_status(api: &mut Api, a: &Args) -> Reply {
    let Named {
        unit: e,
        ability,
        key,
        ..
    } = status(api, a)?;
    one(Scalar::Boolean(e.statuses.iter().any(|s| {
        s.key.ability == ability && key.is_none_or(|k| s.key == k)
    })))
}

pub fn remove_status(api: &mut Api, a: &Args) -> Reply {
    let Named {
        unit: e,
        ability,
        status,
        ..
    } = status(api, a)?;
    api.effect(MissionEffect::Unstatus {
        target: e.id,
        ability,
        status,
    })
}

/// One of an ability's status templates on any unit, by the script's authority.
pub fn add_status(api: &mut Api, a: &Args) -> Reply {
    let Named {
        unit: e,
        ability,
        status,
        ..
    } = status(api, a)?;
    let status = status.ok_or("status is missing")?;
    let options = a.get(3);
    let ticks = options
        .field("seconds")
        .opt()
        .map(|s| s.number().map(seconds_to_ticks))
        .transpose()?;
    let rank = options
        .field("rank")
        .opt()
        .map(Arg::integer)
        .transpose()?
        .unwrap_or(1) as u8;
    let source = match options.field("source").opt() {
        None => None,
        Some(source) => Some(api.living(source.unit()?)?.id),
    };
    api.effect(MissionEffect::Status {
        target: e.id,
        source,
        ability,
        status,
        rank,
        ticks,
    })
}
