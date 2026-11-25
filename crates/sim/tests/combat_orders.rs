//! Attack, attack-move, hold and stop orders; target choice and switching.

use crate::combat_fixture::*;
use canopy_sim::{World, entity::EntityId, orders::Order};
use serde_json::json;

fn order(world: &World, placement: &str) -> Option<Order> {
    entity(world, placement).unit.as_ref()?.order.clone()
}

fn target(world: &World, placement: &str) -> Option<EntityId> {
    entity(world, placement).unit.as_ref()?.target
}

#[test]
fn attack_commands_are_checked_like_the_old_game() {
    let map = map(vec![
        placed("a", "unit.swordsman", 100.0, 100.0, 1),
        placed("b", "unit.swordsman", 100.0, 103.0, 1),
        placed("w", "unit.wasp", 140.0, 100.0, 2),
        placed("far", "unit.swordsman", 200.0, 200.0, 2),
    ]);
    let mut world = world(&map);
    let (a, b, w, far) = (
        id(&world, "a"),
        id(&world, "b"),
        id(&world, "w"),
        id(&world, "far"),
    );
    // Unseen, unreachable by the weapon, a friend without force, and someone else's unit.
    command(
        &mut world,
        1,
        json!({"type": "attack", "actors": [a], "target": far}),
    );
    command(
        &mut world,
        1,
        json!({"type": "attack", "actors": [a], "target": b}),
    );
    command(
        &mut world,
        2,
        json!({"type": "attack", "actors": [a], "target": b}),
    );
    run(&mut world, 1);
    assert_eq!(
        errors(&world),
        [
            "message.target-is-not-visible-and-damageable",
            "message.no-actors-support-that-order",
            "message.not-your-actors",
        ]
    );
    let _ = w;
    // Force attacks a friend until it dies; then the order ends.
    command(
        &mut world,
        1,
        json!({"type": "attack", "actors": [a], "target": b, "force": true}),
    );
    run(&mut world, 1);
    assert_eq!(
        order(&world, "a"),
        Some(Order::Attack {
            target: EntityId(b),
            force: true
        })
    );
    assert_eq!(target(&world, "a"), Some(EntityId(b)));
    run_until(&mut world, 900, |w| !alive(w, "b"));
    run(&mut world, 1);
    assert_eq!(order(&world, "a"), None);
}

#[test]
fn queued_attacks_start_when_the_current_order_ends() {
    let map = map(vec![
        placed("a", "unit.swordsman", 100.0, 100.0, 1),
        placed("e", "unit.knight", 112.0, 100.0, 2),
    ]);
    let mut world = world(&map);
    let (a, e) = (id(&world, "a"), id(&world, "e"));
    command(&mut world, 1, json!({"type": "hold", "actors": [a]}));
    run(&mut world, 1);
    command(
        &mut world,
        1,
        json!({"type": "move", "actors": [a], "destination": {"x": 100, "y": 90}, "append": true}),
    );
    command(
        &mut world,
        1,
        json!({"type": "attack", "actors": [a], "target": e, "append": true}),
    );
    run(&mut world, 1);
    // Hold never ends by itself: both wait in the queue.
    assert_eq!(order(&world, "a"), Some(Order::Hold));
    assert_eq!(
        entity(&world, "a").unit.as_ref().unwrap().order_queue.len(),
        2
    );
    command(&mut world, 1, json!({"type": "stop", "actors": [a]}));
    command(
        &mut world,
        1,
        json!({"type": "attack", "actors": [a], "target": e, "append": true}),
    );
    run(&mut world, 2);
    assert_eq!(
        order(&world, "a"),
        Some(Order::Attack {
            target: EntityId(e),
            force: false
        })
    );
}

#[test]
fn holding_units_fight_only_what_comes_into_reach() {
    let map = map(vec![
        placed("a", "unit.swordsman", 100.0, 100.0, 1),
        placed("e", "unit.bowman", 108.0, 100.0, 2),
    ]);
    let mut world = world(&map);
    let a = id(&world, "a");
    command(&mut world, 1, json!({"type": "hold", "actors": [a]}));
    run(&mut world, 200);
    // Shot at from range, it stays put.
    let e = entity(&world, "a");
    assert_eq!((e.position.x, e.position.y), (100_000, 100_000));
    assert!(hp(&world, "a") < 100);
    assert_eq!(target(&world, "a"), None);
}

#[test]
fn attack_move_engages_on_the_way_and_carries_on() {
    let map = map(vec![
        placed("a", "unit.knight", 100.0, 100.0, 1),
        placed("e", "unit.swordsman", 112.0, 101.0, 2),
    ]);
    let mut world = world(&map);
    let a = id(&world, "a");
    command(
        &mut world,
        1,
        json!({"type": "move", "actors": [a], "destination": {"x": 140, "y": 100}, "attackMove": true}),
    );
    run_until(&mut world, 900, |w| !alive(w, "e"));
    assert!(matches!(
        order(&world, "a"),
        Some(Order::Move {
            attack_move: true,
            ..
        })
    ));
    run_until(&mut world, 900, |w| order(w, "a").is_none());
    let k = entity(&world, "a");
    assert_eq!((k.position.x, k.position.y), (140_000, 100_000));
}

#[test]
fn melee_units_of_every_body_stand_against_a_building_they_strike() {
    // Range counts from body edges, a building's from its footprint (StarCraft II's,
    // Warcraft III's, Dota's): every body walks in from the cell beside the wall and
    // strikes standing within its blade's span of it.
    for (unit, radius, range) in [
        ("unit.grub", 0.75, 0.4),
        ("unit.swordsman", 0.4, 0.6),
        ("unit.knight", 0.5, 0.6),
        ("unit.giant", 4.0, 0.6),
    ] {
        let map = map(vec![
            placed("b", "building.barracks", 101.5, 101.5, 1),
            placed("a", unit, 114.0, 112.0, 2),
        ]);
        let mut world = world(&map);
        let (a, b) = (id(&world, "a"), id(&world, "b"));
        command(
            &mut world,
            2,
            json!({"type": "attack", "actors": [a], "target": b}),
        );
        run_until(&mut world, 400, |w| hp(w, "b") < 500);
        let p = entity(&world, "a").position;
        // The barracks' footprint spans 99.5..103.5 both ways.
        let (x, y) = (f64::from(p.x) / 1000.0, f64::from(p.y) / 1000.0);
        let (dx, dy) = (
            (x - x.clamp(99.5, 103.5)).abs(),
            (y - y.clamp(99.5, 103.5)).abs(),
        );
        let gap = (dx * dx + dy * dy).sqrt() - radius;
        assert!(
            gap <= range,
            "{unit} strikes {gap:.3} off the wall, its blade spans {range}"
        );
    }
}

#[test]
fn attack_movers_take_down_a_building_on_their_way_and_carry_on() {
    // Grubs walking a road past a barracks six cells off it pull up, raze it, walk on.
    let mut entities = vec![placed("b", "building.barracks", 101.5, 101.5, 1)];
    for i in 0..6 {
        let (x, y) = (
            108.0 + f64::from(i % 3) * 2.0,
            60.0 + f64::from(i / 3) * 2.0,
        );
        entities.push(placed(&format!("g{i}"), "unit.grub", x, y, 2));
    }
    let map = map(entities);
    let mut world = world(&map);
    let grubs: Vec<u32> = (0..6).map(|i| id(&world, &format!("g{i}"))).collect();
    command(
        &mut world,
        2,
        json!({"type": "move", "actors": grubs, "destination": {"x": 110, "y": 160}, "attackMove": true}),
    );
    run_until(&mut world, 4000, |w| !alive(w, "b"));
    run_until(&mut world, 1200, |w| {
        (0..6).all(|i| order(w, &format!("g{i}")).is_none())
    });
    for i in 0..6 {
        assert!(entity(&world, &format!("g{i}")).position.y > 150_000);
    }
}

#[test]
fn a_plain_move_ignores_enemies() {
    let map = map(vec![
        placed("a", "unit.knight", 100.0, 100.0, 1),
        placed("e", "unit.bowman", 108.0, 104.0, 2),
    ]);
    let mut world = world(&map);
    let a = id(&world, "a");
    command(
        &mut world,
        1,
        json!({"type": "move", "actors": [a], "destination": {"x": 130, "y": 100}}),
    );
    for _ in 0..300 {
        world.step();
        assert_eq!(target(&world, "a"), None);
    }
}

#[test]
fn units_pick_the_nearest_enemy_then_the_lowest_id() {
    let map = map(vec![
        placed("a", "unit.swordsman", 100.0, 100.0, 1),
        // Equally far: the lower id wins.
        placed("e1", "unit.swordsman", 106.0, 100.0, 2),
        placed("e2", "unit.swordsman", 94.0, 100.0, 2),
        placed("e3", "unit.knight", 100.0, 107.0, 2),
    ]);
    let mut world = world(&map);
    let e1 = EntityId(id(&world, "e1"));
    run(&mut world, 2);
    assert_eq!(target(&world, "a"), Some(e1));
}
