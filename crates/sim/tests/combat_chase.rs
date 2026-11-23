//! Hitting what moves (Dota's attack range buffer) and picking the next target after a
//! kill. Test-owned content only.

mod combat_fixture;

use combat_fixture::*;
use serde_json::json;

#[test]
fn a_melee_unit_lands_blows_on_a_slower_unit_walking_away() {
    // A swordsman (speed 4) chases a knight (speed 3) that keeps walking off.
    let map = map(vec![
        placed("s", "unit.swordsman", 100.0, 100.0, 1),
        placed("k", "unit.knight", 100.0, 102.0, 2),
    ]);
    let mut world = world(&map);
    let (s, k) = (id(&world, "s"), id(&world, "k"));
    command(
        &mut world,
        2,
        json!({"type": "move", "actors": [k], "destination": {"x": 100, "y": 220}}),
    );
    command(
        &mut world,
        1,
        json!({"type": "attack", "actors": [s], "target": k}),
    );
    let start = hp(&world, "k");
    run(&mut world, 600);
    let lost = start - hp(&world, "k");
    // 10 damage less 6 armour a blow; a swordsman swinging every 40 ticks at a standing
    // target would land 15 in 600 ticks. Walking away costs it the steps to catch up.
    assert!(lost >= 5 * 3, "a slower runner is still hit: lost {lost}");
}

#[test]
fn a_ranged_unit_hits_a_unit_walking_out_of_its_range() {
    let map = map(vec![
        placed("b", "unit.bowman", 100.0, 100.0, 1),
        placed("k", "unit.knight", 100.0, 108.0, 2),
    ]);
    let mut world = world(&map);
    let (b, k) = (id(&world, "b"), id(&world, "k"));
    command(
        &mut world,
        2,
        json!({"type": "move", "actors": [k], "destination": {"x": 100, "y": 220}}),
    );
    command(
        &mut world,
        1,
        json!({"type": "attack", "actors": [b], "target": k}),
    );
    let start = hp(&world, "k");
    run(&mut world, 600);
    assert!(
        hp(&world, "k") < start - 5,
        "the bowman keeps hitting a runner it chases"
    );
}

#[test]
fn a_hero_attacks_the_next_enemy_near_after_its_target_dies() {
    let map = map(vec![
        placed("h", "unit.hero", 100.0, 100.0, 1),
        placed("a", "unit.worker", 100.0, 101.0, 2),
        placed("b", "unit.worker", 104.0, 103.0, 2),
    ]);
    let mut world = world(&map);
    let (h, a, b) = (id(&world, "h"), id(&world, "a"), id(&world, "b"));
    // Both workers stand still where they are.
    command(&mut world, 2, json!({"type": "hold", "actors": [a, b]}));
    command(
        &mut world,
        1,
        json!({"type": "attack", "actors": [h], "target": a}),
    );
    let ticks = run_until(&mut world, 800, |w| !alive(w, "a"));
    assert!(ticks < 800);
    let start = hp(&world, "b");
    run(&mut world, 120);
    assert!(
        hp(&world, "b") < start,
        "within three seconds the hero turns on the other worker"
    );
}

#[test]
fn a_hero_that_ran_down_its_target_turns_on_the_next_enemy_near() {
    // The worker walks off; the hero chases and kills it, a swordsman of the same side
    // standing a few cells on.
    let map = map(vec![
        placed("h", "unit.hero", 100.0, 100.0, 1),
        placed("a", "unit.worker", 100.0, 102.0, 2),
        placed("b", "unit.knight", 103.0, 112.0, 2),
    ]);
    let mut world = world(&map);
    let (h, a, b) = (id(&world, "h"), id(&world, "a"), id(&world, "b"));
    command(&mut world, 2, json!({"type": "hold", "actors": [b]}));
    command(
        &mut world,
        2,
        json!({"type": "move", "actors": [a], "destination": {"x": 100, "y": 110}}),
    );
    command(
        &mut world,
        1,
        json!({"type": "attack", "actors": [h], "target": a}),
    );
    let ticks = run_until(&mut world, 1200, |w| !alive(w, "a"));
    assert!(ticks < 1200);
    let start = hp(&world, "b");
    run(&mut world, 160);
    assert!(hp(&world, "b") < start, "the hero takes on the knight near");
    let _ = (h, b);
}

#[test]
fn an_idle_hero_attacks_enemies_walking_past_within_its_aggro() {
    let map = map(vec![
        placed("h", "unit.hero", 100.0, 100.0, 1),
        placed("k", "unit.knight", 92.0, 106.0, 2),
    ]);
    let mut world = world(&map);
    let k = id(&world, "k");
    // The knight walks past the hero's side, never attacking.
    command(
        &mut world,
        2,
        json!({"type": "move", "actors": [k], "destination": {"x": 108, "y": 106}}),
    );
    let start = hp(&world, "k");
    run(&mut world, 200);
    assert!(hp(&world, "k") < start, "the idle hero picks it up");
}
