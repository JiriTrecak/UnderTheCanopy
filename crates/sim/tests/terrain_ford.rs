//! Fords (D191): a river no deeper than wading depth is shallow water whose surface lies
//! just under the plain's ground, so units wade across it; the same river deeper stops
//! them at its bank.

mod combat_fixture;

use canopy_content::map::blocks::Blocks;
use canopy_content::map::curves::River;
use canopy_sim::World;
use combat_fixture::*;
use serde_json::json;

/// The plain with a river across the whole map along z ≈ 128, `depth` deep.
fn crossed(depth: f32) -> Blocks {
    let mut blocks = Blocks::flat(SIZE);
    let prior = blocks.clone();
    blocks.curves.rivers = vec![River {
        id: "river".into(),
        points: vec![[-8.0, 126.0], [128.0, 130.0], [264.0, 126.0]],
        sharp: Vec::new(),
        surface: vec![2.3, 2.2, 2.1],
        width: vec![8.0],
        depth: vec![depth],
    }];
    blocks.settle_outlines(&prior);
    blocks
}

/// Six swordsmen sent from south of the river to north of it: how many get there.
fn crossing(blocks: &Blocks) -> usize {
    let names: Vec<String> = (0..6).map(|i| format!("w{i}")).collect();
    let entities = names
        .iter()
        .enumerate()
        .map(|(i, n)| placed(n, "unit.swordsman", 120.0 + 3.0 * i as f64, 160.0, 1))
        .collect();
    let terrain = serde_json::to_value(blocks.terrain(SIZE)).unwrap();
    let map = map_with(entities, Vec::new(), terrain);
    let mut world = World::new(content(), &map, setup(false)).unwrap();
    let ids: Vec<u32> = names.iter().map(|n| id(&world, n)).collect();
    command(
        &mut world,
        1,
        json!({"type": "move", "actors": ids, "destination": {"x": 128, "y": 96}}),
    );
    run(&mut world, 1200);
    names
        .iter()
        .filter(|n| f64::from(entity(&world, n).position.y) / 1000.0 < 110.0)
        .count()
}

#[test]
fn units_wade_across_a_ford_and_not_across_deep_water() {
    let ford = crossed(0.4);
    // No step across it a unit could not take.
    let terrain = ford.terrain(SIZE);
    let map = map_with(
        Vec::new(),
        Vec::new(),
        serde_json::to_value(&terrain).unwrap(),
    );
    let world = World::new(content(), &map, setup(false)).unwrap();
    let t = world.terrain();
    for z in 110..150 {
        let (a, b) = (t.cell(128, z).unwrap(), t.cell(128, z + 1).unwrap());
        assert!(t.walkable(a), "cell (128, {z}) is walkable");
        let step = (i32::from(t.height_cm(a)) - i32::from(t.height_cm(b))).abs();
        assert!(
            step <= canopy_sim::terrain::MAX_GROUND_STEP_CM,
            "{step} cm at {z}"
        );
    }
    assert_eq!(crossing(&ford), 6, "every unit wades across");
    assert_eq!(crossing(&crossed(1.5)), 0, "deep water stops them");
}
