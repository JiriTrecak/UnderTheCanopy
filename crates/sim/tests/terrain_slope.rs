//! Slopes (D128): a plateau's cliff runs the whole map; where a slope region joins the bank
//! to the plateau, units walk up it and over the top, the same every time; without it they
//! cannot get up at all.

mod combat_fixture;

use canopy_content::map::MAP_HALO;
use canopy_content::map::blocks::{BLOCK, Block, BlockKind, Blocks};
use canopy_sim::World;
use combat_fixture::*;
use serde_json::{Value, json};

/// The plateau's edge: block rows above it are level 2, the bank below level 1 (the edge
/// at world z 112).
const EDGE: i32 = 32;

/// The plateau over the bank, with a slope two blocks deep under the edge between world
/// x 96 and 160 when `slope`.
fn ground(slope: bool) -> Value {
    let mut blocks = Blocks::flat(SIZE);
    let side = blocks.side as i32;
    for z in 0..EDGE {
        for x in 0..side {
            blocks.set(x, z, Block::ground(2));
        }
    }
    if slope {
        let column = |w: i32| (w + MAP_HALO as i32) / BLOCK as i32;
        for z in EDGE..EDGE + 2 {
            for x in column(96)..column(160) {
                blocks.set(
                    x,
                    z,
                    Block {
                        kind: BlockKind::Slope,
                        ..Block::ground(1)
                    },
                );
            }
        }
    }
    serde_json::to_value(blocks.terrain(SIZE)).unwrap()
}

fn march(slope: bool) -> (World, Vec<String>) {
    let names: Vec<String> = (0..6).map(|i| format!("w{i}")).collect();
    let entities = names
        .iter()
        .enumerate()
        .map(|(i, n)| placed(n, "unit.swordsman", 120.0 + 2.0 * i as f64, 150.0, 1))
        .collect();
    let map = map_with(entities, Vec::new(), ground(slope));
    let mut world = World::new(content(), &map, setup(false)).unwrap();
    let ids: Vec<u32> = names.iter().map(|n| id(&world, n)).collect();
    command(
        &mut world,
        1,
        json!({"type": "move", "actors": ids, "destination": {"x": 130, "y": 80}}),
    );
    (world, names)
}

fn on_plateau(world: &World, name: &str) -> bool {
    f64::from(entity(world, name).position.y) / 1000.0 < 104.0
}

#[test]
fn units_walk_up_a_slope_onto_the_plateau() {
    // The content crate's climb limit is the simulation's.
    assert_eq!(
        canopy_content::map::slope::MAX_GROUND_STEP_CM,
        canopy_sim::terrain::MAX_GROUND_STEP_CM
    );
    let (mut world, names) = march(true);
    // The slope's cells climb gently enough for the simulation: none is a cliff.
    let terrain = world.terrain();
    for z in 108..120 {
        let (a, b) = (
            terrain.cell(130, z).unwrap(),
            terrain.cell(130, z + 1).unwrap(),
        );
        let step = (i32::from(terrain.height_cm(a)) - i32::from(terrain.height_cm(b))).abs();
        assert!(
            step < canopy_sim::terrain::MAX_GROUND_STEP_CM,
            "{step} cm at {z}"
        );
    }
    run(&mut world, 1200);
    for name in &names {
        assert!(on_plateau(&world, name), "{name} reached the plateau");
    }
}

#[test]
fn without_the_slope_the_cliff_stops_them() {
    let (mut world, names) = march(false);
    run(&mut world, 1200);
    for name in &names {
        assert!(!on_plateau(&world, name), "{name} stays on the bank");
    }
}

#[test]
fn a_march_up_a_slope_plays_the_same_twice() {
    let prints = || {
        let (mut world, _) = march(true);
        (0..600)
            .map(|_| {
                world.step();
                world.fingerprint()
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(prints(), prints());
}
