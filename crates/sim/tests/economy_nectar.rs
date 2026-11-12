//! Nectar from a fruit site (D167), with the shipped content: four gnaw spots, two in front
//! (faster) and two on the flanks, each one worker at a time. About nine workers saturate
//! a site; a tenth or eleventh adds next to nothing. The race, its worker and hall, and
//! the fruit kind are found in the content, not named.

mod economy_fixture;

use canopy_content::{Content, Id, game::Creation, map::UtcMap, placement::Owner};
use canopy_sim::{MatchSetup, Slot, SlotKind, World, entity::EntityId};
use economy_fixture::{command_for, flat, run, wallet};
use serde_json::json;
use std::{path::Path, sync::Arc};

fn content() -> Arc<Content> {
    let data = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    Arc::new(Content::load(data).unwrap_or_else(|errors| panic!("{errors}")))
}

/// The default race's worker, the good it gathers from fruit, and the first fruit kind.
fn cast(content: &Content) -> (Id, Id, Id) {
    let fruit = canopy_content::map::bases::fruit_kinds(content)
        .first()
        .expect("a fruit kind")
        .id
        .clone();
    let rules = &content.rules;
    let setup = rules
        .races
        .get(&rules.default_race)
        .and_then(|r| r.starting_setup.as_ref())
        .unwrap_or(&rules.starting_setup);
    let worker = setup
        .units
        .iter()
        .map(|u| &u.definition)
        .find(|d| {
            content
                .definition(d.as_str())
                .is_some_and(|d| d.behaviors.work.is_some())
        })
        .expect("a worker")
        .clone();
    let good = content
        .definitions
        .iter()
        .find(|d| {
            d.creation
                .as_ref()
                .is_some_and(|c| c.harvested_from(fruit.as_str()))
                && matches!(d.creation, Some(Creation::Harvest { .. }))
        })
        .expect("a good gathered from fruit")
        .id
        .clone();
    (worker, good, fruit)
}

/// Player 1's main base on flat ground, its fruit south of the hall, with `extra` more
/// workers standing by.
fn map(worker: &str, fruit: &str, extra: usize) -> UtcMap {
    let entities: Vec<_> = (0..extra)
        .map(|i| {
            json!({"id": format!("extra.{i}"), "definition": worker, "owner": "player.1",
                   "position": {"x": 70.0 + 3.0 * i as f64, "y": 90.0}, "rotation": 0})
        })
        .collect();
    let document = json!({
        "v": 3, "size": economy_fixture::SIZE, "name": "Nectar", "stamps": [],
        "initialExploration": "explored",
        "bases": [{"id": "base.1", "kind": "main", "player": 1, "x": 101.5, "z": 101.5,
                   "turn": "s", "fruit": fruit}],
        "entities": entities, "camps": [],
        "authoring": {"version": 1, "terrain": flat(), "objects": []},
    });
    UtcMap::from_value(document, "nectar.utcmap").unwrap_or_else(|errors| panic!("{errors}"))
}

/// Nectar a minute from `workers` workers gathering one fruit site, after they settle.
fn income(content: &Arc<Content>, workers: usize) -> u32 {
    let (worker, good, fruit) = cast(content);
    let map = map(
        worker.as_str(),
        fruit.as_str(),
        workers.saturating_sub(5) + 1,
    );
    let setup = MatchSetup {
        seed: 3,
        slots: vec![Slot {
            difficulty: Default::default(),
            player: 0,
            kind: SlotKind::Human,
            name: None,
            team: None,
            hero: None,
            race: None,
        }],
    };
    let mut world = World::new(content.clone(), &map, setup).unwrap_or_else(|e| panic!("{e}"));
    let site = world
        .state()
        .entities
        .iter()
        .find(|e| e.placement.as_deref() == Some("base.1"))
        .expect("the fruit")
        .id;
    let def = world.catalog().find(worker.as_str()).expect("worker");
    let mut all: Vec<EntityId> = world
        .state()
        .entities
        .iter()
        .filter(|e| e.owner == Owner::Player(0) && e.definition == def)
        .map(|e| e.id)
        .collect();
    all.sort();
    let (gather, idle) = all.split_at(workers.min(all.len()));
    assert_eq!(gather.len(), workers, "enough workers");
    command_for(
        &mut world,
        0,
        json!({"type": "gather", "actors": gather.iter().map(|e| e.0).collect::<Vec<_>>(), "target": site.0}),
    );
    if !idle.is_empty() {
        command_for(
            &mut world,
            0,
            json!({"type": "stop", "actors": idle.iter().map(|e| e.0).collect::<Vec<_>>()}),
        );
    }
    run(&mut world, 800);
    let before = wallet(&world, Owner::Player(0), good.as_str());
    run(&mut world, 4800);
    (wallet(&world, Owner::Player(0), good.as_str()) - before) / 2
}

#[test]
fn about_nine_workers_saturate_a_fruit_site() {
    let content = content();
    let [four, eight, nine, ten, eleven] = [4, 8, 9, 10, 11].map(|n| income(&content, n));
    println!("Nectar a minute: 4 → {four}, 8 → {eight}, 9 → {nine}, 10 → {ten}, 11 → {eleven}");
    // Four workers already bring in most of what the two front spots can.
    assert!(four * 2 >= nine, "4 workers: {four}, 9: {nine}");
    // More workers bring more until the site is saturated…
    assert!(four < eight, "{four} {eight}");
    // …about nine saturate it (within a few loads of the most it gives), and the
    // eleventh adds next to nothing.
    assert!(
        nine * 100 >= eleven * 94,
        "9 workers ({nine}) near 11 ({eleven})"
    );
    assert!(eight < nine, "8 workers ({eight}) below 9 ({nine})");
    assert!(
        eleven * 100 <= ten * 102,
        "11 workers ({eleven}) should add next to nothing over 10 ({ten})"
    );
}
