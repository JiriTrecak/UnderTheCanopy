//! A unit's orders that the script gives as its owner would (buying, selling, using and
//! taking items, learning, holding): each is that player's command, checked by the same
//! rules after the run ([`MissionEffect::Command`]), so a refused one simply does not happen.

use super::{Api, Args, Reply};
use crate::{
    abilities,
    action::{Action, CastTarget, PlainPoint},
    entity::Entity,
    mission::effect::MissionEffect,
};
use canopy_content::abilities::Control;

impl Api<'_> {
    /// Queues `action` as the command of `unit`'s owner; the order ends a held pose.
    fn command(&mut self, name: &str, unit: &Entity, control: Control, action: Action) -> Reply {
        self.release(name);
        self.effect(MissionEffect::Command {
            owner: unit.owner,
            control,
            action,
        })
    }

    /// A cast's aim from the arguments at `at`: a unit, a point (x, y), or the caster itself.
    fn aim(&self, a: &Args, at: usize, caster: &Entity) -> Result<CastTarget, String> {
        Ok(match a.get(at).opt() {
            None => CastTarget::Unit {
                entity: caster.id.0,
            },
            Some(unit) if unit.unit().is_ok() => CastTarget::Unit {
                entity: self.living(unit.unit()?)?.id.0,
            },
            Some(x) => {
                let y = a.get(at + 1).opt().ok_or("y is missing")?;
                CastTarget::Point {
                    position: PlainPoint {
                        x: x.number()? as u32,
                        y: y.number()? as u32,
                    },
                }
            }
        })
    }
}

pub fn issue_buy(api: &mut Api, a: &Args) -> Reply {
    let name = a.get(0).unit()?;
    let unit = api.living(name)?;
    let shop = api.living(a.get(1).unit()?)?;
    let item = api
        .definition(a.get(2).text()?)
        .ok_or("No such ware")?
        .id
        .clone();
    let action = Action::Produce {
        actor: shop.id.0,
        definition: item,
    };
    api.command(name, unit, Control::Player, action)
}

pub fn issue_sell(api: &mut Api, a: &Args) -> Reply {
    let name = a.get(0).unit()?;
    let (_, slot) = api.carried(a)?;
    let unit = api.living(name)?;
    let shop = api.living(a.get(2).unit()?)?;
    let action = Action::DropItem {
        actor: unit.id.0,
        slot: slot as u32,
        position: None,
        target: Some(shop.id.0),
        to_slot: None,
    };
    api.command(name, unit, Control::Player, action)
}

/// A carried item's use: its ability at the aim (cast by the item's binding), or its plain
/// use (a potion).
pub fn issue_use_item(api: &mut Api, a: &Args) -> Reply {
    let name = a.get(0).unit()?;
    let (_, slot) = api.carried(a)?;
    let unit = api.living(name)?;
    let cast = abilities::bound::all(api.catalog, unit)
        .into_iter()
        .find(|b| {
            b.slot.is_some_and(|s| usize::from(s) == slot)
                && !abilities::library::passive(
                    &api.catalog.content.abilities.abilities[usize::from(b.decl.ability.0)],
                )
        })
        .map(|b| b.decl);
    let Some(decl) = cast else {
        let action = Action::UseItem {
            actor: unit.id.0,
            slot: slot as u32,
        };
        return api.command(name, unit, Control::Player, action);
    };
    let control = [Control::Scenario, Control::Ai, Control::Player]
        .into_iter()
        .find(|c| decl.allows(*c))
        .ok_or("The item's use cannot be ordered")?;
    let target = api.aim(a, 2, unit)?;
    let action = Action::CastAbility {
        actor: unit.id.0,
        binding: abilities::bound::item_binding(slot),
        target,
    };
    api.command(name, unit, control, action)
}

pub fn issue_pickup(api: &mut Api, a: &Args) -> Reply {
    let name = a.get(0).unit()?;
    let unit = api.living(name)?;
    let item = api.living(a.get(1).unit()?)?;
    let action = Action::Pickup {
        actor: unit.id.0,
        target: item.id.0,
        append: None,
    };
    api.command(name, unit, Control::Player, action)
}

pub fn issue_learn(api: &mut Api, a: &Args) -> Reply {
    let name = a.get(0).unit()?;
    let unit = api.living(name)?;
    let action = Action::LearnAbility {
        actor: unit.id.0,
        ability: a.get(1).text()?.to_string(),
    };
    api.command(name, unit, Control::Player, action)
}

pub fn issue_hold(api: &mut Api, a: &Args) -> Reply {
    let name = a.get(0).unit()?;
    let unit = api.living(name)?;
    let action = Action::Hold {
        actors: vec![unit.id.0],
        append: None,
    };
    api.command(name, unit, Control::Player, action)
}
