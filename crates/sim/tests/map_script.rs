//! What a map's script and rules can do beyond a campaign mission (D198): units created by
//! definition and walked along routes, deaths heard as events, heroes revived, verdicts for
//! a player's team, vital buildings and skirmish rules on a map with a script.

mod mission_fixture;

use canopy_content::placement::Owner;
use canopy_sim::{
    MatchSetup, Slot, SlotKind, World,
    entity::Milli,
    mission::sandbox::{Handle, Kind, Scalar},
};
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
        r#"local P1 = Player.Get(1)
           Event.On(Enum.Event.MatchStart, function()
             local w = Unit.Create("unit.warrior", P1, 60, 70)
             Store.Set("w", w)
             w:IssueRoute({Region.Get("first"), Region.Get("second")})
           end)
           Event.On(Enum.Event.Tick, function(e)
             if e.tick == 40 then
               local w = Store.Get("w")
               Store.Set("warriors", #Unit.Find({owners = {P1}, definitions = {"unit.warrior"}}))
               Store.Set("owner", w:GetOwner():GetNumber())
               Store.Set("definition", w:GetDefinition())
             end
           end)"#,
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
    assert_eq!(
        variable(&world, "w"),
        Some(Scalar::Handle(Handle::new(Kind::Unit, "created.1")))
    );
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
        r#"Event.On(Enum.Event.MatchStart, function()
             Unit.Get("guard"):Damage(1000)
             Unit.Get("hero"):Damage(1000)
           end)
           Event.On(Enum.Event.UnitDied, function(e)
             local by = e.definition .. "/" .. e.owner:GetNumber() .. "/" .. tostring(e.killer)
             Store.Set("dead." .. e.unit:GetName(), by)
             if e.hero then Timer.After(1, "revive", {hero = e.unit}) end
           end)
           Event.On(Enum.Event.Timer, function(e)
             e.data.hero:Revive(50, 50)
           end, {name = "revive"})"#,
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
    let mut mission = Mission::new(
        "Event.On(Enum.Event.MatchStart, function() Unit.Get('hall'):Damage(100000) end)",
    );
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
        ..Default::default()
    };
    World::new(content(), &map, setup).unwrap_or_else(|e| panic!("{e}"))
}

#[test]
fn skirmish_rules_end_when_a_team_loses_its_vital_buildings() {
    let mut world = skirmish(
        r#"Event.On(Enum.Event.MatchStart, function() Timer.After(1, "fall") end)
           Event.On(Enum.Event.Timer, function()
             Unit.Get("throne"):Damage(100000)
           end, {name = "fall"})"#,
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
        r#"Event.On(Enum.Event.MatchStart, function() Timer.After(1, "out") end)
           Event.On(Enum.Event.Timer, function()
             local second = Player.Get(2)
             Store.Set("team", second:GetTeam():GetNumber())
             Match.Lose(second)
           end, {name = "out"})"#,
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
        r#"Event.On(Enum.Event.MatchStart, function() Unit.Get("statue"):Remove() end)
           Event.On(Enum.Event.UnitDied, function(e) Store.Set("died", e.unit:GetName()) end)"#,
    );
    steps(&mut world, 8);
    assert_eq!(error(&world), None);
    assert!(entity(&world, "statue").is_none());
    assert_eq!(variable(&world, "died"), None);
}
