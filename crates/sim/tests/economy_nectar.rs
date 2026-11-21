//! Nectar from a fruit site (D167), with the shipped content and every race's worker:
//! four gnaw spots alike in time, the two in front saturated by two workers each and the
//! two on the flanks (a longer walk) by three, so ten saturate a fruit and an eleventh
//! only waits, beside its spot. The races, their workers and the fruit kind are found in
//! the content, not named.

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

/// The first fruit kind and the good gathered from it.
fn fruit_and_good(content: &Content) -> (Id, Id) {
    let fruit = canopy_content::map::bases::fruit_kinds(content)
        .first()
        .expect("a fruit kind")
        .id
        .clone();
    let good = content
        .definitions
        .iter()
        .find(|d| {
            matches!(d.creation, Some(Creation::Harvest { .. }))
                && d.creation
                    .as_ref()
                    .is_some_and(|c| c.harvested_from(fruit.as_str()))
        })
        .expect("a good gathered from fruit")
        .id
        .clone();
    (fruit, good)
}

/// Every race with a starting worker that gathers `good`: (race, worker).
fn races(content: &Content, good: &str) -> Vec<(String, Id)> {
    content
        .rules
        .races
        .iter()
        .filter_map(|(race, r)| {
            let worker = r.starting_setup.as_ref()?.units.iter().find_map(|u| {
                let d = content.definition(u.definition.as_str())?;
                d.behaviors
                    .work
                    .as_ref()?
                    .harvests
                    .iter()
                    .flatten()
                    .any(|h| h.as_str() == good)
                    .then(|| u.definition.clone())
            })?;
            Some((race.clone(), worker))
        })
        .collect()
}

/// Player 1's main base and an expansion on flat ground, their fruit south of their halls,
/// with `extra` more workers standing by.
fn map(worker: &str, fruit: &str, extra: usize) -> UtcMap {
    let mut bases = vec![
        json!({"id": "base.1", "kind": "main", "player": 1, "x": 100.5, "z": 100.5,
                                "turn": "s", "fruit": fruit}),
    ];
    // An expansion off to the side, its hall spot free.
    bases.push(
        json!({"id": "base.2", "kind": "expansion", "x": 160.5, "z": 100.5, "turn": "s",
                      "fruit": fruit}),
    );
    let entities: Vec<_> = (0..extra)
        .map(|i| {
            json!({"id": format!("extra.{i}"), "definition": worker, "owner": "player.1",
                   "position": {"x": 70.0 + 3.0 * i as f64, "y": 90.0}, "rotation": 0})
        })
        .collect();
    let document = json!({
        "v": 3, "size": economy_fixture::SIZE, "name": "Nectar", "stamps": [],
        "initialExploration": "explored",
        "bases": bases,
        "entities": entities, "camps": [],
        "authoring": {"version": 1, "terrain": flat(), "objects": []},
    });
    UtcMap::from_value(document, "nectar.utcmap").unwrap_or_else(|errors| panic!("{errors}"))
}

/// What `workers` of a race's workers bring in from one fruit: Nectar a minute after they
/// settle, and the closest in cells any worker waiting for a gnaw spot came to the one
/// gnawing there.
fn gather(content: &Arc<Content>, race: &str, worker: &Id, workers: usize) -> (u32, f64) {
    let (_, good) = fruit_and_good(content);
    let mut world = world(content, race, worker, workers.saturating_sub(5) + 1);
    let site = world
        .state()
        .entities
        .iter()
        .find(|e| e.placement.as_deref() == Some("base.1"))
        .expect("the fruit")
        .id;
    let all = workers_of(&world, worker);
    let (gather, idle) = all.split_at(workers.min(all.len()));
    assert_eq!(gather.len(), workers, "enough workers");
    command_for(
        &mut world,
        0,
        json!({"type": "gather", "actors": gather.iter().map(|e| e.0).collect::<Vec<_>>(), "target": site.0}),
    );
    // The rest go out of the way.
    command_for(
        &mut world,
        0,
        json!({"type": "move", "actors": idle.iter().map(|e| e.0).collect::<Vec<_>>(),
               "destination": {"x": 30, "y": 30}}),
    );
    run(&mut world, 800);
    let before = wallet(&world, Owner::Player(0), good.as_str());
    let mut closest = i64::MAX;
    for _ in 0..4800 {
        world.step();
        let state = world.state();
        let jobs = || state.economy.jobs.iter().filter(|j| j.spot.is_some());
        for waiting in jobs().filter(|j| j.phase.name() == "wait") {
            for gnawing in jobs().filter(|j| j.phase.name() == "work" && j.spot == waiting.spot) {
                let (a, b) = (
                    state.entities.get(waiting.worker).expect("worker").position,
                    state.entities.get(gnawing.worker).expect("worker").position,
                );
                let (dx, dy) = (i64::from(a.x - b.x), i64::from(a.y - b.y));
                closest = closest.min(dx * dx + dy * dy);
            }
        }
    }
    let income = (wallet(&world, Owner::Player(0), good.as_str()) - before) / 2;
    (income, (closest as f64).sqrt() / 1000.0)
}

/// Player 1's workers of `worker`, in id order.
fn workers_of(world: &World, worker: &Id) -> Vec<EntityId> {
    let def = world.catalog().find(worker.as_str()).expect("worker");
    let mut all: Vec<EntityId> = world
        .state()
        .entities
        .iter()
        .filter(|e| e.owner == Owner::Player(0) && e.definition == def)
        .map(|e| e.id)
        .collect();
    all.sort();
    all
}

/// The match on [`map`] with player 1 of `race`.
fn world(content: &Arc<Content>, race: &str, worker: &Id, extra: usize) -> World {
    let (fruit, _) = fruit_and_good(content);
    let map = map(worker.as_str(), fruit.as_str(), extra);
    let setup = MatchSetup {
        seed: 3,
        slots: vec![Slot {
            difficulty: Default::default(),
            player: 0,
            kind: SlotKind::Human,
            name: None,
            team: None,
            hero: None,
            race: Some(race.to_string()),
        }],
        ..Default::default()
    };
    World::new(content.clone(), &map, setup).unwrap_or_else(|e| panic!("{e}"))
}

#[test]
fn halls_keep_the_base_gap_from_fruit() {
    let content = content();
    let (_, good) = fruit_and_good(&content);
    let rules = &content.rules;
    let (race, worker) = races(&content, good.as_str())
        .into_iter()
        .find(|(race, _)| *race == rules.default_race)
        .expect("the default race gathers fruit");
    let hall = rules.races[&race]
        .starting_setup
        .as_ref()
        .expect("a starting setup")
        .fort
        .clone()
        .expect("a fort");
    let mut world = world(&content, &race, &worker, 0);
    economy_fixture::fund(&mut world, Owner::Player(0), good.as_str(), 100_000);
    let builder = workers_of(&world, &worker)[0].0;
    let build = |z: f64| {
        json!({"type": "build", "actors": [builder], "definition": hall.as_str(),
               "position": {"x": 160.5, "y": z}})
    };
    // One lattice step nearer the expansion's fruit than its hall spot is refused…
    assert_eq!(
        economy_fixture::try_command(&mut world, build(102.5)).as_deref(),
        Some("message.too-near-fruit")
    );
    // …and the hall spot itself, the closest a hall may stand, is fine.
    assert_eq!(economy_fixture::try_command(&mut world, build(100.5)), None);
}

#[test]
fn ten_workers_saturate_a_fruit_site() {
    let content = content();
    let (_, good) = fruit_and_good(&content);
    let races = races(&content, good.as_str());
    assert!(!races.is_empty(), "a race gathers fruit");
    for (race, worker) in races {
        let [
            (four, _),
            (eight, _),
            (nine, _),
            (ten, _),
            (eleven, closest),
        ] = [4, 8, 9, 10, 11].map(|n| gather(&content, &race, &worker, n));
        println!(
            "{race}: Nectar a minute: 4 → {four}, 8 → {eight}, 9 → {nine}, 10 → {ten}, \
             11 → {eleven}; \
             a waiting worker stood {closest:.1} cells from the gnawer at the closest"
        );
        // One worker a spot brings in less than half a saturated fruit…
        assert!(
            four * 2 < ten,
            "{race}: 4 workers ({four}) against 10 ({ten})"
        );
        // …more bring more until ten saturate it (the tenth still counts)…
        assert!(
            eight * 100 < ten * 95,
            "{race}: 8 ({eight}) below 10 ({ten})"
        );
        assert!(nine * 100 < ten * 97, "{race}: 9 ({nine}) below 10 ({ten})");
        // …and the eleventh adds about nothing.
        assert!(
            eleven * 100 <= ten * 101,
            "{race}: 11 workers ({eleven}) should add nothing over 10 ({ten})"
        );
        // Workers waiting their turn stand beside their spot, never on the gnawer.
        assert!(
            closest >= 0.75,
            "{race}: a waiting worker stood {closest} cells away"
        );
    }
}
