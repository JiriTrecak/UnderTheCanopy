//! Turning a map into a match's initial placements, checking them against the terrain, and
//! turning placements into entities (old `expandMap`/`validatePlacements` in
//! `src/content/map.ts`, `src/content/startingHero.ts`). The editor's checks of a map as it
//! is authored are [`crate::mapcheck`].

use crate::{
    catalog::{Catalog, Def},
    entity::{Construction, Entity, EntityId, LooseItem, Milli, Resource, Unit},
    setup::{MatchSetup, Slot, SlotKind},
    state::State,
    terrain::{
        Terrain,
        footprint::{Extent, footprint_cells, placement_geometry_error},
        round_half_up,
    },
};
use canopy_content::{
    Content, Id,
    game::{Creation, Definition, Kind, Rules, StartingSetup},
    map::{PlayerStart, UtcMap},
    placement::{InitialConstruction, InitialState, MAX_PLAYERS, Owner, Placement, Point},
};
use std::collections::{BTreeMap, BTreeSet};

/// The placements a match starts with.
#[derive(Debug, Clone, Default)]
pub struct Placements {
    /// In placement-id order: the map's own entities, each player's starting setup (fort
    /// and starting units) on skirmish maps, and the resources projected from the map's
    /// scenery.
    pub list: Vec<Placement>,
    /// The placements of players' starting units (not the fort): who starts gathering.
    pub starting_units: BTreeSet<String>,
    /// The starting goods of starts whose setup has no fort: straight into their owners'
    /// stock (D198).
    pub stock: Vec<(Owner, BTreeMap<Id, u32>)>,
}

/// Every placement the match starts with.
pub fn placements(
    map: &UtcMap,
    catalog: &Catalog,
    terrain: &Terrain,
    setup: &MatchSetup,
) -> Result<Placements, String> {
    expand(map, &catalog.content, terrain, &setup.slots, setup.seed)
}

/// The starting hero of a computer seat that chose none: one of the setup's choices,
/// drawn from the match seed and the seat, so computer opponents vary their heroes.
fn computer_hero(setup: &StartingSetup, seed: u32, player: u8) -> Option<&str> {
    let choices = &setup.hero.as_ref()?.choices;
    let mut x = seed ^ (u32::from(player) + 1).wrapping_mul(0x9e37_79b1);
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb_352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846c_a68b);
    x ^= x >> 16;
    let n = u32::try_from(choices.len()).ok().filter(|&n| n > 0)?;
    choices.get((x % n) as usize).map(Id::as_str)
}

pub(crate) fn expand(
    map: &UtcMap,
    content: &Content,
    terrain: &Terrain,
    slots: &[Slot],
    seed: u32,
) -> Result<Placements, String> {
    let rules = &content.rules;
    for slot in slots {
        race_setup(rules, slot.race.as_deref())?;
    }
    let mut result = map.entities.clone();
    let mut started = BTreeSet::new();
    let mut stock = Vec::new();
    if bases(map) {
        // A seat nobody plays (left open or closed in the lobby) is not in the match: its
        // start gets no base and the map's own placements for it are left out.
        let seated = |owner: Owner| match owner {
            Owner::Player(n) => slots.iter().any(|s| s.player == n),
            _ => true,
        };
        result.retain(|p| seated(p.owner));
        let resources = resources(map, terrain);
        for start in &map.player_starts {
            let slot = slots
                .iter()
                .find(|s| u32::from(s.player) + 1 == u32::from(start.player));
            if !seated(start.owner()) {
                continue;
            }
            let setup = race_setup(rules, slot.and_then(|s| s.race.as_deref()))?;
            let known = start.setup.is_empty()
                || rules.starting_setup.id.as_str() == start.setup
                || rules.races.values().any(|r| {
                    r.starting_setup
                        .as_ref()
                        .is_some_and(|s| s.id.as_str() == start.setup)
                });
            if !known {
                return Err(format!(
                    "Player {}: unknown setup {}",
                    start.player, start.setup
                ));
            }
            let owner = start.owner();
            let prefix = format!("start.player.{}", start.player);
            if let Some(fort) = &setup.fort {
                result.push(Placement {
                    activation: None,
                    id: format!("{prefix}/main-fort"),
                    map_knowledge: None,
                    definition: fort.clone(),
                    position: Point {
                        x: start.x,
                        y: start.z,
                        surface: None,
                    },
                    rotation: f64::from(start.rotation.unwrap_or(0)),
                    owner,
                    initial_state: Some(InitialState {
                        construction: Some(InitialConstruction::Complete),
                        inventory: Some(setup.inventory.clone()),
                        ..InitialState::default()
                    }),
                    appearance: None,
                    locked: None,
                    vital: None,
                });
            } else {
                stock.push((owner, setup.inventory.clone()));
            }
            let rotation = formation_rotation(start, setup, &resources, content);
            let hero = slot.and_then(|s| {
                s.hero.as_deref().or_else(|| {
                    (s.kind == SlotKind::Ai)
                        .then(|| computer_hero(setup, seed, s.player))
                        .flatten()
                })
            });
            for (index, (definition, (ox, oy))) in starting_units(setup, hero)?.enumerate() {
                let (x, y) = starting_unit_position(start.x, start.z, rotation, ox, oy)?;
                let id = format!("{prefix}/unit-{:03}", index + 1);
                started.insert(id.clone());
                result.push(Placement {
                    activation: None,
                    id,
                    map_knowledge: None,
                    definition: definition.clone(),
                    position: Point {
                        x,
                        y,
                        surface: None,
                    },
                    rotation,
                    owner,
                    initial_state: None,
                    appearance: None,
                    locked: None,
                    vital: None,
                });
            }
        }
    }
    result.extend(terrain.scene().resources.iter().cloned());
    result.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(Placements {
        list: result,
        starting_units: started,
        stock,
    })
}

/// Whether the map's starts give their players a base: skirmish maps and missions (a
/// mission's player without a start begins with what the map places); never testbeds.
pub(crate) fn bases(map: &UtcMap) -> bool {
    !map.sandbox
}

/// The map's entities and its projected resources: what starting formations face.
pub(crate) fn resources<'a>(map: &'a UtcMap, terrain: &'a Terrain) -> Vec<&'a Placement> {
    map.entities
        .iter()
        .chain(&terrain.scene().resources)
        .collect()
}

/// A race's starting setup; the default race when `race` is `None` (old `raceDefinition`).
fn race_setup<'r>(rules: &'r Rules, race: Option<&str>) -> Result<&'r StartingSetup, String> {
    let key = race.unwrap_or(&rules.default_race);
    match rules.races.get(key) {
        Some(race) => Ok(race
            .starting_setup
            .as_ref()
            .unwrap_or(&rules.starting_setup)),
        None if key == rules.default_race && rules.races.is_empty() => Ok(&rules.starting_setup),
        None => Err(format!("Unknown race: {key}")),
    }
}

/// The setup's starting units followed by the chosen (or default) hero, with offsets.
fn starting_units<'s>(
    setup: &'s StartingSetup,
    selected: Option<&str>,
) -> Result<impl Iterator<Item = (&'s Id, (i32, i32))>, String> {
    let hero = match (&setup.hero, selected) {
        // A map whose own setup starts without a hero (a tavern map, D198) passes over the
        // lobby's pick, which offers the base game's heroes.
        (None, _) => None,
        (Some(policy), selected) => {
            let id = selected.unwrap_or(policy.default.as_str());
            let choice = policy
                .choices
                .iter()
                .find(|c| c.as_str() == id)
                .ok_or_else(|| format!("Unavailable starting hero: {id}"))?;
            Some((choice, (policy.offset.x, policy.offset.y)))
        }
    };
    Ok(setup
        .units
        .iter()
        .map(|u| (&u.definition, (u.offset.x, u.offset.y)))
        .chain(hero))
}

/// A starting unit's cell: the offset rotated in quarter turns around the start, with the
/// navigation-centre bias rotating with the formation (old `startingUnitPosition`).
pub(crate) fn starting_unit_position(
    x: f64,
    z: f64,
    rotation: f64,
    ox: i32,
    oy: i32,
) -> Result<(f64, f64), String> {
    let quarter = rotation / 90.0;
    if quarter.fract() != 0.0 {
        return Err("Starting formations rotate in 90-degree steps".into());
    }
    let dx = f64::from(ox) + round_half_up(x) - x;
    let dy = f64::from(oy) + round_half_up(z) - z;
    let (rx, ry) = match (quarter as i64).rem_euclid(4) {
        0 => (dx, dy),
        1 => (dy, -dx),
        2 => (-dx, -dy),
        _ => (-dy, dx),
    };
    Ok((x + rx, z + ry))
}

/// The formation's rotation: facing the nearest source of the setup's first gathered item
/// within the gathering radius, in quarter turns (old `startingFormationRotation`). Ties
/// go to the lower placement id; without such a source the start's own rotation stands.
pub(crate) fn formation_rotation(
    start: &PlayerStart,
    setup: &StartingSetup,
    resources: &[&Placement],
    content: &Content,
) -> f64 {
    let rotation = f64::from(start.rotation.unwrap_or(0));
    let base = content
        .definition(setup.hall())
        .and_then(|fort| fort.behaviors.storage.as_ref()?.gathering.as_ref())
        .map(|g| (&g.item, g.radius));
    let gathering = base.or_else(|| {
        let first = setup.gathering.as_ref()?.first()?;
        Some((&first.item, f64::from(first.radius)))
    });
    let Some((item, radius)) = gathering else {
        return rotation;
    };
    let Some(creation @ Creation::Harvest { .. }) = content
        .definition(item.as_str())
        .and_then(|d| d.creation.as_ref())
    else {
        return rotation;
    };
    let distance = |p: &Placement| {
        let (dx, dz) = (p.position.x - start.x, p.position.y - start.z);
        dx * dx + dz * dz
    };
    let nearest = resources
        .iter()
        .filter(|p| {
            creation.harvested_from(p.definition.as_str())
                && p.owner == Owner::Nobody
                && p.activation.is_none()
                && initial_amount(p, content) > 0
                && distance(p) <= radius * radius
        })
        .min_by(|a, b| {
            distance(a)
                .total_cmp(&distance(b))
                .then_with(|| a.id.cmp(&b.id))
        });
    let Some(source) = nearest else {
        return rotation;
    };
    let (dx, dz) = (source.position.x - start.x, source.position.y - start.z);
    if dx == 0.0 && dz == 0.0 {
        rotation
    } else if dx.abs() > dz.abs() {
        if dx > 0.0 { 90.0 } else { 270.0 }
    } else if dz > 0.0 {
        0.0
    } else {
        180.0
    }
}

/// A placement's starting yield: its own amount, else its definition's.
pub(crate) fn initial_amount(p: &Placement, content: &Content) -> u32 {
    p.initial_state
        .as_ref()
        .and_then(|s| s.amount)
        .or_else(|| content.definition(p.definition.as_str())?.resource_yield)
        .unwrap_or(0)
}

pub(crate) fn definition<'c>(
    content: &'c Content,
    p: &Placement,
) -> Result<&'c Definition, String> {
    content
        .definition(p.definition.as_str())
        .ok_or_else(|| format!("{}: unknown definition {}", p.id, p.definition))
}

/// The placement rules that need geometry, on the match's actual placements: cell
/// centres and the building lattice, unique ids (projected resources included), map
/// bounds, building footprints on the map, known walk surfaces, and owners with a slot.
pub fn validate(
    catalog: &Catalog,
    terrain: &Terrain,
    setup: &MatchSetup,
    placements: &[Placement],
) -> Result<(), String> {
    let content = &catalog.content;
    let size = f64::from(terrain.size());
    let mut players = BTreeSet::new();
    for slot in &setup.slots {
        if slot.player >= MAX_PLAYERS || !players.insert(slot.player) {
            return Err(format!(
                "Match slot player.{} is not one of player.1 to player.{MAX_PLAYERS}, once each",
                u32::from(slot.player) + 1
            ));
        }
    }
    let mut ids = BTreeSet::new();
    for p in placements {
        let d = definition(content, p)?;
        let (x, y) = (p.position.x, p.position.y);
        if let Some(error) = placement_geometry_error(d, x, y, p.rotation) {
            return Err(format!("{}: {error}", p.id));
        }
        if !ids.insert(p.id.as_str()) {
            return Err(format!("Duplicate placement {}", p.id));
        }
        if !(x >= 0.0 && y >= 0.0 && x < size && y < size) {
            return Err(format!("{}: outside map bounds", p.id));
        }
        if d.kind == Kind::Building
            && !footprint_cells(x, y, Extent::of(d.footprint.as_ref()), p.rotation)
                .inside(terrain.size())
        {
            return Err(format!(
                "{}: building footprint is outside map bounds",
                p.id
            ));
        }
        if let Some(surface) = &p.position.surface
            && terrain.floor(x, y, Some(surface)).is_none()
        {
            return Err(format!("{}: unknown or out-of-bounds walk surface", p.id));
        }
        if let Owner::Player(slot) = p.owner
            && p.activation.is_none()
            && !setup.slots.iter().any(|s| s.player == slot)
        {
            return Err(format!(
                "Placement owner player.{} has no match slot",
                u32::from(slot) + 1
            ));
        }
    }
    Ok(())
}

/// Creates the entity for a placement and adds it to the state. Placed buildings are
/// complete: the old game never read `initialState.construction`.
pub fn create(
    state: &mut State,
    catalog: &Catalog,
    placement: &Placement,
) -> Result<EntityId, String> {
    let def: Def = catalog.find(placement.definition.as_str()).ok_or_else(|| {
        format!(
            "{}: unknown definition {}",
            placement.id, placement.definition
        )
    })?;
    let milli = |v: f64| round_half_up(v * f64::from(Milli::CELL)) as i32;
    let tick = state.tick;
    Ok(insert(
        state,
        catalog,
        Spawn {
            definition: def,
            owner: placement.owner,
            position: Milli {
                x: milli(placement.position.x),
                y: milli(placement.position.y),
            },
            surface: placement.position.surface.clone(),
            rotation: (placement.rotation * 1000.0).round() as i32,
            placement: Some(placement.id.clone()),
            initial: placement.initial_state.clone().unwrap_or_default(),
            complete: true,
            ready_tick: tick,
        },
    ))
}

/// A new entity: what it is, where, and in what state.
#[derive(Debug, Clone)]
pub struct Spawn {
    pub definition: Def,
    pub owner: Owner,
    pub position: Milli,
    pub surface: Option<String>,
    /// Millidegrees.
    pub rotation: i32,
    /// The map placement it comes from.
    pub placement: Option<String>,
    pub initial: InitialState,
    /// A building is complete, or a construction site at its starting health.
    pub complete: bool,
    pub ready_tick: u32,
}

/// Adds a new entity to the state (old `GameContext.create`): its parts follow from its
/// definition. A completed drop-off's authored currencies become its owner's funds.
pub fn insert(state: &mut State, catalog: &Catalog, spawn: Spawn) -> EntityId {
    let definition = catalog.get(spawn.definition);
    let initial = spawn.initial;
    let id = EntityId(state.counters.entity);
    state.counters.entity += 1;
    let site = definition.kind == Kind::Building && !spawn.complete;
    let site_hp = definition.body.as_ref().map(|b| {
        (u64::from(b.max_hp) * u64::from(catalog.content.rules.construction_hp_permille) / 1000)
            .max(1) as u32
    });
    let hp = if site {
        site_hp
    } else {
        initial
            .health
            .or(definition.body.as_ref().map(|b| b.max_hp))
    };
    let behaviors = &definition.behaviors;
    let mut entity = Entity {
        id,
        ready_tick: spawn.ready_tick,
        placement: spawn.placement,
        definition: spawn.definition,
        owner: spawn.owner,
        position: spawn.position,
        surface: spawn.surface,
        rotation: spawn.rotation,
        hp,
        inventory: initial.inventory.clone().unwrap_or_default(),
        unit: (definition.kind == Kind::Unit).then(Box::<Unit>::default),
        construction: site.then(|| Construction {
            progress: 0,
            supported_hp: site_hp.unwrap_or(1),
        }),
        resource: definition.resource_yield.map(|full| Resource {
            amount: initial.amount.unwrap_or(full),
            initial_amount: Some(full),
            growing_until: None,
            felling: definition
                .felling
                .as_ref()
                .map(|f| crate::economy::Felling::standing(f.max_hp)),
        }),
        item: (definition.kind == Kind::Item).then(|| LooseItem {
            runtime: None,
            quantity: initial.quantity.unwrap_or(1),
        }),
        production: behaviors
            .production
            .as_ref()
            .map(|_| Box::<crate::economy::Production>::default()),
        research: behaviors
            .research
            .as_ref()
            .map(|_| crate::economy::ResearchQueue::default()),
        upgrade: None,
        revival: behaviors
            .revival
            .as_ref()
            .map(|_| crate::economy::RevivalQueue::default()),
        progression: crate::heroes::initial(definition, initial.experience),
        fallen: false,
        caster: None,
        statuses: Vec::new(),
        links: None,
        equipment: None,
        income: 0,
        shop: None,
        scripted: None,
    };
    // A complete body starts at full health for its level and its owner's research,
    // unless the placement says otherwise.
    if !site && initial.health.is_none() && entity.hp.is_some() {
        let research = crate::stats::research(state, entity.owner);
        entity.hp = Some(crate::stats::Stats::of(catalog, &entity, research).max_hp);
    }
    let dropoff = behaviors
        .storage
        .as_ref()
        .is_some_and(|s| s.dropoff == Some(true));
    if spawn.complete && dropoff && entity.owner != Owner::Nobody {
        let funds: Vec<(Id, u32)> = entity
            .inventory
            .iter()
            .filter(|(item, _)| crate::economy::stock::currency(catalog, item.as_str()))
            .map(|(item, &amount)| (item.clone(), amount))
            .collect();
        let wallet = state.wallets.entry(entity.owner).or_default();
        for (item, amount) in funds {
            crate::economy::stock::add(wallet, &item, amount);
            entity.inventory.remove(&item);
        }
    }
    crate::neutrals::furnish(state, catalog, &mut entity, &initial);
    crate::abilities::equip_new(catalog, &mut entity);
    crate::abilities::research_ranks(
        catalog,
        crate::stats::research(state, entity.owner),
        &mut entity,
    );
    state.entities.insert(entity);
    crate::mission::record_created(state, catalog, id);
    id
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formations_rotate_in_quarter_turns() {
        assert_eq!(
            starting_unit_position(10.0, 20.0, 0.0, 2, 3).unwrap(),
            (12.0, 23.0)
        );
        assert_eq!(
            starting_unit_position(10.0, 20.0, 90.0, 2, 3).unwrap(),
            (13.0, 18.0)
        );
        assert_eq!(
            starting_unit_position(10.0, 20.0, 180.0, 2, 3).unwrap(),
            (8.0, 17.0)
        );
        assert_eq!(
            starting_unit_position(10.0, 20.0, 270.0, 2, 3).unwrap(),
            (7.0, 22.0)
        );
        // A half-cell hall centre: the bias rotates with the formation.
        assert_eq!(
            starting_unit_position(10.5, 20.5, 0.0, 1, 0).unwrap(),
            (12.0, 21.0)
        );
        assert_eq!(
            starting_unit_position(10.5, 20.5, 180.0, 1, 0).unwrap(),
            (9.0, 20.0)
        );
        assert!(starting_unit_position(10.0, 20.0, 45.0, 1, 0).is_err());
    }
}
