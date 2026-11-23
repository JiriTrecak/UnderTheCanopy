//! Item charges (D213): uses that spend them and wait at none, charges that come back,
//! items that stack, and charges filled by enemies' spells and spent all at once. Test-owned
//! content only.

mod abilities_fixture;

use abilities_fixture::*;
use canopy_sim::abilities::EventKind;
use serde_json::{Value, json};

fn pick(actor: u32, target: u32) -> Value {
    json!({"type": "pickup", "actor": actor, "target": target, "append": false})
}

fn blink() -> Value {
    let mut b = spell(
        "ability.test.hop",
        "point",
        &["ally"],
        30,
        0,
        0,
        0,
        2,
        json!([{"op": "teleport", "target": "caster", "amount": 0, "destination": "point", "preserveOffset": false}]),
    );
    b["targeting"]["radius"] = json!(1);
    b["targeting"]["visible"] = json!(false);
    b
}

fn equipment(extra: Value) -> Value {
    with(
        json!({"type": "equipment", "damage": 0, "armor": 0, "maxHp": 0, "abilities": ["ability.test.hop"]}),
        extra,
    )
}

fn hops(extra: Value, casts: &[u32], ticks: u32) -> (usize, Option<u32>) {
    let mut s = Spec::default();
    s.abilities.push(blink());
    s.hero.push(bind("idle", "ability.test.hop", 0));
    s.definitions.push(item("item.boots", equipment(extra)));
    let mut commands = vec![(1, 1, pick(1, 2))];
    for (i, &at) in casts.iter().enumerate() {
        let x = if i % 2 == 0 { 110 } else { 100 };
        commands.push((at, 1, cast_at_point(1, "item-0", x, 100)));
    }
    let played = Script::new(
        "charges",
        s,
        vec![
            placed("a", "unit.hero", 100.0, 100.0, 1),
            placed("b", "item.boots", 100.0, 101.0, 0),
        ],
        ticks,
        commands,
    )
    .play();
    let left = played
        .entity("a")
        .equipment
        .as_ref()
        .and_then(|q| q.runtime.first().cloned().flatten())
        .and_then(|r| r.charges);
    (played.of(EventKind::Teleported).len(), left)
}

#[test]
fn a_charged_item_spends_a_charge_a_use_and_waits_at_none() {
    let (hopped, left) = hops(json!({"charges": 2}), &[10, 30, 50], 70);
    assert_eq!(hopped, 2, "two charges, two uses");
    assert_eq!(left, Some(0), "the item stays, empty");
}

#[test]
fn charges_come_back_over_time() {
    let (hopped, _) = hops(
        json!({"charges": 1, "maxCharges": 1, "regainTicks": 40}),
        &[10, 30, 80],
        100,
    );
    assert_eq!(hopped, 2, "the second use waits for the charge to return");
}

#[test]
fn items_that_stack_join_one_slot() {
    let mut s = Spec::default();
    s.definitions.push(item(
        "item.berries",
        json!({"type": "consumable", "heal": 5, "charges": 3, "stacks": true}),
    ));
    let played = Script::new(
        "stack",
        s,
        vec![
            placed("a", "unit.hero", 100.0, 100.0, 1),
            placed("b", "item.berries", 100.0, 101.0, 0),
            placed("c", "item.berries", 101.0, 100.0, 0),
        ],
        60,
        vec![(1, 1, pick(1, 2)), (20, 1, pick(1, 3))],
    )
    .play();
    let q = played.entity("a").equipment.clone().expect("items");
    assert_eq!(q.slots.iter().flatten().count(), 1, "{:?}", played.errors());
    let charges = q.runtime.first().cloned().flatten().and_then(|r| r.charges);
    assert_eq!(charges, Some(6));
}

#[test]
fn a_wand_fills_from_enemy_spells_near_and_heals_by_every_charge() {
    let mut s = Spec::default();
    s.abilities.push(spell(
        "ability.test.bolt",
        "unit",
        &["enemy"],
        12,
        0,
        20,
        2,
        2,
        json!([{"op": "damage", "target": "target", "amount": 5, "damageType": "spell"}]),
    ));
    s.hero.push(bind("bolt", "ability.test.bolt", 1));
    let mut gather = passive("ability.test.gather", json!([]));
    gather["triggers"] = json!([{"id": "gather", "event": "nearbyCast", "radius": 15,
        "operations": [{"op": "itemCharges", "target": "caster", "amount": 1}]}]);
    s.abilities.push(gather);
    s.abilities.push(spell(
        "ability.test.release",
        "self",
        &["ally"],
        0,
        0,
        0,
        0,
        2,
        json!([{"op": "heal", "target": "caster", "amount": 0,
            "scale": {"source": "item", "stat": "charges", "permille": 10000}}]),
    ));
    s.definitions.push(item(
        "item.wand",
        json!({"type": "equipment", "damage": 0, "armor": 0, "maxHp": 0, "charges": 0, "maxCharges": 10,
            "spendAllCharges": true, "abilities": ["ability.test.gather", "ability.test.release"]}),
    ));
    let played = Script::new(
        "wand",
        s,
        vec![
            with(
                placed("a", "unit.hero", 100.0, 100.0, 1),
                json!({"initialState": {"health": 100}}),
            ),
            placed("b", "item.wand", 100.0, 101.0, 0),
            placed("c", "unit.hero", 110.0, 100.0, 2),
        ],
        140,
        vec![
            (1, 1, pick(1, 2)),
            (10, 2, cast(3, "bolt", 1)),
            (40, 2, cast(3, "bolt", 1)),
            (80, 1, cast(1, "item-0", 1)),
            (110, 1, cast(1, "item-0", 1)),
        ],
    )
    .play();
    let healed: Vec<i64> = played
        .at(EventKind::Healed, "a")
        .iter()
        .filter_map(|e| e.amount)
        .collect();
    assert_eq!(
        healed,
        vec![20],
        "two charges heal 20; the empty wand refuses: {healed:?}"
    );
}
