//! Sculpted ground (D122): a battle of archers, mortars and flyers over a hill plays the
//! same twice, and exactly as on the flat level (the simulation keeps to the levels), and
//! a building stands only where its footprint's sculpted ground varies by at most a metre.

mod combat_fixture;

use canopy_content::map::blocks::Blocks;
use canopy_content::map::shape::MAX_SHAPE_RELIEF_CM;
use canopy_sim::World;
use canopy_sim::terrain::CellBounds;
use combat_fixture::*;
use serde_json::{Value, json};

/// Level-1 blocks, with `shape` giving each corner (`i`, `j`) its centimetres when set.
fn ground(shape: Option<&dyn Fn(i32, i32) -> i16>) -> Value {
    let mut blocks = Blocks::flat(SIZE);
    if let Some(f) = shape {
        let n = blocks.corners() as i32;
        blocks.shape = Some(
            (0..n)
                .flat_map(|j| (0..n).map(move |i| (i, j)))
                .map(|(i, j)| f(i, j))
                .collect(),
        );
    }
    serde_json::to_value(blocks.terrain(SIZE)).unwrap()
}

/// A round hill of `top` centimetres over corner (`ci`, `cj`), `r` corners across.
fn hill(ci: i32, cj: i32, r: f32, top: f32) -> impl Fn(i32, i32) -> i16 {
    move |i, j| {
        let d = (((i - ci) * (i - ci) + (j - cj) * (j - cj)) as f32).sqrt() / r;
        (top * (1.0 - d * d).max(0.0)).round() as i16
    }
}

fn battle(terrain: Value) -> (canopy_content::map::UtcMap, Vec<Value>) {
    let kinds = ["unit.bowman", "unit.mortar", "unit.wasp", "unit.swordsman"];
    let mut entities = Vec::new();
    let (mut a, mut b) = (Vec::new(), Vec::new());
    for i in 0..16u32 {
        let (row, col) = (i / 4, i % 4);
        let (na, nb) = (format!("a{i:02}"), format!("b{i:02}"));
        entities.push(placed(
            &na,
            kinds[i as usize % 4],
            f64::from(84 - row * 2),
            f64::from(96 + col * 2),
            1,
        ));
        entities.push(placed(
            &nb,
            kinds[(i as usize + 1) % 4],
            f64::from(116 + row * 2),
            f64::from(96 + col * 2),
            2,
        ));
        a.push(na);
        b.push(nb);
    }
    let map = map_with(entities, Vec::new(), terrain);
    let world = World::new(content(), &map, setup(false)).unwrap();
    let ids = |names: &[String]| names.iter().map(|n| id(&world, n)).collect::<Vec<_>>();
    let orders = vec![
        json!({"type": "move", "actors": ids(&a), "destination": {"x": 118, "y": 100}, "attackMove": true}),
        json!({"type": "move", "actors": ids(&b), "destination": {"x": 82, "y": 100}, "attackMove": true}),
    ];
    (map, orders)
}

fn fingerprints(map: &canopy_content::map::UtcMap, orders: &[Value]) -> Vec<u32> {
    let mut world = World::new(content(), map, setup(false)).unwrap();
    for (i, order) in orders.iter().enumerate() {
        command(&mut world, if i == 1 { 2 } else { 1 }, order.clone());
    }
    let mut out = Vec::new();
    for _ in 0..900 {
        world.step();
        out.push(world.fingerprint());
    }
    assert!(world.state().counters.missile > 1 && world.state().counters.shell > 1);
    out
}

#[test]
fn a_battle_over_a_hill_plays_as_on_its_level() {
    // A 5 m hill between the armies (corner 116, 116 is world 100, 100).
    let shaped = ground(Some(&hill(116, 116, 24.0, 500.0)));
    let (map, orders) = battle(shaped);
    assert!(map.authoring.terrain.shape.is_some());
    let once = fingerprints(&map, &orders);
    assert_eq!(once, fingerprints(&map, &orders), "the same battle twice");
    let (flat, orders) = battle(ground(None));
    assert_eq!(once, fingerprints(&flat, &orders), "the level's battle");
}

#[test]
fn buildings_stand_where_the_sculpted_ground_varies_by_a_metre() {
    // Gentle: 88 cm over eight cells; steep: 3 m over eight cells.
    let gentle = |i: i32, _: i32| ((i - 80).clamp(0, 8) * 11) as i16;
    let steep = |i: i32, _: i32| ((i - 80).clamp(0, 8) * 37) as i16;
    // An 8-cell footprint over world x 64..72 (corners 80 to 88).
    let bounds = CellBounds {
        min_x: 64,
        min_y: 64,
        max_x: 71,
        max_y: 71,
    };
    for (shape, fits) in [(&gentle as &dyn Fn(i32, i32) -> i16, true), (&steep, false)] {
        let map = map_with(Vec::new(), Vec::new(), ground(Some(shape)));
        let world = World::new(content(), &map, setup(false)).unwrap();
        let terrain = world.terrain();
        let relief = terrain.shape_relief_cm(bounds).unwrap();
        assert_eq!(relief <= MAX_SHAPE_RELIEF_CM, fits, "relief {relief} cm");
        assert_eq!(terrain.foundation_fits(bounds), fits);
    }
    // Unshaped ground keeps D44's rule alone.
    let map = map_with(Vec::new(), Vec::new(), ground(None));
    let world = World::new(content(), &map, setup(false)).unwrap();
    assert!(world.terrain().shape_relief_cm(bounds).is_none());
    assert!(world.terrain().foundation_fits(bounds));
}
