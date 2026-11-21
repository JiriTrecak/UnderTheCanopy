//! What a map's script and rules can do beyond a campaign mission (D198): units created by
//! definition and walked along routes, deaths heard as events, heroes revived, verdicts for
//! a player's team, vital buildings and skirmish rules on a map with a script.

mod mission_fixture;

use canopy_content::placement::Owner;
use canopy_sim::{MatchSetup, Slot, SlotKind, World, entity::Milli};
use mission_fixture::*;
use serde_json::json;

fn cell(world: &World, placement: &str) -> (f64, f64) {
    let e = entity(world, placement).unwrap_or_else(|| panic!("{placement}"));
    (
        f64::from(e.position.x) / f64::from(Milli::CELL),
        f64::from(e.position.y) / f64::from(Milli::CELL),
    )
}

#[test]
fn created_units_walk_their_route_and_are_listed() {
    let mut mission = Mission::new(
        r#"function on_start()
             local w = mission.create("unit.warrior", 1, 60, 70)
             mission.set("w", w)
             mission.walk(w, "first", "second")
           end
           function on_tick()
             if mission.tick() == 40 then
               local n = 0
               for _, u in ipairs({mission.units(1, nil, "unit.warrior")}) do n = n + 1 end
               mission.set("warriors", n)
               mission.set("owner", mission.owner(mission.get("w")))
               mission.set("definition", mission.definition(mission.get("w")))
             end
           end"#,
    );
    mission
        .regions
        .push(json!({"id": "first", "x": 70, "y": 70, "radius": 2}));
    mission
        .regions
        .push(json!({"id": "second", "x": 70, "y": 80, "radius": 2}));
    let mut world = mission.world();
    steps(&mut world, 41);
    assert_eq!(error(&world), None);
    assert_eq!(variable(&world, "w"), string("created.1"));
    // The map's guard and the created one.
    assert_eq!(variable(&world, "warriors"), int(2));
    assert_eq!(variable(&world, "owner"), int(1));
    assert_eq!(variable(&world, "definition"), string("unit.warrior"));
    steps(&mut world, 40 * 40);
    let (x, y) = cell(&world, "created.1");
    assert!(
        (x - 70.0).abs() <= 2.5 && (y - 80.0).abs() <= 2.5,
        "{x},{y}"
    );
    assert!(mission_state(&world).routes.is_empty());
}

fn mission_state(world: &World) -> &canopy_sim::mission::MissionState {
    mission(world)
}

#[test]
fn deaths_are_heard_and_fallen_heroes_revive() {
    let mut world = world(
        r#"function on_start()
             mission.damage("guard", 1000)
             mission.damage("hero", 1000)
           end
           function on_death(unit, owner, definition, killer, x, y)
             mission.set("dead." .. unit, definition .. "/" .. owner .. "/" .. tostring(killer))
             if unit == "hero" then mission.set("revive", mission.tick() + 40) end
           end
           function on_tick()
             local at = mission.get("revive")
             if at and mission.tick() >= at then
               mission.revive("hero", 50, 50)
               mission.set("revive", nil)
             end
           end"#,
    );
    steps(&mut world, 12);
    assert_eq!(error(&world), None);
    assert_eq!(variable(&world, "dead.guard"), string("unit.warrior/1/nil"));
    assert_eq!(variable(&world, "dead.hero"), string("unit.marshal/1/nil"));
    steps(&mut world, 60);
    assert_eq!(error(&world), None);
    let hero = entity(&world, "hero").expect("kept as fallen");
    assert!(!hero.fallen, "revived");
    assert_eq!(cell(&world, "hero"), (50.0, 50.0));
}

#[test]
fn a_mission_is_lost_with_its_vital_buildings() {
    let mut mission = Mission::new("function on_start() mission.damage('hall', 100000) end");
    mission.entities[3]["vital"] = json!(true);
    let mut world = mission.world();
    steps(&mut world, 8);
    let outcome = world.state().outcome.clone().expect("decided");
    assert_eq!(outcome.winner, None);
    assert_eq!(outcome.defeated, vec![Owner::Player(0)]);
}

/// Players 1 and 2 on their own teams, on a map whose script asks for skirmish rules.
fn skirmish(script: &str, vital: bool) -> World {
    let mut mission = Mission::new(script);
    mission.entities.push(json!({
        "id": "throne", "definition": "building.hall", "position": {"x": 151.5, "y": 151.5},
        "owner": "player.2", "initialState": {"construction": "complete"}, "vital": vital,
    }));
    let mut map = mission.map();
    map.mission.as_mut().unwrap().victory = Some(canopy_content::map::Victory::Skirmish);
    // Player 2's start on the building lattice: seated, it gets its hall.
    for start in &mut map.player_starts {
        start.x = 201.5;
        start.z = 201.5;
    }
    let slot = |player: u8| Slot {
        difficulty: Default::default(),
        player,
        kind: SlotKind::Human,
        name: None,
        team: None,
        hero: None,
        race: None,
    };
    let setup = MatchSetup {
        seed: 7,
        slots: vec![slot(0), slot(1)],
    };
    World::new(content(), &map, setup).unwrap_or_else(|e| panic!("{e}"))
}

#[test]
fn skirmish_rules_end_when_a_team_loses_its_vital_buildings() {
    let mut world = skirmish(
        "function on_tick() if mission.tick() == 40 then mission.damage('throne', 100000) end end",
        true,
    );
    steps(&mut world, 30);
    assert_eq!(world.state().outcome, None, "both teams stand");
    steps(&mut world, 40);
    // Player 2 still holds its start's hall, but its vital throne fell.
    let outcome = world.state().outcome.clone().expect("decided");
    assert_eq!(outcome.winner, Some(Owner::Player(0)));
}

#[test]
fn a_script_puts_a_team_out_of_a_skirmish() {
    let mut world = skirmish(
        r#"function on_tick()
             if mission.tick() == 40 then
               mission.set("team", mission.team(2))
               mission.lose(2)
             end
           end"#,
        false,
    );
    steps(&mut world, 30);
    assert_eq!(world.state().outcome, None);
    steps(&mut world, 30);
    assert_eq!(error(&world), None);
    assert_eq!(variable(&world, "team"), int(2));
    let outcome = world.state().outcome.clone().expect("decided");
    assert_eq!(outcome.winner, Some(Owner::Player(0)));
}

#[test]
fn removed_entities_leave_without_dying() {
    let mut world = world(
        r#"function on_start() mission.remove("statue") end
           function on_death(unit) mission.set("died", unit) end"#,
    );
    steps(&mut world, 8);
    assert_eq!(error(&world), None);
    assert!(entity(&world, "statue").is_none());
    assert_eq!(variable(&world, "died"), None);
}
