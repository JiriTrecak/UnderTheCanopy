//! Hero play (D198, D219): a computer seat with only a hero plays it like a lane-map bot.
//! It takes a fight it wins and backs off when outnumbered, lands last hits on enemy creeps,
//! steps out of creeps hitting it, stays out of an enemy tower's reach with no creeps to
//! tank it, joins a fight an ally is in, rotates to gank a lane where an ally fights,
//! defends a tower on another lane, teleports to a far lane; two computer heroes laning
//! against each other play the same match twice. Test-owned
//! content only: the combat fixture's hero and swordsman, a crewed tower, a bounty.

mod combat_fixture;

use canopy_content::{Content, map::UtcMap, placement::Owner, testing::DataFolder};
use canopy_sim::{MatchSetup, Slot, SlotKind, World, entity::EntityId, orders::Order};
use combat_fixture::*;
use serde_json::{Value, json};
use std::sync::{Arc, OnceLock};

const HERO: &str = "unit.hero";
const CREEP: &str = "unit.swordsman";
const TOWER: &str = "building.spire";
const GOLD: &str = "item.gold";
const TELEPORT: &str = "item.homeward";
/// The hero seats' homes: west and east.
const WEST: (f64, f64) = (20.5, 128.5);
const EAST: (f64, f64) = (236.5, 128.5);

/// The combat fixture with starts of no fort or units, creeps that pay a bounty and a
/// tower whose crew shoots 8 cells.
fn content() -> Arc<Content> {
    static CONTENT: OnceLock<Arc<Content>> = OnceLock::new();
    CONTENT
        .get_or_init(|| {
            let mut game = game();
            game["rules"]["startingSetup"] = json!({"id": "setup.test", "fort": null,
                "inventory": {GOLD: 5}, "units": []});
            let definitions = game["definitions"].as_array_mut().expect("definitions");
            for d in definitions.iter_mut() {
                if d["id"] == CREEP {
                    d["bounty"] = json!([{"item": GOLD, "amount": 20}]);
                }
                // Levels up to 8, for modes that wait for them (roaming, defending far).
                if d["id"] == HERO {
                    let levels = d["behaviors"]["progression"]["levels"]
                        .as_array_mut()
                        .expect("levels");
                    for n in 4..=8u32 {
                        levels.push(json!({"experience": n * 150, "maxHp": 200 + n * 60,
                            "damage": 11 + n * 4, "armor": 3, "cooldownTicks": 36, "maxMana": 0,
                            "healthRegenPerSecond": 0, "manaRegenPerSecond": 0}));
                    }
                }
            }
            let named = |id: &str, kind: &str, extra: Value| {
                let mut d = json!({"id": id, "kind": kind, "name": id, "description": "",
                    "asset": "asset.model", "icon": "asset.icon"});
                for (k, v) in extra.as_object().expect("object") {
                    d[k] = v.clone();
                }
                d
            };
            definitions.push(named(GOLD, "item", json!({"currency": true, "stackLimit": 10000})));
            definitions.push(named(
                "unit.gunner",
                "unit",
                json!({"body": {"maxHp": 50, "armor": 0, "armorType": "armor.light"}, "supplyCost": 0,
                    "vision": 12, "selectable": false,
                    "dimensions": {"radius": 0.4, "height": 1.5, "formationSpacing": 1.2},
                    "behaviors": {"combat": {"damage": 30, "damageType": "damage.pierce", "range": 8.0,
                        "cooldownTicks": 30, "aggroRange": 9,
                        "attack": {"windupTicks": 6, "recoveryTicks": 6, "rangeBuffer": 0.75},
                        "projectile": {"speed": 30}}}}),
            ));
            definitions.push(named(
                TOWER,
                "building",
                json!({"body": {"maxHp": 3000, "armor": 0, "armorType": "armor.structure"},
                    "footprint": {"width": 4, "depth": 4}, "entrance": {"x": 0.5, "y": 2.5}, "vision": 12,
                    "garrison": {"capacity": 1, "accepts": [], "height": 3.0, "crew": "unit.gunner"}}),
            ));
            // A teleport kept in a slot, Dota's scroll: to a friendly building, after a channel.
            definitions.push(named(
                TELEPORT,
                "item",
                json!({"stackLimit": 1, "itemTier": 1, "itemEffect": {"type": "consumable", "heal": 0,
                    "charges": 1, "abilities": ["ability.test.homeward"]}}),
            ));
            for d in definitions.iter_mut() {
                if d["id"] == HERO {
                    d["behaviors"]["inventory"] = json!({"slots": 6, "pickupRange": 1.5});
                    // Item uses need a caster: one unlearned binding no AI casts.
                    d["behaviors"]["abilities"] = json!({"maxMana": 100, "manaRegenPerSecond": 0,
                        "bindings": [{"id": "homeward", "ability": "ability.test.homeward",
                            "initialRank": 0, "controls": ["player"]}]});
                    for level in d["behaviors"]["progression"]["levels"]
                        .as_array_mut()
                        .expect("levels")
                    {
                        level["maxMana"] = json!(100);
                    }
                }
            }
            let homeward = json!({
                "schemaVersion": 1, "id": "ability.test.homeward", "name": "Homeward", "description": "",
                "activation": "targeted", "ranks": [{}],
                "targeting": {"kind": "unit", "relations": ["ally"], "allowSelf": false, "alive": true,
                    "visible": true, "range": 4096, "outOfRange": "reject", "includeBuildings": true,
                    "filter": {"buildings": true}},
                "cast": {"prepareTicks": 120, "recoverTicks": 4,
                    "cost": {"resource": "mana", "amount": 0, "commit": "release"},
                    "cooldown": {"ticks": 3200, "start": "release", "scope": "ability"},
                    "cancelBeforeRelease": "refund",
                    "revalidateAtRelease": ["caster", "target", "range", "visibility", "relationship"]},
                "onRelease": [{"op": "teleport", "target": "caster", "amount": 8, "destination": "target",
                    "preserveOffset": false}],
                "presentation": "presentation.test.homeward",
            });
            let mut folder = DataFolder::new(game, records());
            folder.abilities = json!({"schemaVersion": 1, "abilities": [homeward], "presentations": [
                {"schemaVersion": 1, "id": "presentation.test.homeward",
                    "animations": {"prepare": "attack", "release": "attack", "recover": "idle", "fallback": "idle"},
                    "effects": []}]});
            Arc::new(
                folder
                    .load("sim-ai-heroes")
                    .unwrap_or_else(|errors| panic!("{errors}")),
            )
        })
        .clone()
}

/// A lane: player 1 (the AI, west) and player 2 (east, idle) have homes; player 3 (west's
/// colony) and player 4 (east's colony) hold creeps, towers and each side's vital hall far
/// off; player 5 is a west ally that never acts.
fn lane(entities: Vec<Value>) -> World {
    lane_with(entities, SlotKind::Human)
}

/// [`lane`] with player 2 played by `east`.
fn lane_with(mut entities: Vec<Value>, east: SlotKind) -> World {
    for (id, x, player) in [("west-hall", 29.5, 3), ("east-hall", 225.5, 4)] {
        let mut hall = placed(id, "building.hall", x, 29.5, player);
        hall["vital"] = json!(true);
        entities.push(hall);
    }
    let mut doc = document(entities, vec![], flat());
    doc["initialExploration"] = json!("explored");
    doc["playerStarts"] = json!([
        {"player": 1, "x": WEST.0, "z": WEST.1},
        {"player": 2, "x": EAST.0, "z": EAST.1},
    ]);
    let map = UtcMap::from_value(doc, "heroes.utcmap").unwrap_or_else(|e| panic!("{e}"));
    let slot = |player: u8, kind: SlotKind, team: u8| Slot {
        difficulty: Default::default(),
        player,
        kind,
        name: None,
        team: Some(team),
        hero: None,
        race: None,
    };
    let setup = MatchSetup {
        seed: 5,
        slots: vec![
            slot(0, SlotKind::Ai, 0),
            slot(1, east, 1),
            slot(2, SlotKind::Human, 0),
            slot(3, SlotKind::Human, 1),
            slot(4, SlotKind::Human, 0),
        ],
        ..Default::default()
    };
    World::new(content(), &map, setup).unwrap_or_else(|e| panic!("{e}"))
}

fn run(world: &mut World, ticks: u32) {
    for _ in 0..ticks {
        world.step();
    }
}

fn cell(world: &World, placement: &str) -> (f64, f64) {
    let e = entity(world, placement);
    (
        f64::from(e.position.x) / 1000.0,
        f64::from(e.position.y) / 1000.0,
    )
}

fn apart(a: (f64, f64), b: (f64, f64)) -> f64 {
    (canopy_sim::math::sq(a.0 - b.0) + canopy_sim::math::sq(a.1 - b.1)).sqrt()
}

fn gold(world: &World, owner: Owner) -> u32 {
    world
        .state()
        .wallets
        .get(&owner)
        .and_then(|w| w.iter().find(|(k, _)| k.as_str() == GOLD).map(|(_, &n)| n))
        .unwrap_or(0)
}

/// A hero placement starting at `level` (the test levels' experience).
fn leveled(id: &str, x: f64, y: f64, player: u8, level: u32) -> Value {
    let mut p = placed(id, HERO, x, y, player);
    p["initialState"] = json!({"experience": level * 150});
    p
}

fn set_hp(world: &mut World, placement: &str, hp: u32) {
    let id = EntityId(id(world, placement));
    world.state_mut().entities.get_mut(id).expect("entity").hp = Some(hp);
}

#[test]
fn a_hero_takes_a_fight_it_wins_and_backs_off_from_three() {
    // One against a badly hurt one: a clear edge, so it fights.
    let mut world = lane(vec![
        placed("me", HERO, 118.0, 128.0, 1),
        placed("foe", HERO, 125.0, 128.0, 2),
    ]);
    set_hp(&mut world, "foe", 60);
    run(&mut world, 60);
    let foe = id(&world, "foe");
    let fights = matches!(entity(&world, "me").unit.as_ref().and_then(|u| u.order.as_ref()),
        Some(Order::Attack { target, .. }) if target.0 == foe)
        || !alive(&world, "foe");
    assert!(fights, "a fight it wins is taken");

    // One against three: it backs off toward home instead of feeding.
    let mut world = lane(vec![
        placed("me", HERO, 118.0, 128.0, 1),
        placed("foe-1", HERO, 126.0, 127.0, 2),
        placed("foe-2", HERO, 126.0, 129.0, 2),
        placed("foe-3", HERO, 127.0, 128.0, 2),
    ]);
    run(&mut world, 200);
    assert!(alive(&world, "me"), "the outnumbered hero lives");
    assert!(
        apart(cell(&world, "me"), (126.0, 128.0)) > 15.0,
        "it backs away from the three: {:?}",
        cell(&world, "me")
    );
    assert!(cell(&world, "me").0 < 118.0, "toward home");

    // Low on health, it goes home to heal even against one.
    let mut world = lane(vec![
        placed("me", HERO, 118.0, 128.0, 1),
        placed("foe", HERO, 126.0, 128.0, 2),
    ]);
    set_hp(&mut world, "me", 40);
    run(&mut world, 200);
    assert!(alive(&world, "me"));
    assert!(cell(&world, "me").0 < 100.0, "it heads home to heal");
}

#[test]
fn a_hero_lands_the_last_hit_on_a_dying_enemy_creep() {
    // Its wave fights theirs; a nearer enemy creep is whole, a farther one nearly dead.
    let mut world = lane(vec![
        placed("me", HERO, 110.0, 128.0, 1),
        placed("ally-1", CREEP, 112.0, 127.0, 3),
        placed("ally-2", CREEP, 112.0, 129.0, 3),
        placed("whole", CREEP, 113.0, 128.0, 4),
        placed("dying", CREEP, 115.0, 131.0, 4),
    ]);
    set_hp(&mut world, "dying", 9);
    let before = gold(&world, Owner::Player(0));
    run(&mut world, 60);
    assert!(!alive(&world, "dying"));
    assert_eq!(
        gold(&world, Owner::Player(0)),
        before + 20,
        "the hero's blow took the bounty"
    );
}

#[test]
fn a_hero_leaves_an_enemy_towers_reach_with_no_creeps_to_tank_it() {
    let mut world = lane(vec![
        placed("tower", TOWER, 129.5, 129.5, 4),
        placed("me", HERO, 123.0, 128.0, 1),
    ]);
    run(&mut world, 160);
    assert!(alive(&world, "me"));
    // Its reach: the crew's 8 cells past the footprint's half.
    assert!(
        apart(cell(&world, "me"), cell(&world, "tower")) > 10.0,
        "out of the tower's reach: {:?}",
        cell(&world, "me")
    );
    assert_eq!(hp(&world, "tower"), 3000, "it never dives the tower alone");
}

#[test]
fn a_hero_joins_the_fight_an_ally_is_in() {
    // An allied hero (player 5's, never acting) trades blows with an enemy hero nearby.
    let mut world = lane(vec![
        placed("me", HERO, 96.0, 128.0, 1),
        placed("friend", HERO, 112.0, 128.0, 5),
        placed("foe", HERO, 114.0, 128.0, 2),
    ]);
    let foe = id(&world, "foe");
    let mut joined = false;
    for _ in 0..30 {
        run(&mut world, 10);
        let attacking = matches!(
            entity(&world, "me").unit.as_ref().and_then(|u| u.order.as_ref()),
            Some(Order::Attack { target, .. }) if target.0 == foe
        );
        if attacking || !alive(&world, "foe") {
            joined = true;
            break;
        }
    }
    assert!(joined, "the hero comes to its ally's fight");
}

#[test]
fn two_computer_heroes_lane_the_same_way_twice() {
    // Both sides' heroes, waves and a tower each: last hits, trades, retreats and towers.
    let entities = || {
        let mut out = vec![
            placed("west", HERO, 100.0, 128.0, 1),
            placed("east", HERO, 150.0, 128.0, 2),
            placed("west-tower", TOWER, 95.5, 131.5, 3),
            placed("east-tower", TOWER, 155.5, 131.5, 4),
        ];
        for i in 0..4 {
            let y = 125.0 + 2.0 * f64::from(i);
            out.push(placed(&format!("w{i}"), CREEP, 118.0, y, 3));
            out.push(placed(&format!("e{i}"), CREEP, 132.0, y, 4));
        }
        out
    };
    let fingerprints = || {
        let mut world = lane_with(entities(), SlotKind::Ai);
        (0..1200)
            .map(|_| {
                world.step();
                world.fingerprint()
            })
            .collect::<Vec<u32>>()
    };
    assert_eq!(fingerprints(), fingerprints());
}

#[test]
fn a_hero_steps_out_of_enemy_creeps_hitting_it() {
    // Alone in the enemy wave, no allied creeps to share the blows.
    let mut entities = vec![placed("me", HERO, 118.0, 128.0, 1)];
    for i in 0..4 {
        let y = 126.0 + f64::from(i);
        entities.push(placed(&format!("e{i}"), CREEP, 120.0, y, 4));
    }
    let mut world = lane(entities);
    run(&mut world, 240);
    assert!(alive(&world, "me"), "it leaves before the wave kills it");
    assert!(
        cell(&world, "me").0 < 105.0,
        "it backs off toward home: {:?}",
        cell(&world, "me")
    );
}

#[test]
fn a_hero_rotates_to_gank_a_lane_where_an_ally_fights() {
    // Mid at level 6, within a gank's reach (OpenHyperAI's 4000 units of the map, scaled);
    // on the left lane the enemy wave presses an ally under its tower.
    let mut entities = vec![
        leveled("me", 80.0, 100.0, 1, 6),
        placed("tower", TOWER, 81.5, 61.5, 3),
        placed("friend", HERO, 92.0, 62.0, 5),
        placed("foe", HERO, 99.0, 58.0, 2),
    ];
    for i in 0..3 {
        let x = 94.0 + 2.0 * f64::from(i);
        entities.push(placed(&format!("w{i}"), CREEP, x, 61.0, 3));
        entities.push(placed(&format!("e{i}"), CREEP, x + 3.0, 59.0, 4));
    }
    let mut world = lane(entities);
    let start = apart(cell(&world, "me"), cell(&world, "friend"));
    run(&mut world, 400);
    let now = apart(cell(&world, "me"), cell(&world, "friend"));
    assert!(
        now < start - 20.0,
        "it walks over to the ally's lane: {start:.0} -> {now:.0} cells"
    );
}

#[test]
fn a_hero_defends_a_tower_on_another_lane() {
    // Its own lane is quiet; an enemy hero and its wave are at an allied tower on the left,
    // within reach of it (without a teleport, far defenders are not called).
    let mut entities = vec![
        leveled("me", 70.0, 96.0, 1, 6),
        placed("tower", TOWER, 91.5, 61.5, 3),
        placed("foe", HERO, 96.0, 58.0, 2),
    ];
    for i in 0..4 {
        entities.push(placed(
            &format!("e{i}"),
            CREEP,
            95.0 + f64::from(i),
            62.0,
            4,
        ));
    }
    let mut world = lane(entities);
    set_hp(&mut world, "tower", 2000);
    let start = apart(cell(&world, "me"), cell(&world, "tower"));
    run(&mut world, 400);
    let now = apart(cell(&world, "me"), cell(&world, "tower"));
    assert!(
        now < start - 20.0,
        "it comes to the tower's defence: {start:.0} -> {now:.0} cells"
    );
}

#[test]
fn a_hero_teleports_to_its_far_lane() {
    // At home with a teleport at its feet; its lane's wave and tower far ahead.
    let mut entities = vec![
        placed("me", HERO, 22.0, 128.0, 1),
        placed("seed", TELEPORT, 23.0, 128.0, 0),
        placed("tower", TOWER, 151.5, 129.5, 3),
    ];
    for i in 0..3 {
        entities.push(placed(
            &format!("w{i}"),
            CREEP,
            157.0,
            127.0 + f64::from(i),
            3,
        ));
    }
    let mut world = lane(entities);
    run(&mut world, 500);
    // Walking it would be near 40 now (4 cells a second).
    assert!(
        cell(&world, "me").0 > 120.0,
        "it teleports to the lane: {:?}",
        cell(&world, "me")
    );
}
