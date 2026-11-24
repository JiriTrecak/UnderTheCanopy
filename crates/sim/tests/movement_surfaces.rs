//! Bridges (layered walk surfaces) and flying units.

mod movement_fixture;

use movement_fixture::*;
use serde_json::json;

/// A river across rows 60–72 with a bridge deck over it at x = 50.
fn river() -> canopy_content::map::UtcMap {
    let wet = |_: i32, y: i32| (60..=72).contains(&y);
    let ground = terrain(
        move |x, y| if wet(x, y) { -0.8 } else { 0.0 },
        move |x, y| if wet(x, y) { 0.4 } else { -1.0 },
    );
    let units = vec![
        unit("a", "unit.walker", 50, 50),
        unit("b", "unit.walker", 52, 82),
    ];
    let mut map = map(units, ground);
    let mut bridge =
        canopy_content::map::AuthoredObject::new("bridge.1", "asset.bridge", 50.0, 66.0);
    bridge.elevation = 0.6;
    map.authoring.objects.push(bridge);
    map
}

#[test]
fn walkers_cross_a_river_on_the_bridge_only() {
    let map = river();
    let mut world = world(&map);
    let (a, b) = (id(&world, "a"), id(&world, "b"));
    command(
        &mut world,
        json!({"type": "move", "actors": [a], "destination": {"x": 70, "y": 90}}),
    );
    command(
        &mut world,
        json!({"type": "move", "actors": [b], "destination": {"x": 30, "y": 40}}),
    );
    let (mut a_on_deck, mut b_on_deck) = (false, false);
    for _ in 0..1600 {
        run(&mut world, 1);
        for (placement, seen) in [("a", &mut a_on_deck), ("b", &mut b_on_deck)] {
            let e = entity(&world, placement);
            let (x, y) = at(&world, placement);
            if (60.0..=72.0).contains(&y) {
                assert_eq!(
                    e.surface.as_deref(),
                    Some("bridge.1"),
                    "{placement} over the river at {x},{y}"
                );
                assert!((47.5..=52.5).contains(&x));
                *seen = true;
            }
        }
    }
    assert!(a_on_deck && b_on_deck);
    assert_eq!(at(&world, "a"), (70.0, 90.0));
    assert_eq!(at(&world, "b"), (30.0, 40.0));
    assert!(entity(&world, "a").surface.is_none() && entity(&world, "b").surface.is_none());
    assert!(errors(&world).is_empty(), "{:?}", errors(&world));
}

#[test]
fn bridge_routes_survive_a_save() {
    let map = river();
    let mut world = world(&map);
    let a = id(&world, "a");
    command(
        &mut world,
        json!({"type": "move", "actors": [a], "destination": {"x": 70, "y": 90}}),
    );
    let mut on_deck = 0;
    while entity(&world, "a").surface.is_none() {
        run(&mut world, 1);
        on_deck += 1;
        assert!(on_deck < 1000);
    }
    let mut copy = reload(&world, &map);
    for _ in 0..600 {
        world.step();
        copy.step();
        assert_eq!(world.state(), copy.state());
    }
}

#[test]
fn flyers_cross_walls_and_water_and_ignore_ground_bodies() {
    let wall = |x: i32, _| (59..=61).contains(&x);
    let mut units = vec![
        unit("f", "unit.flyer", 40, 50),
        unit("g", "unit.walker", 40, 60),
    ];
    // A block of walkers in the flyer's way.
    for i in 0..9 {
        units.push(unit(
            &format!("w{i}"),
            "unit.walker",
            48 + i % 3,
            49 + i / 3,
        ));
    }
    let map = map(units, walls(wall));
    let mut world = world(&map);
    let (f, g) = (id(&world, "f"), id(&world, "g"));
    command(
        &mut world,
        json!({"type": "move", "actors": [f, g], "destination": {"x": 80, "y": 50}}),
    );
    let mut max_dy: f64 = 0.0;
    for _ in 0..700 {
        run(&mut world, 1);
        max_dy = max_dy.max((at(&world, "f").1 - 50.0).abs());
    }
    // Straight over the walkers and the cliff.
    assert_eq!(at(&world, "f"), (80.0, 50.0));
    assert!(max_dy < 0.01, "{max_dy}");
    // The cliff runs the whole map: the walker goes to its foot nearest the destination.
    let (x, y) = at(&world, "g");
    assert!(
        (56.0..59.0).contains(&x) && (y - 50.0).abs() <= 1.0,
        "{x},{y}"
    );
    assert!(errors(&world).is_empty(), "{:?}", errors(&world));
}

#[test]
fn a_walker_sent_into_the_river_crosses_the_bridge_to_the_nearest_bank() {
    let map = river();
    let mut world = world(&map);
    let a = id(&world, "a");
    // The far bank is nearer the click, and the bridge reaches it.
    command(
        &mut world,
        json!({"type": "move", "actors": [a], "destination": {"x": 150, "y": 70}}),
    );
    run(&mut world, 1);
    let mut crossed = false;
    for _ in 0..2400 {
        run(&mut world, 1);
        crossed |= entity(&world, "a").surface.as_deref() == Some("bridge.1");
        if entity(&world, "a").unit.as_ref().unwrap().order.is_none() {
            break;
        }
    }
    assert!(entity(&world, "a").unit.as_ref().unwrap().order.is_none());
    let (x, y) = at(&world, "a");
    assert!(
        crossed && x == 150.0 && (73.0..75.0).contains(&y),
        "{x},{y}"
    );
    assert!(errors(&world).is_empty(), "{:?}", errors(&world));
}
