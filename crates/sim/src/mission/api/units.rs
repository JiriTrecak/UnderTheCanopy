//! `Unit` (its life, place and orders; abilities and items are [`super::gear`]'s) and
//! `Item.Create`: what scripts name by placement id, `created.<n>` or `#<n>` (D198).

use super::{
    Api, Arg, Args, MOST_FOUND, Reply, alive, cell, milli, none, one, player_handle, round,
    unit_handle,
};
use crate::{
    catalog::Def,
    entity::{Entity, Milli},
    mission::{
        CREATED,
        cinema::Animation,
        effect::MissionEffect,
        sandbox::Scalar,
        script_name,
        state::{Facing, Route, Waypoint},
    },
};
use canopy_content::{
    game::{Definition, Kind as DefKind},
    placement::{InitialConstruction, InitialState, Owner, Placement, Point},
};

/// Regions a route walks through at most.
const MOST_WAYPOINTS: usize = 16;
/// Units asleep at once.
const MAX_ASLEEP: usize = 64;

pub fn get(api: &mut Api, a: &Args) -> Reply {
    let name = a.get(0).text()?;
    one(if api.known(name) {
        unit_handle(name)
    } else {
        Scalar::Nil
    })
}

pub fn create(api: &mut Api, a: &Args) -> Reply {
    let owner = match a.get(1).player()? {
        Owner::Nobody => Owner::Nobody,
        owner => api.player_of_match(owner)?,
    };
    let options = a.get(4);
    let facing = options.field("facing").opt().map(Arg::number).transpose()?;
    let camp = options.field("camp").opt().map(Arg::text).transpose()?;
    made(
        api,
        a.get(0).text()?,
        owner,
        (a.get(2), a.get(3)),
        facing,
        camp,
    )
}

pub fn item_create(api: &mut Api, a: &Args) -> Reply {
    made(
        api,
        a.get(0).text()?,
        Owner::Nobody,
        (a.get(1), a.get(2)),
        None,
        None,
    )
}

/// A unit, a complete building or an item on the ground, from the next tick; a unit of
/// nobody's may join a camp of the map's (a camp the script brings back). Answers it.
fn made(
    api: &mut Api,
    id: &str,
    owner: Owner,
    (x, y): (Arg, Arg),
    facing: Option<f64>,
    camp: Option<&str>,
) -> Reply {
    let definition = api
        .definition(id)
        .filter(|d| matches!(d.kind, DefKind::Unit | DefKind::Building | DefKind::Item))
        .ok_or_else(|| format!("{id} is no unit, building or item"))?;
    let (x, y) = (x.number()?, y.number()?);
    if let Some(camp) = camp {
        if api.script.camp(camp).is_none() {
            return Err(format!("Unknown camp: {camp}"));
        }
        if owner != Owner::Nobody || definition.kind != DefKind::Unit {
            return Err("Only units of nobody's join a camp".into());
        }
    }
    api.draft.created += 1;
    let name = format!("{CREATED}{}", api.draft.created);
    let placement = Placement {
        activation: None,
        id: name.clone(),
        map_knowledge: None,
        definition: definition.id.clone(),
        position: Point {
            x,
            y,
            surface: None,
        },
        rotation: facing.unwrap_or(0.0),
        owner,
        initial_state: (definition.kind == DefKind::Building).then(|| InitialState {
            construction: Some(InitialConstruction::Complete),
            ..InitialState::default()
        }),
        appearance: None,
        locked: None,
        vital: None,
    };
    api.created.push(placement.clone());
    api.effects.push(MissionEffect::Create {
        placement: Box::new(placement),
        camp: camp.map(str::to_string),
    });
    one(unit_handle(name))
}

pub fn activate(api: &mut Api, a: &Args) -> Reply {
    let name = a.get(0).unit()?;
    if !api.named(name)?.scripted {
        return Err(format!("{name} is not held for the script"));
    }
    if api.draft.spawned.iter().any(|s| s == name) {
        return Err(format!("{name} was already activated"));
    }
    api.draft.spawned.push(name.to_string());
    let camp = api.script.camp_of(name).map(|c| c.id.clone());
    api.effect(MissionEffect::Spawn {
        placement: name.to_string(),
        camp,
    })
}

pub fn remove(api: &mut Api, a: &Args) -> Reply {
    let name = a.get(0).unit()?;
    api.named(name)?;
    api.effect(MissionEffect::Remove {
        placement: name.to_string(),
    })
}

pub fn find(api: &mut Api, a: &Args) -> Reply {
    api.find(a.get(0), None, None)
}

/// The nearest of every unit the filter matches (by distance, then entity id).
pub fn find_nearest(api: &mut Api, a: &Args) -> Reply {
    let (x, y) = (a.get(0).number()?, a.get(1).number()?);
    let filter = api.filter(a.get(2), None, None)?;
    let nearest = api
        .state
        .entities
        .iter()
        .filter(|e| filter.matches(api, e))
        .map(|e| {
            let (ex, ey) = cell(e);
            (crate::math::sq(ex - x) + crate::math::sq(ey - y), e)
        })
        .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.id.cmp(&b.1.id)));
    one(nearest.map_or(Scalar::Nil, |(_, e)| unit_handle(script_name(e))))
}

pub fn is_valid(api: &mut Api, a: &Args) -> Reply {
    one(Scalar::Boolean(api.known(a.get(0).unit()?)))
}

pub fn is_alive(api: &mut Api, a: &Args) -> Reply {
    let entity = api.entity(a.get(0).unit()?)?;
    one(Scalar::Boolean(entity.is_some_and(alive)))
}

/// A living unit and its definition, else the definition it was placed with.
fn standing<'a>(
    api: &Api<'a>,
    name: &str,
) -> Result<(Option<&'a Entity>, Option<&'a Definition>), String> {
    let entity = api.entity(name)?.filter(|e| alive(e));
    let definition = match entity {
        Some(e) => Some(api.catalog.get(e.definition)),
        None => api.named(name).ok().map(|n| n.definition),
    };
    Ok((entity, definition))
}

/// An image of a hero is no hero to a script (D212).
pub fn is_hero(api: &mut Api, a: &Args) -> Reply {
    let (entity, definition) = standing(api, a.get(0).unit()?)?;
    one(Scalar::Boolean(
        definition.is_some_and(|d| d.is_hero())
            && entity.is_none_or(|e| crate::abilities::actor::illusion(e).is_none()),
    ))
}

pub fn is_building(api: &mut Api, a: &Args) -> Reply {
    let (_, definition) = standing(api, a.get(0).unit()?)?;
    one(Scalar::Boolean(
        definition.is_some_and(|d| d.kind == DefKind::Building),
    ))
}

pub fn is_item(api: &mut Api, a: &Args) -> Reply {
    let name = a.get(0).unit()?;
    let definition = match api.entity(name)? {
        Some(e) => Some(api.catalog.get(e.definition)),
        None => api.named(name).ok().map(|n| n.definition),
    };
    one(Scalar::Boolean(
        definition.is_some_and(|d| d.kind == DefKind::Item),
    ))
}

pub fn get_info(api: &mut Api, a: &Args) -> Reply {
    let name = a.get(0).unit()?;
    let Some(e) = api.entity(name)?.filter(|e| alive(e)) else {
        return one(Scalar::Nil);
    };
    let d = api.catalog.get(e.definition);
    let stats = crate::stats::Stats::of(api.catalog, e, crate::stats::research(api.state, e.owner));
    let (x, y) = cell(e);
    let opt = |v: Option<u32>| v.map_or(Scalar::Nil, |v| Scalar::Integer(i64::from(v)));
    let level = if e.progression.is_some() {
        Scalar::Integer(i64::from(stats.level))
    } else {
        Scalar::Nil
    };
    one(Scalar::table(vec![
        ("name".into(), Scalar::String(name.to_string())),
        ("definition".into(), Scalar::String(d.id.to_string())),
        ("owner".into(), player_handle(e.owner)),
        ("health".into(), opt(e.hp)),
        ("maxHealth".into(), Scalar::Integer(i64::from(stats.max_hp))),
        ("mana".into(), opt(e.caster.as_ref().map(|c| c.mana))),
        ("maxMana".into(), Scalar::Integer(i64::from(stats.max_mana))),
        ("level".into(), level),
        ("hero".into(), Scalar::Boolean(d.is_hero())),
        (
            "building".into(),
            Scalar::Boolean(d.kind == DefKind::Building),
        ),
        ("x".into(), Scalar::number(x)),
        ("y".into(), Scalar::number(y)),
        (
            "facing".into(),
            Scalar::number(f64::from(e.rotation) / 1000.0),
        ),
    ]))
}

pub fn get_name(_: &mut Api, a: &Args) -> Reply {
    one(Scalar::String(a.get(0).unit()?.to_string()))
}

/// Its definition now (`Unit.SetDefinition` changes it), else the one it was placed with.
pub fn get_definition(api: &mut Api, a: &Args) -> Reply {
    let named = api.named(a.get(0).unit()?)?;
    let definition = named
        .entity
        .map_or(named.definition, |e| api.catalog.get(e.definition));
    one(Scalar::String(definition.id.to_string()))
}

pub fn get_owner(api: &mut Api, a: &Args) -> Reply {
    let named = api.named(a.get(0).unit()?)?;
    one(player_handle(named.entity.map_or(named.owner, |e| e.owner)))
}

/// Hands a military unit outside camps and work to another owner, ending what it does.
pub fn set_owner(api: &mut Api, a: &Args) -> Reply {
    let name = a.get(0).unit()?;
    let named = api.named(name)?;
    let owner = a.get(1).player()?;
    let definition = named
        .entity
        .map_or(named.definition, |e| api.catalog.get(e.definition));
    api.seated(owner)?;
    let behaviors = &definition.behaviors;
    if definition.kind != DefKind::Unit
        || behaviors.camp_defense.is_some()
        || behaviors.work.is_some()
    {
        return Err("Only a military unit outside a camp changes hands".into());
    }
    if named.entity.is_some_and(|e| api.systems.contained(e)) {
        return Err("A unit inside another cannot change hands".into());
    }
    api.effects.push(MissionEffect::Transfer {
        placement: name.to_string(),
        owner,
    });
    api.release(name);
    none()
}

pub fn get_health(api: &mut Api, a: &Args) -> Reply {
    let (entity, _) = standing(api, a.get(0).unit()?)?;
    one(entity
        .and_then(|e| e.hp)
        .map_or(Scalar::Nil, |hp| Scalar::Integer(i64::from(hp))))
}

pub fn get_max_health(api: &mut Api, a: &Args) -> Reply {
    let (entity, _) = standing(api, a.get(0).unit()?)?;
    one(entity.map_or(Scalar::Nil, |e| {
        Scalar::Integer(i64::from(crate::stats::max_hp(api.catalog, e)))
    }))
}

pub fn get_mana(api: &mut Api, a: &Args) -> Reply {
    let (entity, _) = standing(api, a.get(0).unit()?)?;
    one(entity
        .and_then(|e| e.caster.as_ref())
        .map_or(Scalar::Nil, |c| Scalar::Integer(i64::from(c.mana))))
}

pub fn set_health(api: &mut Api, a: &Args) -> Reply {
    pools(api, a, |target, amount| MissionEffect::Pools {
        target,
        hp: Some(amount),
        mana: None,
    })
}

/// Health restored against the unit's health when the run's effects apply, so two heals
/// in a run add up, and a heal follows a change made earlier in it.
pub fn add_health(api: &mut Api, a: &Args) -> Reply {
    pools(api, a, |target, amount| MissionEffect::Heal {
        target,
        amount,
    })
}

pub fn set_mana(api: &mut Api, a: &Args) -> Reply {
    pools(api, a, |target, amount| MissionEffect::Pools {
        target,
        hp: None,
        mana: Some(amount),
    })
}

/// A change to a living unit's health or mana; nothing for one that is gone.
fn pools(
    api: &mut Api,
    a: &Args,
    effect: impl FnOnce(crate::entity::EntityId, u32) -> MissionEffect,
) -> Reply {
    let amount = a.get(1).integer()? as u32;
    let Some(e) = api.entity(a.get(0).unit()?)?.filter(|e| alive(e)) else {
        return none();
    };
    api.effect(effect(e.id, amount))
}

/// Spell damage from nobody, or as from a living source; false for a target that cannot
/// be hurt or a source that is gone.
pub fn damage(api: &mut Api, a: &Args) -> Reply {
    let target = api.entity(a.get(0).unit()?)?;
    let source = match a.get(2).opt() {
        None => None,
        Some(source) => Some(api.entity(source.unit()?)?),
    };
    let amount = a.get(1).integer()? as u32;
    let Some(target) = target.filter(|t| alive(t) && t.hp.is_some()) else {
        return one(Scalar::Boolean(false));
    };
    let source = match source {
        None => None,
        Some(Some(source)) if alive(source) => Some(source.id),
        Some(_) => return one(Scalar::Boolean(false)),
    };
    api.effects.push(MissionEffect::Damage {
        target: target.id,
        source,
        amount,
    });
    one(Scalar::Boolean(true))
}

/// A death by the script's authority, past shields, immunity and any health: true when
/// the unit lives and can die (it has health and stands outside any building).
pub fn kill(api: &mut Api, a: &Args) -> Reply {
    let Some(target) = api.entity(a.get(0).unit()?)?.filter(|t| {
        alive(t) && t.hp.is_some() && t.unit.as_ref().is_none_or(|u| u.garrison.is_none())
    }) else {
        return one(Scalar::Boolean(false));
    };
    api.effects.push(MissionEffect::Kill { target: target.id });
    one(Scalar::Boolean(true))
}

pub fn restore(api: &mut Api, a: &Args) -> Reply {
    let name = a.get(0).unit()?;
    if api.named(name)?.definition.kind != DefKind::Unit {
        return Err("Only a unit is restored".into());
    }
    api.effect(MissionEffect::Restore {
        placement: name.to_string(),
    })
}

pub fn get_position(api: &mut Api, a: &Args) -> Reply {
    Ok(match api.entity(a.get(0).unit()?)? {
        Some(entity) => {
            let (x, y) = cell(entity);
            vec![Scalar::number(x), Scalar::number(y)]
        }
        None => vec![Scalar::Nil, Scalar::Nil],
    })
}

pub fn set_position(api: &mut Api, a: &Args) -> Reply {
    let name = a.get(0).unit()?;
    let destination = milli(a.get(1).number()?, a.get(2).number()?);
    if api.named(name)?.definition.kind != DefKind::Unit {
        return Err("Only a unit is put somewhere".into());
    }
    api.effect(MissionEffect::Place {
        placement: name.to_string(),
        destination,
        walking: false,
    })
}

pub fn get_facing(api: &mut Api, a: &Args) -> Reply {
    one(api.entity(a.get(0).unit()?)?.map_or(Scalar::Nil, |e| {
        Scalar::number(f64::from(e.rotation) / 1000.0)
    }))
}

pub fn set_facing(api: &mut Api, a: &Args) -> Reply {
    let name = a.get(0).unit()?;
    let degrees = a.get(1).number()?;
    if api
        .entity(name)?
        .filter(|e| alive(e) && e.unit.is_some())
        .is_none()
    {
        return none();
    }
    api.effect(MissionEffect::Rotate {
        placement: name.to_string(),
        rotation: (degrees * 1000.0).round() as i32,
    })
}

pub fn get_level(api: &mut Api, a: &Args) -> Reply {
    one(match api.entity(a.get(0).unit()?)? {
        Some(e) if e.progression.is_some() => {
            Scalar::Integer(i64::from(crate::stats::level(api.catalog, e)))
        }
        _ => Scalar::Nil,
    })
}

pub fn add_experience(api: &mut Api, a: &Args) -> Reply {
    let amount = a.get(1).integer()? as u32;
    if let Some(e) = api
        .entity(a.get(0).unit()?)?
        .filter(|e| alive(e) && e.progression.is_some())
    {
        api.effects.push(MissionEffect::Experience {
            target: e.id,
            amount,
        });
    }
    none()
}

/// A fallen hero stands again there with full health and mana.
pub fn revive(api: &mut Api, a: &Args) -> Reply {
    let name = a.get(0).unit()?;
    api.named(name)?;
    let fallen = api.entity(name)?.is_some_and(|e| api.systems.fallen(e));
    if !fallen {
        return Err(format!("{name} is no fallen hero"));
    }
    let (x, y) = (a.get(1).number()?, a.get(2).number()?);
    api.effect(MissionEffect::Revive {
        placement: name.to_string(),
        destination: Milli {
            x: (x * f64::from(Milli::CELL)).round() as i32,
            y: (y * f64::from(Milli::CELL)).round() as i32,
        },
    })
}

/// An ordinary unit becomes another, keeping its identity and its share of health; false
/// when it does not stand. A unit of nobody's may join an uncleared camp.
pub fn set_definition(api: &mut Api, a: &Args) -> Reply {
    let name = a.get(0).unit()?;
    let entity = api.named(name)?.entity;
    let target = api.catalog.find(a.get(1).text()?);
    let owner = api.seated(a.get(2).player()?)?;
    let camp = match a.get(3).opt() {
        None => None,
        Some(camp) => match api.script.camp(camp.text()?) {
            Some(camp) if owner == Owner::Nobody && !api.state.cleared_camps.contains(&camp.id) => {
                Some(camp.id.clone())
            }
            _ => return Err("camp must be an uncleared camp, for a unit of nobody's".into()),
        },
    };
    let target: Def = target
        .filter(|&def| {
            let d = api.catalog.get(def);
            let b = &d.behaviors;
            d.kind == DefKind::Unit
                && !d.is_hero()
                && b.progression.is_none()
                && b.inventory.is_none()
                && b.abilities.is_none()
                && b.camp_defense.is_some() == camp.is_some()
        })
        .ok_or("definition must be an ordinary unit, a camp's when camp is given")?;
    let Some(entity) = entity.filter(|e| e.unit.is_some() && alive(e)) else {
        api.release(name);
        return one(Scalar::Boolean(false));
    };
    let source = api.catalog.get(entity.definition);
    let b = &source.behaviors;
    if source.is_hero()
        || b.progression.is_some()
        || b.inventory.is_some()
        || b.abilities.is_some()
        || b.camp_defense.is_some()
        || api.systems.contained(entity)
    {
        return Err("Only an ordinary unit outside any other changes definition".into());
    }
    api.effects.push(MissionEffect::Transform {
        placement: name.to_string(),
        definition: target,
        owner,
        camp,
    });
    api.release(name);
    one(Scalar::Boolean(true))
}

pub fn is_in_region(api: &mut Api, a: &Args) -> Reply {
    let entity = api.entity(a.get(0).unit()?)?;
    let id = a.get(1).region()?;
    let region = api
        .script
        .region(id)
        .ok_or_else(|| format!("Unknown region: {id}"))?;
    let inside = entity.filter(|e| alive(e)).is_some_and(|e| {
        let (x, y) = cell(e);
        let (dx, dy) = (x - f64::from(region.x), y - f64::from(region.y));
        dx * dx + dy * dy <= region.radius * region.radius
    });
    one(Scalar::Boolean(inside))
}

/// Within half a cell of the point with no order left.
pub fn has_arrived(api: &mut Api, a: &Args) -> Reply {
    let entity = api.entity(a.get(0).unit()?)?;
    let (x, y) = (a.get(1).number()?, a.get(2).number()?);
    let arrived = entity
        .filter(|e| e.unit.is_some() && alive(e) && !api.systems.has_order(e))
        .is_some_and(|e| {
            let dx = f64::from(e.position.x) - x * 1000.0;
            let dy = f64::from(e.position.y) - y * 1000.0;
            dx * dx + dy * dy < 250_000.0
        });
    one(Scalar::Boolean(arrived))
}

pub fn issue_move(api: &mut Api, a: &Args) -> Reply {
    order_move(api, a, false)
}

pub fn issue_attack_move(api: &mut Api, a: &Args) -> Reply {
    order_move(api, a, true)
}

/// A walk to a cell (the point rounds to its cell).
fn order_move(api: &mut Api, a: &Args, attack_move: bool) -> Reply {
    let name = a.get(0).unit()?;
    let destination = Milli {
        x: round(a.get(1).number()?) * Milli::CELL,
        y: round(a.get(2).number()?) * Milli::CELL,
    };
    let behaviors = &api.named(name)?.definition.behaviors;
    if attack_move {
        if behaviors.combat.is_none() || behaviors.movement.is_none() {
            return Err(format!("{name} cannot attack-move"));
        }
    } else if behaviors.movement.is_none() {
        return Err(format!("{name} cannot move"));
    }
    api.effects.push(MissionEffect::Move {
        placement: name.to_string(),
        destination,
        attack_move,
    });
    api.release(name);
    none()
}

pub fn issue_attack(api: &mut Api, a: &Args) -> Reply {
    let name = a.get(0).unit()?;
    let target = a.get(1).unit()?;
    api.named(name)?;
    api.named(target)?;
    api.effects.push(MissionEffect::Attack {
        placement: name.to_string(),
        target: target.to_string(),
    });
    api.release(name);
    none()
}

pub fn issue_follow(api: &mut Api, a: &Args) -> Reply {
    let name = a.get(0).unit()?;
    let target = a.get(1).unit()?;
    let named = api.named(name)?;
    api.named(target)?;
    if named.definition.behaviors.movement.is_none() {
        return Err(format!("{name} cannot follow"));
    }
    api.effects.push(MissionEffect::Follow {
        placement: name.to_string(),
        target: target.to_string(),
    });
    api.release(name);
    none()
}

pub fn issue_stop(api: &mut Api, a: &Args) -> Reply {
    let name = a.get(0).unit()?;
    api.named(name)?;
    api.effect(MissionEffect::Stop {
        placement: name.to_string(),
    })
}

/// The unit attack-moves through the regions in turn, on to the next once inside one (a
/// lane), and keeps its last order there.
pub fn issue_route(api: &mut Api, a: &Args) -> Reply {
    let name = a.get(0).unit()?;
    let behaviors = &api.named(name)?.definition.behaviors;
    if behaviors.movement.is_none() || behaviors.combat.is_none() {
        return Err(format!("{name} cannot walk a route"));
    }
    let mut points = Vec::new();
    for region in a.get(1).items()? {
        let id = region.region()?;
        let region = api
            .script
            .region(id)
            .ok_or_else(|| format!("Unknown region: {id}"))?;
        points.push(Waypoint {
            at: Milli {
                x: i32::try_from(region.x).unwrap_or(0) * Milli::CELL,
                y: i32::try_from(region.y).unwrap_or(0) * Milli::CELL,
            },
            radius: region.radius,
        });
    }
    if points.is_empty() || points.len() > MOST_WAYPOINTS {
        return Err(format!("A route has 1 to {MOST_WAYPOINTS} regions"));
    }
    api.draft.routes.retain(|r| r.unit != name);
    let first = points[0].at;
    api.draft.routes.push(Route {
        unit: name.to_string(),
        entity: None,
        since: api.state.tick,
        points,
    });
    api.effect(MissionEffect::Move {
        placement: name.to_string(),
        destination: first,
        attack_move: true,
    })
}

/// The unit turns toward a point over the next ticks (`Unit.IsTurning`, `Scene.WaitFacing`).
pub fn issue_face(api: &mut Api, a: &Args) -> Reply {
    let name = a.get(0).unit()?;
    let target = milli(a.get(1).number()?, a.get(2).number()?);
    if api.named(name)?.definition.behaviors.movement.is_none() {
        return Err(format!("{name} cannot turn"));
    }
    api.draft.facing.retain(|f| f.placement != name);
    api.draft.facing.push(Facing {
        placement: name.to_string(),
        target,
    });
    api.effect(MissionEffect::Face {
        placement: name.to_string(),
    })
}

pub fn is_turning(api: &mut Api, a: &Args) -> Reply {
    let turning = match a.get(0).opt() {
        None => !api.draft.facing.is_empty(),
        Some(unit) => {
            let name = unit.unit()?;
            api.draft.facing.iter().any(|f| f.placement == name)
        }
    };
    one(Scalar::Boolean(turning))
}

/// A clip of the unit's model, held while `loop`; `idle` ends the one it plays.
pub fn play_animation(api: &mut Api, a: &Args) -> Reply {
    let name = a.get(0).unit()?;
    if api.named(name)?.definition.kind != DefKind::Unit {
        return Err("Only units play animations".into());
    }
    let animation = a.get(1).text()?;
    let looping = a.get(2).opt().map(Arg::flag).transpose()?.unwrap_or(false);
    let tick = api.state.tick;
    let list = &mut api.draft.cinema.animations;
    list.retain(|a| a.placement != name);
    if animation != "idle" {
        list.push(Animation {
            placement: name.to_string(),
            name: animation.to_string(),
            start: tick,
            looping,
        });
    }
    none()
}

/// Asleep, a unit picks no fight of its own until an order wakes it ([`crate::mission::asleep`]).
pub fn set_asleep(api: &mut Api, a: &Args) -> Reply {
    let name = a.get(0).unit()?;
    if api.named(name)?.definition.kind != DefKind::Unit {
        return Err("Only units sleep".into());
    }
    let asleep = &mut api.draft.asleep;
    asleep.retain(|n| n != name);
    if a.get(1).flag()? {
        if asleep.len() >= MAX_ASLEEP {
            return Err(format!("At most {MAX_ASLEEP} units sleep at once"));
        }
        asleep.push(name.to_string());
    }
    none()
}

/// What a search filter (`UnitFilter`) narrows to.
pub(super) struct Filter {
    owners: Option<Vec<Owner>>,
    definitions: Option<Vec<Def>>,
    /// A region's circle: centre and radius, in cells.
    region: Option<(f64, f64, f64)>,
    near: Option<(f64, f64, f64)>,
    heroes: Option<bool>,
    kinds: Vec<DefKind>,
    limit: usize,
}

impl Filter {
    /// Whether a living unit or building of the match passes.
    fn matches(&self, api: &Api, e: &Entity) -> bool {
        let within = |c: Option<(f64, f64, f64)>| {
            c.is_none_or(|(cx, cy, r)| {
                let (x, y) = cell(e);
                crate::math::sq(x - cx) + crate::math::sq(y - cy) <= r * r
            })
        };
        alive(e)
            && e.ready_tick <= api.state.tick
            && self.kinds.contains(&api.catalog.kind(e.definition))
            && self.owners.as_ref().is_none_or(|o| o.contains(&e.owner))
            && self
                .definitions
                .as_ref()
                .is_none_or(|d| d.contains(&e.definition))
            && self.heroes.is_none_or(|h| {
                (api.catalog.get(e.definition).is_hero()
                    && crate::abilities::actor::illusion(e).is_none())
                    == h
            })
            && within(self.region)
            && within(self.near)
    }
}

impl Api<'_> {
    /// A search filter; `owner` and `region` stand in for the filter's own when it has none.
    pub(super) fn filter(
        &self,
        filter: Arg,
        owner: Option<Owner>,
        region: Option<&str>,
    ) -> Result<Filter, String> {
        let owners = match filter.field("owners").opt() {
            None => owner.map(|o| vec![o]),
            Some(list) => Some(list.items()?.map(Arg::player).collect::<Result<_, _>>()?),
        };
        let definitions = match filter.field("definitions").opt() {
            None => None,
            Some(list) => Some(
                list.items()?
                    .map(|d| {
                        let id = d.text()?;
                        self.catalog
                            .find(id)
                            .ok_or_else(|| format!("Unknown definition: {id}"))
                    })
                    .collect::<Result<_, String>>()?,
            ),
        };
        let region = match filter.field("region").opt() {
            None => region,
            Some(r) => Some(r.region()?),
        };
        let region = match region {
            None => None,
            Some(id) => {
                let r = self
                    .script
                    .region(id)
                    .ok_or_else(|| format!("Unknown region: {id}"))?;
                Some((f64::from(r.x), f64::from(r.y), r.radius))
            }
        };
        let near = match filter.field("near").opt() {
            None => None,
            Some(near) => Some((
                near.field("x").number()?,
                near.field("y").number()?,
                near.field("radius").number()?,
            )),
        };
        let heroes = filter.field("heroes").opt().map(Arg::flag).transpose()?;
        let kinds = match filter.field("kinds").opt() {
            None => vec![DefKind::Unit, DefKind::Building],
            Some(list) => list
                .items()?
                .map(|k| {
                    Ok(match k.text()? {
                        "Unit" => DefKind::Unit,
                        "Building" => DefKind::Building,
                        _ => DefKind::Item,
                    })
                })
                .collect::<Result<_, String>>()?,
        };
        let limit = match filter.field("limit").opt() {
            None => MOST_FOUND,
            Some(limit) => limit.integer()? as usize,
        };
        Ok(Filter {
            owners,
            definitions,
            region,
            near,
            heroes,
            kinds,
            limit,
        })
    }

    /// `Unit.Find` and its kin: living units and buildings matching a filter, in entity
    /// order, at most its limit.
    pub(super) fn find(&self, filter: Arg, owner: Option<Owner>, region: Option<&str>) -> Reply {
        let filter = self.filter(filter, owner, region)?;
        one(Scalar::List(
            self.state
                .entities
                .iter()
                .filter(|e| filter.matches(self, e))
                .take(filter.limit)
                .map(|e| unit_handle(script_name(e)))
                .collect(),
        ))
    }

    /// An order ends the pose a scene held the unit in (`Unit.PlayAnimation`) and its
    /// sleep: it walks or fights from here. An animation started after the order in the
    /// same run stays.
    fn release(&mut self, name: &str) {
        self.draft.cinema.animations.retain(|x| x.placement != name);
        self.draft.asleep.retain(|x| x != name);
    }
}
