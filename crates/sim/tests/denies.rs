//! Denies (D221): a unit of a player's own side can be attacked only below the rules'
//! share of its health; its death then pays its foes near it a share of its experience,
//! nobody its bounty, and counts as the denier's deny. Test-owned content only.

mod abilities_fixture;

use abilities_fixture::*;
use serde_json::json;

fn attack(actor: u32, target: u32) -> serde_json::Value {
    json!({"type": "attack", "actors": [actor], "target": target, "force": true})
}

#[test]
fn a_unit_is_denied_only_below_half_health_and_its_foes_earn_half() {
    let spec = Spec {
        deny: Some(json!({"belowPermille": 500, "experiencePermille": 500})),
        ..Spec::default()
    };
    let mut script = Script::new(
        "denies",
        spec,
        vec![
            placed("h", "unit.hero", 100.0, 100.0, 1),
            placed("w", "unit.warrior", 102.0, 100.0, 1),
            placed("foe", "unit.hero", 108.0, 108.0, 2),
        ],
        320,
        vec![],
    )
    .set(20, "w", json!({"hp": 30}));
    let id = |p: &str| {
        let world =
            canopy_sim::World::new(script.content(), &script.map(), setup(false)).expect("world");
        world
            .state()
            .entities
            .iter()
            .find(|e| e.placement.as_deref() == Some(p))
            .map(|e| e.id.0)
            .expect("placed")
    };
    let (h, w, foe) = (id("h"), id("w"), id("foe"));
    // The foe only watches: holding, it never walks over to take the kill itself.
    script.commands = vec![
        (1, 2, json!({"type": "hold", "actors": [foe]})),
        (2, 1, attack(h, w)),
        (24, 1, attack(h, w)),
    ];
    let played = script.play();
    assert_eq!(
        played.errors(),
        ["message.cannot-deny-yet"],
        "refused while whole, accepted once under half"
    );
    assert!(!played.alive("w"), "denied");
    let farm = played.world.state().farm[&player(1)];
    assert_eq!((farm.last_hits, farm.denies), (0, 1));
    let experience = |p: &str| {
        played
            .entity(p)
            .progression
            .as_ref()
            .expect("hero")
            .experience
    };
    // A level 1 unit pays 20; denied, its foe near it earns half and its own side none.
    assert_eq!(experience("foe"), 10);
    assert_eq!(experience("h"), 0);
}
