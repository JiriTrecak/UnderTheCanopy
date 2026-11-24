//! Ramps as objects (D160): a plateau's cliff runs the whole map; a ramp laid on its edge
//! (natural, half cut into the plateau) lets units walk up and over the top, the same
//! every time; widened by a block it still does; taken away, the cliff is exactly as it
//! was and stops them.

mod combat_fixture;

use canopy_content::map::blocks::{Block, Blocks};
use canopy_content::map::ramp::{self, Edges, Fall, Ramp};
use canopy_sim::World;
use combat_fixture::*;
use serde_json::{Value, json};

/// The plateau's edge: block rows above it are level 2, the bank below level 1 (the edge
/// at world z 112).
const EDGE: i32 = 128;

/// The plateau over the bank.
fn cliff() -> Blocks {
    let mut blocks = Blocks::flat(SIZE);
    let side = blocks.side as i32;
    for z in 0..EDGE {
        for x in 0..side {
            blocks.set(x, z, Block::ground(2));
        }
    }
    blocks
}

/// The ramp: twelve cells wide, sixteen long, eight of them cut into the plateau,
/// natural.
fn the_ramp() -> Ramp {
    Ramp {
        x: 130,
        z: 112,
        fall: Fall::S,
        width: 12,
        length: 16,
        cut: 8,
        edges: Edges::Natural,
    }
}

fn ground(blocks: &Blocks) -> Value {
    serde_json::to_value(blocks.terrain(SIZE)).unwrap()
}

fn march(blocks: &Blocks) -> (World, Vec<String>) {
    let names: Vec<String> = (0..6).map(|i| format!("w{i}")).collect();
    let entities = names
        .iter()
        .enumerate()
        .map(|(i, n)| placed(n, "unit.swordsman", 124.0 + 2.0 * i as f64, 150.0, 1))
        .collect();
    let map = map_with(entities, Vec::new(), ground(blocks));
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

/// Every unit gets up, and no step down the ramp's middle is too steep to climb.
fn walks_up(blocks: &Blocks) {
    let (mut world, names) = march(blocks);
    let terrain = world.terrain();
    for z in 100..124 {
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
fn a_ramp_is_laid_widened_and_taken_away() {
    let bare = cliff();
    // Laid where it locks on: the edge under the pointer, falling straight out.
    let (found, fits) = ramp::locate(
        &bare,
        [130.0, 113.0],
        the_ramp().stamp(),
        14.0,
        &ramp::occupied(&bare, None),
    )
    .unwrap();
    assert_eq!(fits, Ok((2, 1)));
    assert_eq!(found, the_ramp());
    let mut laid = bare.clone();
    laid.ramps.push(found);
    walks_up(&laid);

    // Four cells wider and moved along the edge, it still fits and walks.
    let wider = Ramp {
        width: 16,
        x: 132,
        ..found
    };
    assert_eq!(
        ramp::fit(&laid, &wider, &ramp::occupied(&laid, Some(0))),
        Ok((2, 1))
    );
    let mut widened = bare.clone();
    widened.ramps.push(wider);
    assert_ne!(
        widened.terrain(SIZE).heights,
        laid.terrain(SIZE).heights,
        "its ground is made again"
    );
    walks_up(&widened);

    // Taken away, the cliff is exactly as it was, and it stops them.
    widened.ramps.clear();
    assert_eq!(widened.terrain(SIZE), bare.terrain(SIZE));
    let (mut world, names) = march(&widened);
    run(&mut world, 1200);
    for name in &names {
        assert!(!on_plateau(&world, name), "{name} stays on the bank");
    }
}

#[test]
fn a_march_up_a_ramp_plays_the_same_twice() {
    let mut blocks = cliff();
    blocks.ramps.push(the_ramp());
    let prints = || {
        let (mut world, _) = march(&blocks);
        (0..600)
            .map(|_| {
                world.step();
                world.fingerprint()
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(prints(), prints());
}

/// A natural ramp on a round plateau's edge (D191), its ground run back to the curve:
/// every unit climbs it from the plain onto the plateau.
#[test]
fn a_ramp_on_a_round_plateau_walks_up() {
    use canopy_content::map::curves::{Direction, EdgeRamp};
    use canopy_content::map::outline::{Outline, OutlineKind};
    let mut blocks = Blocks::flat(SIZE);
    let prior = blocks.clone();
    // Twelve points round a circle of 24 m (every 30°).
    const C: f32 = 0.866_025_4;
    let round = [
        (1.0, 0.0),
        (C, 0.5),
        (0.5, C),
        (0.0, 1.0),
        (-0.5, C),
        (-C, 0.5),
        (-1.0, 0.0),
        (-C, -0.5),
        (-0.5, -C),
        (0.0, -1.0),
        (0.5, -C),
        (C, -0.5),
    ];
    let points = round
        .iter()
        .map(|(c, s)| [130.0 + 24.0 * c, 70.0 + 24.0 * s])
        .collect();
    blocks.outlines = vec![Outline {
        id: "p".into(),
        points,
        sharp: Vec::new(),
        level: 2,
        kind: OutlineKind::Ground,
        settings: Default::default(),
    }];
    // At point 3, falling south towards the units.
    blocks.curves.ramps = vec![EdgeRamp {
        outline: "p".into(),
        along: 3.0,
        width: 10,
        length: 12,
        cut: 0,
        edges: Edges::Natural,
        direction: Direction::Out,
    }];
    blocks.settle_outlines(&prior);
    assert!(
        blocks.laid_ramps()[0].back.deepest() > 0.0,
        "its back runs to the curve"
    );
    let (mut world, names) = march(&blocks);
    run(&mut world, 1200);
    for name in &names {
        let p = entity(&world, name).position;
        let (x, z) = (f64::from(p.x) / 1000.0, f64::from(p.y) / 1000.0);
        assert!(
            canopy_sim::math::sq(x - 130.0) + canopy_sim::math::sq(z - 70.0) < 22.0 * 22.0,
            "{name} reached the plateau: ({x}, {z})"
        );
    }
}
