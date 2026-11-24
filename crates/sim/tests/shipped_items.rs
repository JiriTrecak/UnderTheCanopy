//! Every shipped package's items do what their abilities say (decision 8): an aura reaches
//! the side it is for, and a use that restores its carrier's health heals it. Generic over
//! the content: no item is named.

use canopy_content::{
    Content,
    abilities::{Activation, Effect, Operation, TargetingKind},
    conditions::Relation,
    game::{Definition, Kind},
    items::ItemEffect,
    map,
    placement::Placement,
};
use canopy_sim::{Action, MatchSetup, Queued, Slot, SlotKind, World, entity::EntityId};
use serde_json::json;
use std::{path::Path, sync::Arc};

fn data() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
}

/// The base content and every map package's layered content.
fn packages() -> Vec<(String, Arc<Content>)> {
    let mut out = vec![(
        "base".to_string(),
        Arc::new(Content::load(data()).unwrap_or_else(|errors| panic!("{errors}"))),
    )];
    for file in map::library(data()).unwrap_or_else(|errors| panic!("{errors}")) {
        let packages = canopy_content::kinds::match_packages(data(), &file.path)
            .unwrap_or_else(|e| panic!("{}: {e}", file.file));
        if let Some(loaded) = Content::layered(&packages, canopy_content::assets::Files::Check) {
            let content = loaded.unwrap_or_else(|errors| panic!("{}: {errors}", file.file));
            out.push((file.id.clone(), Arc::new(content)));
        }
    }
    out
}

/// The first hero (by id) that carries items and casts, and the first plain unit.
fn cast(content: &Content) -> (&Definition, &Definition) {
    let hero = content
        .definitions
        .iter()
        .find(|d| d.is_hero() && d.behaviors.inventory.is_some() && d.behaviors.abilities.is_some())
        .expect("a hero with an inventory");
    let unit = content
        .definitions
        .iter()
        .find(|d| {
            d.kind == Kind::Unit
                && !d.is_hero()
                && d.body.is_some()
                && d.behaviors.combat.is_some()
                && d.behaviors.movement.is_some()
        })
        .expect("a unit");
    (hero, unit)
}

fn placed(id: &str, definition: &str, (x, y): (f64, f64), player: u8) -> Placement {
    let owner = if player == 0 {
        "none".to_string()
    } else {
        format!("player.{player}")
    };
    serde_json::from_value(json!({"id": id, "definition": definition,
        "position": {"x": x, "y": y}, "rotation": 0, "owner": owner}))
    .expect("placement")
}

fn setup() -> MatchSetup {
    let slot = |player: u8| Slot {
        difficulty: Default::default(),
        player,
        kind: SlotKind::Human,
        name: None,
        team: None,
        hero: None,
        race: None,
    };
    MatchSetup {
        seed: 7,
        slots: vec![slot(0), slot(1)],
        ..Default::default()
    }
}

fn command(world: &mut World, action: Action) {
    let tick = world.tick();
    let seq = world.pending().len() as u32;
    world
        .enqueue(Queued {
            tick,
            player: 0,
            seq,
            action,
        })
        .expect("scheduled");
}

/// A hero holding `item` (picked up at once), an ally and an enemy within its reach.
fn holding(content: &Arc<Content>, item: &Definition) -> World {
    let (hero, unit) = cast(content);
    let entities = vec![
        placed("hero", hero.id.as_str(), (40.0, 40.0), 1),
        placed("item", item.id.as_str(), (40.0, 41.0), 0),
        placed("ally", unit.id.as_str(), (42.0, 40.0), 1),
        placed("enemy", unit.id.as_str(), (40.0, 42.0), 2),
    ];
    let map = canopy_sim::lab::flat_map("Shipped items", 80, entities, Vec::new(), None);
    let mut world = World::new(content.clone(), &map, setup()).unwrap_or_else(|e| panic!("{e}"));
    let (hero, item) = (by_placement(&world, "hero"), by_placement(&world, "item"));
    command(
        &mut world,
        Action::Pickup {
            actor: hero.0,
            target: item.0,
            append: None,
        },
    );
    world.step();
    world
}

fn by_placement(world: &World, placement: &str) -> EntityId {
    world
        .state()
        .entities
        .iter()
        .find(|e| e.placement.as_deref() == Some(placement))
        .unwrap_or_else(|| panic!("no {placement}"))
        .id
}

fn abilities<'a>(
    content: &'a Content,
    item: &Definition,
) -> Vec<&'a canopy_content::abilities::Ability> {
    item.item_effect
        .as_ref()
        .map_or(&[][..], ItemEffect::abilities)
        .iter()
        .filter_map(|id| content.abilities.ability(id.as_str()))
        .collect()
}

#[test]
fn shipped_auras_reach_their_side() {
    let mut checked = 0;
    for (package, content) in packages() {
        for item in content
            .definitions
            .iter()
            .filter(|d| d.item_effect.is_some())
        {
            for aura in abilities(&content, item)
                .into_iter()
                .filter(|a| a.activation == Activation::Passive && a.aura.is_some())
            {
                let mut world = holding(&content, item);
                for _ in 0..4 {
                    world.step();
                }
                let ability = world
                    .catalog()
                    .spells
                    .find(aura.id.as_str())
                    .expect("compiled");
                // The ally and the enemy stand two cells away; a smaller aura (a holder's own
                // sense) reaches only its holder.
                let wide = aura.aura.as_ref().is_some_and(|a| a.radius >= 2.0);
                let target = if !aura.targeting.relations.contains(&Relation::Ally) {
                    "enemy"
                } else if wide {
                    "ally"
                } else {
                    "hero"
                };
                let e = world
                    .state()
                    .entities
                    .get(by_placement(&world, target))
                    .expect("target");
                assert!(
                    e.statuses.iter().any(|s| s.key.ability == ability),
                    "{package}: {} does not reach the {target}",
                    item.id
                );
                checked += 1;
            }
        }
    }
    assert!(checked > 0, "no shipped aura");
}

#[test]
fn shipped_restoring_uses_heal_their_carrier() {
    let mut checked = 0;
    for (package, content) in packages() {
        for item in content
            .definitions
            .iter()
            .filter(|d| d.item_effect.is_some())
        {
            let Some(heal) = abilities(&content, item).into_iter().find_map(|a| {
                if a.activation == Activation::Passive
                    || a.targeting.kind != TargetingKind::Caster
                    || a.cast.prepare_ticks > 0
                {
                    return None;
                }
                match a.on_release.as_slice() {
                    [Operation::Effect(Effect::Heal(h)), ..] if h.query.is_none() => {
                        h.amount.at(&a.ranks[0])
                    }
                    _ => None,
                }
            }) else {
                continue;
            };
            let mut world = holding(&content, item);
            let hero = by_placement(&world, "hero");
            let e = world.state_mut().entities.get_mut(hero).expect("hero");
            e.hp = Some(1);
            command(
                &mut world,
                Action::UseItem {
                    actor: hero.0,
                    slot: 0,
                },
            );
            for _ in 0..8 {
                world.step();
            }
            let e = world.state().entities.get(hero).expect("hero");
            let max = canopy_sim::stats::Stats::of(world.catalog(), e, &[]).max_hp;
            let hp = e.hp.unwrap_or(0);
            assert!(
                i64::from(hp) >= (1 + heal).min(i64::from(max)),
                "{package}: {} heals {heal}, the hero has {hp}",
                item.id
            );
            checked += 1;
        }
    }
    assert!(checked > 0, "no shipped restoring use");
}
