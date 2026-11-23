//! Items that carry abilities (D207): the item's use is cast like a hero's own ability and
//! cools down on the hero, its passives work while it is carried, and an ability consumable
//! spends its charges. Test-owned content only.

mod abilities_fixture;

use abilities_fixture::*;
use canopy_sim::abilities::EventKind;
use serde_json::{Value, json};

fn pick(actor: u32, target: u32, append: bool) -> Value {
    json!({"type": "pickup", "actor": actor, "target": target, "append": append})
}

fn spec() -> Spec {
    let mut spec = Spec::default();
    // The hero is a caster of its own.
    spec.abilities.push(spell(
        "ability.test.bolt",
        "unit",
        &["enemy"],
        8,
        10,
        40,
        4,
        4,
        json!([{"op": "damage", "target": "target", "amount": 5, "damageType": "spell"}]),
    ));
    spec.hero.push(bind("bolt", "ability.test.bolt", 1));
    let mut blink = spell(
        "ability.test.blink",
        "point",
        &["ally"],
        30,
        20,
        200,
        0,
        4,
        json!([{"op": "teleport", "target": "caster", "amount": 0, "destination": "point", "preserveOffset": false}]),
    );
    blink["targeting"]["radius"] = json!(1);
    blink["targeting"]["visible"] = json!(false);
    spec.abilities.push(blink);
    let mut dodge = passive("ability.test.dodge", json!([]));
    dodge["combatModifiers"] = json!({"evasionPermille": 1000});
    spec.abilities.push(dodge);
    let mut shell = passive("ability.test.shell", json!([]));
    shell["combatModifiers"] = json!({"block": {"chancePermille": 1000, "amount": 1000}});
    spec.abilities.push(shell);
    let equipment = |abilities: &[&str]| json!({"type": "equipment", "damage": 0, "armor": 0, "maxHp": 0, "abilities": abilities});
    spec.definitions
        .push(item("item.blink", equipment(&["ability.test.blink"])));
    spec.definitions
        .push(item("item.cloak", equipment(&["ability.test.dodge"])));
    spec.definitions
        .push(item("item.shell", equipment(&["ability.test.shell"])));
    spec.definitions.push(item(
        "item.seeds",
        json!({"type": "consumable", "heal": 0, "charges": 2, "abilities": ["ability.test.blink"]}),
    ));
    spec
}

#[test]
fn an_items_use_is_cast_like_an_ability_and_cools_down_on_the_hero() {
    let entities = vec![
        placed("a", "unit.hero", 100.0, 100.0, 1),
        placed("b", "item.blink", 100.0, 101.0, 0),
    ];
    let played = Script::new(
        "item-blink",
        spec(),
        entities,
        120,
        vec![
            (1, 1, pick(1, 2, false)),
            (20, 1, cast_at_point(1, "item-0", 120, 110)),
            (60, 1, cast_at_point(1, "item-0", 100, 100)),
        ],
    )
    .play();
    let a = played.entity("a").position;
    assert_eq!(
        (a.x / 1000, a.y / 1000),
        (120, 110),
        "{}\n{:?}",
        played.dump(),
        played.errors()
    );
    assert_eq!(played.of(EventKind::Teleported).len(), 1);
    assert!(
        played
            .errors()
            .iter()
            .any(|e| e == "message.ability-is-cooling-down")
    );
}

#[test]
fn an_items_passive_works_while_it_is_carried() {
    let hurt = |carried: bool| {
        let mut entities = vec![placed("a", "unit.hero", 100.0, 100.0, 1)];
        let mut script = Vec::new();
        if carried {
            entities.push(placed("b", "item.cloak", 100.0, 101.0, 0));
            script.push((1, 1, pick(1, 2, false)));
        }
        entities.push(placed("f", "unit.warrior", 105.0, 100.0, 2));
        let played = Script::new("item-cloak", spec(), entities, 200, script).play();
        played.hp("a") < 300
    };
    assert!(hurt(false), "the warrior wounds a hero without the cloak");
    assert!(!hurt(true), "every blow misses the hero with it");
}

#[test]
fn damage_block_takes_its_amount_off_every_blow() {
    let mut entities = vec![
        placed("a", "unit.hero", 100.0, 100.0, 1),
        placed("b", "item.shell", 100.0, 101.0, 0),
    ];
    entities.push(placed("f", "unit.warrior", 105.0, 100.0, 2));
    let played = Script::new(
        "item-shell",
        spec(),
        entities,
        200,
        vec![(1, 1, pick(1, 2, false))],
    )
    .play();
    assert_eq!(
        played.hp("a"),
        300,
        "a block larger than the blow leaves nothing"
    );
}

#[test]
fn an_ability_consumable_spends_its_charges() {
    let entities = vec![
        placed("a", "unit.hero", 100.0, 100.0, 1),
        placed("b", "item.seeds", 100.0, 101.0, 0),
    ];
    let mut s = spec();
    // No cooldown between the seeds' two uses.
    s.abilities[1]["cast"]["cooldown"]["ticks"] = json!(0);
    let played = Script::new(
        "item-seeds",
        s,
        entities,
        120,
        vec![
            (1, 1, pick(1, 2, false)),
            (20, 1, cast_at_point(1, "item-0", 110, 100)),
            (50, 1, cast_at_point(1, "item-0", 110, 110)),
            (80, 1, cast_at_point(1, "item-0", 100, 100)),
        ],
    )
    .play();
    assert_eq!(
        played.of(EventKind::Teleported).len(),
        2,
        "{}",
        played.dump()
    );
    let a = played.entity("a");
    assert_eq!((a.position.x / 1000, a.position.y / 1000), (110, 110));
    assert!(
        a.equipment
            .as_ref()
            .is_none_or(|q| q.slots.iter().all(Option::is_none)),
        "the seeds are used up"
    );
}

#[test]
fn spell_lifesteal_heals_by_the_damage_of_spells_only() {
    // The same fight with and without the mask: the hero's bolt heals it only with it.
    let healed = |modifiers: Value| {
        let mut s = spec();
        s.definitions.push(item(
            "item.mask",
            json!({"type": "equipment", "damage": 0, "armor": 0, "maxHp": 0, "modifiers": modifiers}),
        ));
        let entities = vec![
            with(
                placed("a", "unit.hero", 100.0, 100.0, 1),
                json!({"initialState": {"health": 100}}),
            ),
            placed("b", "item.mask", 100.0, 101.0, 0),
            placed("f", "unit.warrior", 104.0, 100.0, 2),
        ];
        let played = Script::new(
            "item-mask",
            s,
            entities,
            40,
            vec![(1, 1, pick(1, 2, false)), (10, 1, cast(1, "bolt", 3))],
        )
        .play();
        played.hp("a")
    };
    let with_mask = healed(json!({"spellLifestealPermille": 1000}));
    let without = healed(json!({}));
    // What the bolt dealt after resistances comes back: some, never more than its 5.
    assert!(
        with_mask > without && with_mask <= without + 5,
        "{with_mask} against {without}"
    );
}
