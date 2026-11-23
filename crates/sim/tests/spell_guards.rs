//! The rules the last of Dota's items needed (D212): targeted spells turned away or sent
//! back, triggers on the holder's own spells, images, items that swap themselves, ability
//! upgrades, spell block and split shots. Test-owned content only.

mod abilities_fixture;

use abilities_fixture::*;
use canopy_sim::abilities::EventKind;
use serde_json::{Value, json};

fn bolt(id: &str, damage: u32) -> Value {
    spell(
        id,
        "unit",
        &["enemy"],
        8,
        10,
        30,
        4,
        4,
        json!([{"op": "damage", "target": "target", "amount": damage, "damageType": "spell"}]),
    )
}

fn spec() -> Spec {
    let mut spec = Spec::default();
    spec.abilities.push(bolt("ability.test.bolt", 5));
    spec.hero.push(bind("bolt", "ability.test.bolt", 1));
    spec
}

/// A passive with one trigger.
fn reacting(id: &str, trigger: Value) -> Value {
    let mut a = passive(id, json!([]));
    a["triggers"] = json!([trigger]);
    a
}

/// The hero bolts the enemy caster twice; the spell events that reached each side.
fn duel(spec: Spec) -> (usize, usize) {
    let entities = vec![
        placed("a", "unit.hero", 100.0, 100.0, 1),
        placed("f", "unit.caster", 106.0, 100.0, 2),
    ];
    let played = Script::new(
        "spell-guards",
        spec,
        entities,
        100,
        vec![(10, 1, cast(1, "bolt", 2)), (60, 1, cast(1, "bolt", 2))],
    )
    .play();
    (
        played.at(EventKind::Damaged, "a").len(),
        played.at(EventKind::Damaged, "f").len(),
    )
}

#[test]
fn a_blocking_trigger_turns_one_spell_away_and_a_reflecting_one_sends_each_back() {
    assert_eq!(duel(spec()), (0, 2), "both bolts land without a guard");
    let mut blocking = spec();
    blocking.abilities.push(reacting(
        "ability.test.sphere",
        json!({"id": "guard", "event": "targeted", "block": true, "cooldownTicks": 200, "operations": []}),
    ));
    blocking
        .caster
        .push(bind("sphere", "ability.test.sphere", 1));
    assert_eq!(
        duel(blocking),
        (0, 1),
        "the first bolt is blocked, the second lands"
    );
    let mut mirror = spec();
    mirror.abilities.push(reacting(
        "ability.test.mirror",
        json!({"id": "mirror", "event": "targeted", "reflect": true, "operations": []}),
    ));
    mirror.caster.push(bind("mirror", "ability.test.mirror", 1));
    assert_eq!(duel(mirror), (2, 2), "each bolt lands and comes back");
}

#[test]
fn a_cast_trigger_runs_on_the_enemy_its_holder_aims_at() {
    let mut s = spec();
    s.abilities.push(reacting(
        "ability.test.brand",
        json!({"id": "brand", "event": "cast", "cooldownTicks": 200,
            "operations": [{"op": "damage", "target": "target", "amount": 7, "damageType": "spell"}]}),
    ));
    s.hero.push(bind("brand", "ability.test.brand", 1));
    assert_eq!(duel(s).1, 3, "two bolts and one brand while it cools down");
}

#[test]
fn images_copy_their_hero_and_vanish_without_a_trace() {
    let mut s = spec();
    s.abilities.push(spell(
        "ability.test.images",
        "self",
        &["ally"],
        0,
        10,
        40,
        0,
        4,
        json!([{"op": "illusion", "target": "caster", "amount": 2, "durationTicks": 40,
            "damageDealtPermille": 330, "damageTakenPermille": 3000, "radius": 2}]),
    ));
    s.hero.push(bind("images", "ability.test.images", 1));
    let heroes = |ticks: u32| {
        let played = Script::new(
            "images",
            s.clone(),
            vec![placed("a", "unit.hero", 100.0, 100.0, 1)],
            ticks,
            vec![(5, 1, cast(1, "images", 1))],
        )
        .play();
        let hero = played.entity("a").definition;
        let all: Vec<_> = played
            .world
            .state()
            .entities
            .iter()
            .filter(|e| e.definition == hero)
            .map(|e| {
                (
                    canopy_sim::abilities::actor::illusion(e).is_some(),
                    e.fallen,
                )
            })
            .collect();
        (all, played.hp("a"))
    };
    let (during, _) = heroes(25);
    assert_eq!(
        during.iter().filter(|(image, _)| *image).count(),
        2,
        "{during:?}"
    );
    let (after, hp) = heroes(80);
    assert_eq!(
        after,
        vec![(false, false)],
        "the images are gone, not fallen"
    );
    assert_eq!(hp, 300);
}

#[test]
fn an_items_use_can_swap_it_for_another_and_an_item_can_upgrade_an_ability() {
    let mut s = spec();
    s.abilities.push(spell(
        "ability.test.shift",
        "self",
        &["ally"],
        0,
        0,
        10,
        0,
        2,
        json!([{"op": "replaceItem", "target": "caster", "amount": 1, "into": "item.treads-b"}]),
    ));
    s.abilities.push(bolt("ability.test.bolt-awakened", 40));
    s.hero[0]["upgrades"] = json!([{"by": "sigil", "ability": "ability.test.bolt-awakened"}]);
    let equipment = |extra: Value| {
        with(
            json!({"type": "equipment", "damage": 0, "armor": 0, "maxHp": 0}),
            extra,
        )
    };
    s.definitions.push(item(
        "item.treads-a",
        equipment(json!({"abilities": ["ability.test.shift"]})),
    ));
    s.definitions.push(item(
        "item.treads-b",
        equipment(json!({"upgrades": ["sigil"]})),
    ));
    let played = Script::new(
        "swap",
        s,
        vec![
            placed("a", "unit.hero", 100.0, 100.0, 1),
            placed("b", "item.treads-a", 100.0, 101.0, 0),
            placed("f", "unit.caster", 106.0, 100.0, 2),
        ],
        80,
        vec![
            (
                1,
                1,
                json!({"type": "pickup", "actor": 1, "target": 2, "append": false}),
            ),
            (15, 1, cast(1, "item-0", 1)),
            (40, 1, cast(1, "bolt", 3)),
        ],
    )
    .play();
    let slot = played
        .entity("a")
        .equipment
        .as_ref()
        .and_then(|q| q.slots[0]);
    let catalog = played.world.catalog();
    assert_eq!(
        slot.map(|d| catalog.id(d).as_str()),
        Some("item.treads-b"),
        "{:?}",
        played.errors()
    );
    let hit = played.at(EventKind::Damaged, "f");
    assert!(
        hit.iter().any(|e| e.amount.unwrap_or(0) > 5),
        "the awakened bolt hits harder: {hit:?}"
    );
}

#[test]
fn a_spell_block_takes_heavy_spells_only() {
    let mut s = spec();
    s.abilities.push(bolt("ability.test.spark", 2));
    s.hero.push(bind("spark", "ability.test.spark", 1));
    let mut beads = passive("ability.test.beads", json!([]));
    beads["combatModifiers"] =
        json!({"block": {"chancePermille": 1000, "amount": 100, "of": "spells", "over": 3}});
    s.abilities.push(beads);
    s.caster.push(bind("beads", "ability.test.beads", 1));
    let played = Script::new(
        "beads",
        s,
        vec![
            placed("a", "unit.hero", 100.0, 100.0, 1),
            placed("f", "unit.caster", 106.0, 100.0, 2),
        ],
        60,
        vec![(10, 1, cast(1, "bolt", 2)), (30, 1, cast(1, "spark", 2))],
    )
    .play();
    let dealt: Vec<i64> = played
        .at(EventKind::Damaged, "f")
        .iter()
        .map(|e| e.amount.unwrap_or(0))
        .collect();
    assert_eq!(dealt.len(), 2);
    assert_eq!(dealt[0], 0, "the bolt's 5 is over 3: blocked");
    assert!(dealt[1] > 0, "the spark's 2 is not: {dealt:?}");
}

#[test]
fn a_split_shot_hits_the_enemies_beside_its_target() {
    let wounded = |split: bool| {
        let mut s = Spec::default();
        if split {
            let mut volley = passive("ability.test.volley", json!([]));
            volley["combatModifiers"] =
                json!({"split": {"targets": 2, "radius": 4, "damagePermille": 1000}});
            s.abilities.push(volley);
            s.archer.push(bind("volley", "ability.test.volley", 1));
        }
        let entities = vec![
            placed("a", "unit.archer", 100.0, 100.0, 1),
            placed("x", "unit.golem", 109.0, 100.0, 2),
            placed("y", "unit.golem", 109.0, 102.0, 2),
            placed("z", "unit.golem", 109.0, 98.0, 2),
        ];
        let played = Script::new("volley", s, entities, 60, Vec::new()).play();
        ["x", "y", "z"]
            .iter()
            .filter(|p| played.hp(p) < 200)
            .count()
    };
    assert_eq!(wounded(false), 1);
    assert_eq!(wounded(true), 3);
}

#[test]
fn a_gust_carries_its_caster_and_a_push_drives_a_unit_away() {
    let mut s = spec();
    let mut gust = spell(
        "ability.test.gust",
        "point",
        &["ally"],
        20,
        0,
        40,
        0,
        2,
        json!([{"op": "pull", "target": "caster", "amount": 800, "toward": "point"}]),
    );
    gust["targeting"]["radius"] = json!(1);
    gust["targeting"]["visible"] = json!(false);
    s.abilities.push(gust);
    s.hero.push(bind("gust", "ability.test.gust", 1));
    s.abilities.push(spell(
        "ability.test.shove",
        "unit",
        &["enemy"],
        8,
        0,
        40,
        0,
        2,
        json!([{"op": "pull", "target": "target", "amount": 500, "toward": "caster", "away": true}]),
    ));
    s.hero.push(bind("shove", "ability.test.shove", 1));
    let gusted = Script::new(
        "gust",
        s.clone(),
        vec![placed("a", "unit.hero", 100.0, 100.0, 1)],
        12,
        vec![(2, 1, cast_at_point(1, "gust", 115, 100))],
    )
    .play();
    let a = gusted.entity("a").position;
    assert!(a.x / 1000 >= 107, "the gust carried the hero: {a:?}");
    let shoved = Script::new(
        "shove",
        s,
        vec![
            placed("a", "unit.hero", 100.0, 100.0, 1),
            placed("f", "unit.golem", 104.0, 100.0, 2),
        ],
        8,
        vec![(2, 1, cast(1, "shove", 2))],
    )
    .play();
    let f = shoved.entity("f").position;
    assert!(f.x / 1000 >= 108, "the shove drove the golem off: {f:?}");
}

#[test]
fn a_conditional_trigger_waits_for_its_condition_before_cooling_down() {
    // Hits above half health leave the ward be; the first below it heals the hero, once.
    let mut s = spec();
    s.abilities.push(reacting(
        "ability.test.last-stand",
        json!({"id": "stand", "event": "damaged", "cooldownTicks": 4000,
            "condition": {"kind": "resource", "of": "caster", "resource": "health",
                "measure": "fractionPermille", "comparison": "lt", "value": 500},
            "operations": [{"op": "heal", "target": "caster", "amount": 100}]}),
    ));
    s.hero.push(bind("stand", "ability.test.last-stand", 1));
    let played = Script::new(
        "last-stand",
        s,
        vec![
            with(
                placed("a", "unit.hero", 100.0, 100.0, 1),
                json!({"initialState": {"health": 200}}),
            ),
            placed("f", "unit.golem", 102.0, 100.0, 2),
        ],
        600,
        Vec::new(),
    )
    .play();
    let healed: i64 = played
        .at(EventKind::Healed, "a")
        .iter()
        .filter_map(|e| e.amount)
        .sum();
    assert!(healed > 0, "the ward saved the hero once it fell low");
    assert_eq!(played.at(EventKind::Healed, "a").len(), 1);
}
