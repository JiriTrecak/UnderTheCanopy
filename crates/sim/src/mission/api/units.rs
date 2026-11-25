//! `Unit` (its life, place and orders; abilities and items are [`super::gear`]'s) and
//! `Item.Create`: what scripts name by placement id, `created.<n>` or `#<n>` (D198).

use super::{
    Api, Arg, Args, MOST_FOUND, Reply, alive, cell, milli, none, one, player_handle, round,
    unit_handle,
};
use crate::{
    action::CastTarget,
    catalog::Def,
    entity::{Entity, EntityId, Milli},
    mission::{
        CREATED,
        cinema::Animation,
        effect::MissionEffect,
        sandbox::Scalar,
        script_name,
        state::{Facing, Route, Waypoint},
    },
    orders::{Handover, Order},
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

/// Refuses a building where the map's own could not stand (docs/scripting.md "Creating
/// units"): off the building grid, turned other than in quarter turns, reaching off the
/// map, or over a standing building or resource (this run's new ones included). Units
/// walk off each other, so only buildings are judged.
fn building_site(
    api: &Api,
    definition: &Definition,
    x: f64,
    y: f64,
    facing: f64,
) -> Result<(), String> {
    use crate::terrain::footprint::{Extent, footprint_cells, placement_geometry_error};
    let id = &definition.id;
    if let Some(problem) = placement_geometry_error(definition, x, y, facing) {
        let near = crate::ai::placement::snap(
            definition,
            crate::ai::geography::Pt { x, y, deck: None },
            facing as i32,
        );
        return Err(format!(
            "{id} at {x}, {y}: {problem} (footprint edges at -0.5 + 2k, facing in 90-degree steps; the nearest place is {}, {})",
            near.x, near.y
        ));
    }
    let cells = footprint_cells(x, y, Extent::of(definition.footprint.as_ref()), facing);
    if !cells.inside(api.script.size) {
        return Err(format!("{id} at {x}, {y} reaches off the map"));
    }
    let blocks = |d: &Definition| matches!(d.kind, DefKind::Building | DefKind::Resource);
    let standing = api.state.entities.iter().filter(|e| alive(e)).find(|e| {
        let d = api.catalog.get(e.definition);
        let (ex, ey) = (
            f64::from(e.position.x) / 1000.0,
            f64::from(e.position.y) / 1000.0,
        );
        blocks(d)
            && footprint_cells(
                ex,
                ey,
                Extent::of(d.footprint.as_ref()),
                f64::from(e.rotation) / 1000.0,
            )
            .overlaps(&cells)
    });
    if let Some(e) = standing {
        return Err(format!("{id} at {x}, {y} overlaps {}", script_name(e)));
    }
    let created = api.created.iter().find(|p| {
        api.definition(p.definition.as_str()).is_some_and(|d| {
            blocks(d)
                && footprint_cells(
                    p.position.x,
                    p.position.y,
                    Extent::of(d.footprint.as_ref()),
                    p.rotation,
                )
                .overlaps(&cells)
        })
    });
    if let Some(p) = created {
        return Err(format!("{id} at {x}, {y} overlaps {}", p.id));
    }
    Ok(())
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
    if definition.kind == DefKind::Building {
        building_site(api, definition, x, y, facing.unwrap_or(0.0))?;
    }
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
    let crew = crew_of(api, e);
    one(api.info(name, e, crew))
}

/// Every match of a filter as `Unit.GetInfo` reads it, in one call.
pub fn find_info(api: &mut Api, a: &Args) -> Reply {
    let filter = api.filter(a.get(0), None, None)?;
    // Each lookout's crew, found once: a tower fights with its crew's weapon.
    let crews: std::collections::BTreeMap<EntityId, &Entity> = api
        .state
        .entities
        .iter()
        .filter(|e| alive(e))
        .filter_map(|e| Some((e.unit.as_ref()?.garrison.as_ref()?.building, e)))
        .collect();
    let rows = api
        .state
        .entities
        .iter()
        .filter(|e| filter.matches(api, e))
        .take(filter.limit)
        .map(|e| api.info(&script_name(e), e, crews.get(&e.id).copied()))
        .collect();
    one(Scalar::List(rows))
}

/// The crew manning a building's lookout, whose weapon is the building's.
fn crew_of<'a>(api: &Api<'a>, building: &Entity) -> Option<&'a Entity> {
    if building.unit.is_some() {
        return None;
    }
    api.state.entities.iter().find(|e| {
        alive(e)
            && e.unit
                .as_ref()
                .and_then(|u| u.garrison.as_ref())
                .is_some_and(|g| g.building == building.id)
    })
}

/// What a unit's current order is: its kind, and the unit or point it is about.
pub fn get_order(api: &mut Api, a: &Args) -> Reply {
    let e = api.living(a.get(0).unit()?)?;
    let Some(order) = e.unit.as_ref().and_then(|u| u.order.as_ref()) else {
        return one(Scalar::Nil);
    };
    let (target, place) = match order {
        Order::Move { destination, .. } | Order::Patrol { destination, .. } => {
            (None, Some((destination.x, destination.y)))
        }
        Order::Follow { target, .. }
        | Order::Attack { target, .. }
        | Order::Garrison { target }
        | Order::Gather { target }
        | Order::Construct { target }
        | Order::Pickup { target } => (Some(*target), None),
        Order::CastAbility { target, .. } => match target {
            CastTarget::Unit { entity } => (Some(EntityId(*entity)), None),
            CastTarget::Point { position } => (None, Some((position.x as i32, position.y as i32))),
        },
        Order::Deliver { to, .. } => match to {
            Handover::Unit(id) => (Some(*id), None),
            Handover::Ground(p) => (None, Some((p.x, p.y))),
        },
        Order::Hold | Order::Courier { .. } => (None, None),
    };
    let mut fields = vec![("kind".into(), Scalar::String(order_kind(order).into()))];
    if let Order::CastAbility { binding, .. } = order {
        fields.push(("binding".into(), Scalar::String(binding.clone())));
    }
    if let Some(t) = target.and_then(|t| api.state.entities.get(t)) {
        fields.push(("target".into(), unit_handle(script_name(t))));
    }
    if let Some((x, y)) = place {
        fields.push(("x".into(), Scalar::number(f64::from(x))));
        fields.push(("y".into(), Scalar::number(f64::from(y))));
    }
    one(Scalar::table(fields))
}

/// An order's `Enum.Order` value.
fn order_kind(order: &Order) -> &'static str {
    match order {
        Order::Move {
            attack_move: true, ..
        } => "AttackMove",
        Order::Move { .. } => "Move",
        Order::Hold => "Hold",
        Order::Patrol { .. } => "Patrol",
        Order::Follow { .. } => "Follow",
        Order::Attack { .. } => "Attack",
        Order::Garrison { .. } => "Garrison",
        Order::Gather { .. } => "Gather",
        Order::Construct { .. } => "Construct",
        Order::CastAbility { .. } => "Cast",
        Order::Pickup { .. } => "Pickup",
        Order::Deliver { .. } => "Deliver",
        Order::Courier { .. } => "Courier",
    }
}

/// What killing the unit pays its killer, by currency, at the match's reward rate.
pub fn get_bounty(api: &mut Api, a: &Args) -> Reply {
    let (_, definition) = standing(api, a.get(0).unit()?)?;
    let rate = u64::from(api.state.reward_rates.bounty_permille);
    let paid: Vec<canopy_content::game::Cost> = definition
        .and_then(|d| d.bounty.as_ref())
        .into_iter()
        .flatten()
        .map(|c| canopy_content::game::Cost {
            item: c.item.clone(),
            amount: (u64::from(c.amount) * rate / 1000) as u32,
        })
        .filter(|c| c.amount > 0)
        .collect();
    one(super::gear::price_table(&paid))
}

/// One of the unit's blows on the target, after the target's armour.
pub fn get_attack_damage(api: &mut Api, a: &Args) -> Reply {
    let attacker = api.living(a.get(0).unit()?)?;
    let target = api.living(a.get(1).unit()?)?;
    let Some(senses) = api.systems.senses() else {
        return one(Scalar::Nil);
    };
    let attacker = crew_of(api, attacker).unwrap_or(attacker);
    let combat = senses.combat;
    let weapon_def = crate::abilities::forms::weapon_def(api.catalog, attacker);
    let (Some(weapon), Some(armor)) = (
        combat.weapon(weapon_def),
        combat.profile(target.definition).armor,
    ) else {
        return one(Scalar::Integer(0));
    };
    let raw = stats_of(api, attacker).damage_milli;
    let value = stats_of(api, target).armor;
    one(Scalar::Integer(i64::from(combat.mitigate(
        raw,
        weapon.damage_type,
        armor,
        value,
    ))))
}

fn stats_of(api: &Api, e: &Entity) -> crate::stats::Stats {
    crate::stats::Stats::of(api.catalog, e, crate::stats::research(api.state, e.owner))
}

impl Api<'_> {
    /// `Unit.GetInfo`'s table of a living entity: who and what it is, its pools, where it
    /// stands, what it engages and how it fights (a lookout's with its crew's weapon).
    fn info(&self, name: &str, e: &Entity, crew: Option<&Entity>) -> Scalar {
        let d = self.catalog.get(e.definition);
        let stats = stats_of(self, e);
        let (x, y) = cell(e);
        let opt = |v: Option<u32>| v.map_or(Scalar::Nil, |v| Scalar::Integer(i64::from(v)));
        let level = if e.progression.is_some() {
            Scalar::Integer(i64::from(stats.level))
        } else {
            Scalar::Nil
        };
        let unit = e.unit.as_ref();
        let fighter = crew.unwrap_or(e);
        let mut fields = vec![
            ("unit".into(), unit_handle(name)),
            ("name".into(), Scalar::String(name.to_string())),
            ("definition".into(), Scalar::String(d.id.to_string())),
            ("owner".into(), player_handle(e.owner)),
            ("health".into(), opt(e.hp)),
            ("maxHealth".into(), Scalar::Integer(i64::from(stats.max_hp))),
            ("mana".into(), opt(e.caster.as_ref().map(|c| c.mana))),
            ("maxMana".into(), Scalar::Integer(i64::from(stats.max_mana))),
            ("level".into(), level),
            (
                "hero".into(),
                Scalar::Boolean(d.is_hero() && crate::abilities::actor::illusion(e).is_none()),
            ),
            (
                "building".into(),
                Scalar::Boolean(d.kind == DefKind::Building),
            ),
            ("item".into(), Scalar::Boolean(d.kind == DefKind::Item)),
            ("x".into(), Scalar::number(x)),
            ("y".into(), Scalar::number(y)),
            (
                "facing".into(),
                Scalar::number(f64::from(e.rotation) / 1000.0),
            ),
            ("armour".into(), Scalar::Integer(i64::from(stats.armor))),
            ("healthRegen".into(), Scalar::number(stats.health_regen)),
            ("manaRegen".into(), Scalar::number(stats.mana_regen)),
            ("radius".into(), Scalar::number(body_radius(d))),
            (
                "contained".into(),
                Scalar::Boolean(self.systems.contained(e)),
            ),
        ];
        if let Some(speed) = d.behaviors.movement.as_ref().map(|m| m.speed) {
            let permille = f64::from(stats.move_speed_permille.max(1));
            fields.push(("speed".into(), Scalar::number(speed * permille / 1000.0)));
        }
        if let Some(order) = unit.and_then(|u| u.order.as_ref()) {
            fields.push(("order".into(), Scalar::String(order_kind(order).into())));
        }
        let engaged = fighter
            .unit
            .as_ref()
            .and_then(|u| u.target)
            .and_then(|t| self.state.entities.get(t));
        if let Some(t) = engaged {
            fields.push(("target".into(), unit_handle(script_name(t))));
        }
        fields.extend(self.weapon(fighter));
        Scalar::table(fields)
    }

    /// How an entity fights: its weapon's reach between bodies, a blow's damage before
    /// armour, seconds between blows and before one lands, and its missile's speed.
    fn weapon(&self, e: &Entity) -> Vec<(String, Scalar)> {
        let weapon_def = crate::abilities::forms::weapon_def(self.catalog, e);
        let senses = self.systems.senses();
        let weapon = senses.and_then(|s| s.combat.weapon(weapon_def).copied());
        let Some(combat) = self.catalog.get(weapon_def).behaviors.combat.as_ref() else {
            return Vec::new();
        };
        let stats = stats_of(self, e);
        let tps = f64::from(crate::mission::TICKS_PER_SECOND);
        let cycle = stats.cooldown_ticks.max(1);
        let mut out = vec![
            (
                "range".into(),
                Scalar::number(weapon.as_ref().map_or(combat.range, |w| w.range)),
            ),
            (
                "damage".into(),
                Scalar::number(stats.damage_milli as f64 / 1000.0),
            ),
            ("cooldown".into(), Scalar::number(f64::from(cycle) / tps)),
        ];
        if let Some(w) = weapon {
            out.push((
                "windup".into(),
                Scalar::number(f64::from(w.timing(cycle).0) / tps),
            ));
            if let crate::combat::rules::Delivery::Missile { speed } = w.delivery {
                out.push(("missileSpeed".into(), Scalar::number(f64::from(speed))));
            }
        }
        out
    }
}

/// A body's radius in cells: a unit's, or half a building's footprint across.
fn body_radius(d: &Definition) -> f64 {
    if let Some(r) = d.dimensions.as_ref().map(|x| x.radius).filter(|&r| r > 0.0) {
        return r;
    }
    d.footprint
        .as_ref()
        .map_or(0.4, |fp| f64::from(fp.width.min(fp.depth)) / 2.0)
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
    /// Only what this player sees now.
    seen_by: Option<Owner>,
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
            && self
                .seen_by
                .is_none_or(|o| crate::mission::systems::sees(api.systems, api.state, o, e))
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
        let seen_by = filter
            .field("visibleTo")
            .opt()
            .map(Arg::player)
            .transpose()?;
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
            seen_by,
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
    pub(super) fn release(&mut self, name: &str) {
        self.draft.cinema.animations.retain(|x| x.placement != name);
        self.draft.asleep.retain(|x| x != name);
    }
}
