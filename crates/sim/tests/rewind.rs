//! `World::rewind` (replays, D60): a world moved to a save of another moment of its match,
//! back or ahead, plays on exactly as a world restored from that save.

mod ai_fixture;
mod terrain_fixture;

use ai_fixture::*;
use canopy_content::placement::Owner;
use canopy_sim::{World, teams::Relation};
use serde_json::json;

/// Steps both worlds and requires the same fingerprints and, at the end, the same saves.
fn same_from_here(a: &mut World, b: &mut World, ticks: u32) {
    for _ in 0..ticks {
        a.step();
        b.step();
        assert_eq!(a.fingerprint(), b.fingerprint(), "at tick {}", a.tick());
    }
    assert!(a.save() == b.save(), "the same state after {ticks} ticks");
}

#[test]
fn a_rewound_world_plays_on_as_a_restored_one() {
    let map = skirmish(vec![], vec![]);
    let mut world = world(&map, true);
    run(&mut world, 700);
    let early = world.save();
    run(&mut world, 900);
    let late = world.save();

    // Back in time.
    let mut restored = World::restore(content(), &map, early.clone()).unwrap();
    world.rewind(early.clone()).unwrap();
    assert_eq!(world.tick(), restored.tick());
    same_from_here(&mut world, &mut restored, 600);

    // Ahead again, past what it last simulated.
    let mut restored = World::restore(content(), &map, late.clone()).unwrap();
    world.rewind(late).unwrap();
    same_from_here(&mut world, &mut restored, 600);

    // A save of another match is refused.
    let mut other = world_for(&map, 9);
    assert!(other.rewind(early).is_err());
}

fn world_for(map: &canopy_content::map::UtcMap, seed: u32) -> World {
    let mut setup = setup(true);
    setup.seed = seed;
    World::new(content(), map, setup).unwrap()
}

/// A script's alliance and hidden doodad (D204) hold exactly as far as the save the world
/// moves to: rewound before them, the players are enemies again and the doodad's ground
/// closed; rewound past them, they hold.
#[test]
fn a_rewound_world_takes_the_saves_alliances_and_doodads() {
    let mut document = terrain_fixture::map();
    document["authoring"]["objects"] =
        json!([terrain_fixture::object("gate", "asset.wall", 120.0, 60.0)]);
    document["mission"] = json!({"victory": "script", "regions": [], "script": r#"
        Event.On(Enum.Event.MatchStart, function() Timer.After(1, "turn") end)
        Event.On(Enum.Event.Timer, function()
          Player.Get(1):SetAlliance(Player.Get(2), Enum.Alliance.Ally)
          Doodad.Get("gate"):SetVisible(false)
        end, {name = "turn"})
    "#});
    let map = terrain_fixture::parse(document);
    let content = terrain_fixture::content();
    let mut world = World::new(content.clone(), &map, terrain_fixture::setup(2)).unwrap();
    let relation = |w: &World| w.teams().relation(Owner::Player(0), Owner::Player(1));
    let open = |w: &World| w.spatial().walkable(60 * terrain_fixture::SIZE + 120);
    run(&mut world, 10);
    let early = world.save();
    run(&mut world, 50);
    let late = world.save();
    assert_eq!(relation(&world), Relation::Ally);
    assert!(open(&world));

    let mut restored = World::restore(content.clone(), &map, early.clone()).unwrap();
    world.rewind(early).unwrap();
    assert_eq!(relation(&world), Relation::Enemy);
    assert!(!open(&world), "the doodad stands again");
    same_from_here(&mut world, &mut restored, 60);
    assert_eq!(relation(&world), Relation::Ally);

    let mut world = World::new(content.clone(), &map, terrain_fixture::setup(2)).unwrap();
    run(&mut world, 10);
    let mut restored = World::restore(content, &map, late.clone()).unwrap();
    world.rewind(late).unwrap();
    assert_eq!(relation(&world), Relation::Ally);
    assert!(open(&world), "the doodad stays hidden");
    same_from_here(&mut world, &mut restored, 30);
}
