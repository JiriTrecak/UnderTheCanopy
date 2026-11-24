//! The map script API (D202), function by function: what each call reads, the effects it
//! queues and the reasons it refuses.

mod mission_fixture;

use canopy_content::{Id, placement::Owner};
use canopy_sim::{
    World,
    entity::{Entity, Milli},
    mission::{
        self, Current, MissionEffect, Systems, sandbox::Scalar, spec, state::ObjectiveState,
    },
    state::State,
};
use mission_fixture::*;
use serde_json::json;
use std::collections::BTreeMap;

/// The standard cast as handles, ahead of every test script (three lines).
const CAST: &str = r#"local hero, guard, volunteer = Unit.Get("hero"), Unit.Get("guard"), Unit.Get("volunteer")
local hall, statue, sleeper = Unit.Get("hall"), Unit.Get("statue"), Unit.Get("sleeper")
local P1, P2, NONE, GATE = Player.Get(1), Player.Get(2), Player.None(), Region.Get("gate")"#;

/// A script running `body` when the match starts (the body begins on line 5).
fn script(body: &str) -> String {
    format!("{CAST}\nEvent.On(Enum.Event.MatchStart, function()\n{body}\nend)")
}

/// The world after the first run of `body`.
fn on_start(body: &str) -> World {
    started(&script(body))
}

/// The error `body` stops the script with, without its location.
fn fails(body: &str) -> String {
    let mut world = world(&script(body));
    world.step();
    let message = error(&world)
        .unwrap_or_else(|| panic!("{body} succeeded"))
        .to_string();
    let prefix = "[string \"mission.lua\"]:5: ";
    message.strip_prefix(prefix).unwrap_or(&message).to_string()
}

fn effects(world: &World) -> Vec<MissionEffect> {
    world.mission().unwrap().effects().to_vec()
}

fn id(world: &World, placement: &str) -> canopy_sim::entity::EntityId {
    entity(world, placement).unwrap().id
}

#[test]
fn time_and_the_store() {
    let world = on_start(
        r#"Store.Set("int", 3) Store.Set("float", 2.5) Store.Set("text", "é")
           Store.Set("yes", true) Store.Set("gone", 1) Store.Set("gone", nil)
           Store.Set("unset", 1) Store.Set("unset")
           Store.Set("copy", Store.Get("text") .. Store.Get("int") .. Match.GetTick() .. Match.GetTime())
           Store.Set("missing", Store.Get("nothing") == nil)"#,
    );
    assert_eq!(variable(&world, "int"), int(3));
    assert_eq!(variable(&world, "float"), number(2.5));
    assert_eq!(variable(&world, "yes"), boolean(true));
    assert_eq!(variable(&world, "gone"), None);
    assert_eq!(variable(&world, "unset"), None);
    // Integers stay integers, whole seconds too ("é300", never "é30.00.0").
    assert_eq!(variable(&world, "copy"), string("é300"));
    assert_eq!(variable(&world, "missing"), boolean(true));
    assert_eq!(
        fails("Store.Set('', 1)"),
        "Store.Set: key must be text of 1 to 120 characters"
    );
    assert_eq!(
        fails(&format!("Store.Get('{}')", "k".repeat(121))),
        "Store.Get: key must be text of 1 to 120 characters"
    );
}

#[test]
fn counts_lives_and_positions() {
    let world = on_start(
        r#"Store.Set("warriors", P1:CountUnits("unit.warrior"))
           Store.Set("halls", P1:CountUnits("building.hall"))
           Store.Set("neutral", NONE:CountUnits("unit.settler"))
           Store.Set("alive", guard:IsAlive())
           local x, y = hero:GetPosition() Store.Set("hero", x .. "," .. y)
           local hx, hy = hall:GetPosition() Store.Set("hall", hx .. "," .. hy)
           local sx, sy = sleeper:GetPosition() Store.Set("unspawned", sx == nil and sy == nil)
           Store.Set("dead", sleeper:IsAlive())
           Store.Set("placed", sleeper:IsValid())
           Store.Set("no health", sleeper:GetHealth() == nil)
           Store.Set("health", guard:GetHealth() == guard:GetMaxHealth())
           Store.Set("heroes", hero:IsHero() and not guard:IsHero())
           Store.Set("buildings", hall:IsBuilding() and not hero:IsBuilding())
           Store.Set("definition", guard:GetDefinition())
           Store.Set("unknown", Unit.Get("missing") == nil)"#,
    );
    assert_eq!(variable(&world, "warriors"), int(1));
    assert_eq!(variable(&world, "halls"), int(1));
    assert_eq!(variable(&world, "neutral"), int(1));
    assert_eq!(variable(&world, "alive"), boolean(true));
    assert_eq!(variable(&world, "hero"), string("60,60"));
    assert_eq!(variable(&world, "hall"), string("41.5,41.5"));
    assert_eq!(variable(&world, "unspawned"), boolean(true));
    assert_eq!(variable(&world, "dead"), boolean(false));
    assert_eq!(variable(&world, "placed"), boolean(true));
    assert_eq!(variable(&world, "no health"), boolean(true));
    assert_eq!(variable(&world, "health"), boolean(true));
    assert_eq!(variable(&world, "heroes"), boolean(true));
    assert_eq!(variable(&world, "buildings"), boolean(true));
    assert_eq!(variable(&world, "definition"), string("unit.warrior"));
    assert_eq!(variable(&world, "unknown"), boolean(true));
    assert_eq!(
        fails("P1:CountUnits('item.nectar')"),
        "Player.CountUnits: item.nectar is no unit or building"
    );
    assert_eq!(
        fails("Player.Get(33)"),
        "Player.Get: number must be an integer in 1..32"
    );
    // A placement's id is not a unit: scripts look it up first.
    assert_eq!(
        fails("Unit.IsAlive('guard')"),
        "Unit.IsAlive: unit must be a Unit"
    );
}

#[test]
fn stock_reads_wallet_currencies() {
    let world = world(&script("Store.Set('amber', P1:GetStock('item.nectar'))"));
    let mut state = world.state().clone();
    state
        .wallets
        .entry(Owner::Player(0))
        .or_default()
        .insert(Id::new("item.nectar").unwrap(), 42);
    run(&world, &mut state, &Current);
    assert_eq!(store(&state)["amber"], Scalar::Integer(42));
    assert_eq!(
        fails("P1:GetStock('item.wood')"),
        "Player.GetStock: item.wood is no currency"
    );
}

#[test]
fn regions_and_arrival() {
    let world = on_start(
        r#"Store.Set("hero", hero:IsInRegion(GATE))
           Store.Set("guard", guard:IsInRegion(GATE))
           Store.Set("here", hero:HasArrived(60, 60))
           Store.Set("near", hero:HasArrived(60.4, 60))
           Store.Set("there", hero:HasArrived(61, 60))
           Store.Set("hall", hall:HasArrived(40.5, 40.5))
           Store.Set("id", GATE:GetId())
           Store.Set("contains", GATE:Contains(60, 68) and not GATE:Contains(60, 68.5))
           Store.Set("inside", GATE:FindUnits()[1] == hero and #GATE:FindUnits() == 1)
           Store.Set("moat", Region.Get("moat") == nil)"#,
    );
    assert_eq!(variable(&world, "hero"), boolean(true), "on the edge");
    assert_eq!(variable(&world, "guard"), boolean(false));
    assert_eq!(variable(&world, "here"), boolean(true));
    assert_eq!(variable(&world, "near"), boolean(true));
    assert_eq!(variable(&world, "there"), boolean(false));
    assert_eq!(
        variable(&world, "hall"),
        boolean(false),
        "only units arrive"
    );
    assert_eq!(variable(&world, "id"), string("gate"));
    assert_eq!(variable(&world, "contains"), boolean(true));
    assert_eq!(variable(&world, "inside"), boolean(true));
    assert_eq!(variable(&world, "moat"), boolean(true));
    assert_eq!(
        fails("hero:IsInRegion(Region.Get('moat'))"),
        "Unit.IsInRegion: region is missing"
    );
    assert_eq!(
        fails("hero:HasArrived(256, 0)"),
        "Unit.HasArrived: x must be a cell on the map (0..255)"
    );
}

#[test]
fn searches_filter_living_units() {
    let world = on_start(
        r#"local mine = Unit.Find({owners = {P1}})
           Store.Set("mine", #mine)
           Store.Set("warriors", #P1:FindUnits({definitions = {"unit.warrior"}}))
           Store.Set("heroes", Unit.Find({heroes = true})[1] == hero and #Unit.Find({heroes = true}) == 1)
           Store.Set("near", #Unit.Find({near = {x = 63, y = 60, radius = 1}}))
           Store.Set("limited", #Unit.Find({limit = 2}))
           Store.Set("neutral", Unit.Find({owners = {NONE}})[1] == volunteer)"#,
    );
    // The hero, the guard, the hall and the statue; the sleeper is not in yet.
    assert_eq!(variable(&world, "mine"), int(4));
    assert_eq!(variable(&world, "warriors"), int(1));
    assert_eq!(variable(&world, "heroes"), boolean(true));
    assert_eq!(variable(&world, "near"), int(1));
    assert_eq!(variable(&world, "limited"), int(2));
    assert_eq!(variable(&world, "neutral"), boolean(true));
    let error = fails("Unit.Find({colour = 'red'})");
    assert!(
        error.starts_with("Unit.Find: Unknown option colour (known: owners, definitions,"),
        "{error}"
    );
    assert_eq!(
        fails("Unit.Find({definitions = {'unit.missing'}})"),
        "Unit.Find: Unknown definition: unit.missing"
    );
}

#[test]
fn facing_turns_units_every_tick() {
    let script = format!(
        "{CAST}
Event.On(Enum.Event.MatchStart, function() hero:IssueFace(70, 60) end)
Event.On(Enum.Event.Tick, function()
  Store.Set('done', not Unit.IsTurning())
  Store.Set('hero', hero:IsTurning())
  Store.Set('guard', guard:IsTurning())
end)"
    );
    let mut world = world(&script);
    world.step();
    assert_eq!(
        effects(&world),
        [MissionEffect::Face {
            placement: "hero".into()
        }]
    );
    assert_eq!(variable(&world, "done"), boolean(false));
    assert_eq!(variable(&world, "hero"), boolean(true));
    assert_eq!(variable(&world, "guard"), boolean(false));
    // 360°/s is 9° per tick; a quarter turn takes ten ticks.
    steps(&mut world, 9);
    assert_eq!(entity(&world, "hero").unwrap().rotation, 81_000);
    assert_eq!(mission(&world).facing.len(), 1);
    world.step();
    assert_eq!(entity(&world, "hero").unwrap().rotation, 90_000);
    assert!(mission(&world).facing.is_empty());
    steps(&mut world, 2);
    assert_eq!(variable(&world, "done"), boolean(true));
    assert_eq!(variable(&world, "hero"), boolean(false));
    assert_eq!(
        fails("statue:IssueFace(1, 1)"),
        "Unit.IssueFace: statue cannot turn"
    );
}

#[test]
fn a_new_facing_replaces_the_old_one() {
    let world = on_start("hero:IssueFace(70, 60) guard:IssueFace(1, 1) hero:IssueFace(50, 60)");
    let facing = &mission(&world).facing;
    assert_eq!(facing.len(), 2);
    assert_eq!(
        (facing[1].placement.as_str(), facing[1].target),
        (
            "hero",
            Milli {
                x: 50_000,
                y: 60_000
            }
        )
    );
}

#[test]
fn orders_become_effects() {
    let world = on_start(
        "guard:IssueMove(70.4, 60.5) hero:IssueAttackMove(1, 2)
         volunteer:IssueFollow(hero) guard:IssueAttack(volunteer)",
    );
    assert_eq!(
        effects(&world),
        [
            MissionEffect::Move {
                placement: "guard".into(),
                destination: Milli {
                    x: 70_000,
                    y: 61_000
                },
                attack_move: false,
            },
            MissionEffect::Move {
                placement: "hero".into(),
                destination: Milli { x: 1000, y: 2000 },
                attack_move: true,
            },
            MissionEffect::Follow {
                placement: "volunteer".into(),
                target: "hero".into(),
            },
            MissionEffect::Attack {
                placement: "guard".into(),
                target: "volunteer".into(),
            },
        ]
    );
    assert_eq!(
        fails("statue:IssueMove(1, 1)"),
        "Unit.IssueMove: statue cannot move"
    );
    assert_eq!(
        fails("hero:IssueMove(-1, 1)"),
        "Unit.IssueMove: x must be a cell on the map (0..255)"
    );
    assert_eq!(
        fails("volunteer:IssueAttackMove(1, 1)"),
        "Unit.IssueAttackMove: volunteer cannot attack-move"
    );
    assert_eq!(
        fails("statue:IssueFollow(hero)"),
        "Unit.IssueFollow: statue cannot follow"
    );
    assert_eq!(
        fails("hero:IssueAttack(Unit.Get('missing'))"),
        "Unit.IssueAttack: target is missing"
    );
    let error = fails("hero:IssueRoute(GATE)");
    assert!(
        error == "Unit.IssueRoute: regions must be a list",
        "{error}"
    );
}

#[test]
fn damage_and_recovery_become_effects() {
    let world = on_start(
        r#"Store.Set("hit", guard:Damage(30))
           Store.Set("sourced", volunteer:Damage(5, hero))
           Store.Set("unspawned", sleeper:Damage(5))
           Store.Set("by_unspawned", guard:Damage(5, sleeper))
           hero:Recover()"#,
    );
    assert_eq!(variable(&world, "hit"), boolean(true));
    assert_eq!(variable(&world, "sourced"), boolean(true));
    assert_eq!(variable(&world, "unspawned"), boolean(false));
    assert_eq!(variable(&world, "by_unspawned"), boolean(false));
    assert_eq!(
        effects(&world),
        [
            MissionEffect::Damage {
                target: id(&world, "guard"),
                source: None,
                amount: 30,
            },
            MissionEffect::Damage {
                target: id(&world, "volunteer"),
                source: Some(id(&world, "hero")),
                amount: 5,
            },
            MissionEffect::Recover {
                placement: "hero".into()
            },
        ]
    );
    assert_eq!(
        fails("guard:Damage(2.5)"),
        "Unit.Damage: amount must be an integer in 1..100000"
    );
    assert_eq!(
        fails("guard:Damage(0)"),
        "Unit.Damage: amount must be an integer in 1..100000"
    );
    assert_eq!(
        fails("hall:Recover()"),
        "Unit.Recover: Recovery requires a unit"
    );
    let mut world = mission_fixture::world(&script(&format!(
        "for i = 1, {} do guard:Damage(1) end",
        mission::MAX_DAMAGE + 1
    )));
    world.step();
    assert_eq!(
        error(&world),
        Some("The script dealt damage more than 64 times in a run")
    );
}

const AMBUSH: &str = r#"
local ambusher = Unit.Get("ambusher")
Event.On(Enum.Event.MatchStart, function()
  ambusher:Spawn()
  ambusher:IssueMove(90, 90)
  Store.Set("now", Player.None():CountUnits("unit.bandit"))
end)
Event.On(Enum.Event.Tick, function()
  Store.Set("later", Player.None():CountUnits("unit.bandit"))
end)"#;

fn ambush(script: &str) -> Mission {
    Mission::new(script)
    .entity(json!({"id": "ambusher", "definition": "unit.bandit", "position": {"x": 80, "y": 80}, "owner": "none", "activation": "script"}))
    .camp(json!({"id": "camp.woods", "members": ["ambusher"], "home": {"x": 80, "y": 80}, "aggroRange": 6, "leash": 12, "aggression": "players"}))
}

#[test]
fn spawn_creates_scripted_placements_once() {
    let mut world = ambush(AMBUSH).world();
    assert!(entity(&world, "ambusher").is_none());
    world.step();
    assert_eq!(error(&world), None);
    let spawned = entity(&world, "ambusher").unwrap();
    assert_eq!(
        spawned.position,
        Milli {
            x: 80_000,
            y: 80_000
        }
    );
    assert_eq!(spawned.ready_tick, 1, "takes part from the next tick");
    assert_eq!(mission(&world).spawned, ["ambusher"]);
    assert_eq!(
        effects(&world),
        [
            MissionEffect::Spawn {
                placement: "ambusher".into(),
                camp: Some("camp.woods".into()),
            },
            MissionEffect::Move {
                placement: "ambusher".into(),
                destination: Milli {
                    x: 90_000,
                    y: 90_000
                },
                attack_move: false,
            },
        ]
    );
    assert_eq!(
        variable(&world, "later"),
        int(0),
        "the run sees the world as it began"
    );
    steps(&mut world, 4);
    assert_eq!(variable(&world, "now"), int(0));
    assert_eq!(variable(&world, "later"), int(1));

    for (body, expected) in [
        (
            "Unit.Get('ambusher'):Spawn() Unit.Get('ambusher'):Spawn()",
            "ambusher was already spawned",
        ),
        ("guard:Spawn()", "guard is not a scripted spawn"),
    ] {
        let mut world = ambush(&script(body)).world();
        world.step();
        assert!(error(&world).unwrap().ends_with(expected), "{body}");
    }
    // A later run cannot spawn it again either.
    let mut world = ambush(
        r#"
local ambusher = Unit.Get("ambusher")
Event.On(Enum.Event.MatchStart, function() ambusher:Spawn() end)
Event.On(Enum.Event.Tick, function(e) if e.tick > 0 then ambusher:Spawn() end end)"#,
    )
    .world();
    steps(&mut world, 5);
    assert!(
        error(&world)
            .unwrap()
            .ends_with("Unit.Spawn: ambusher was already spawned")
    );
    assert_eq!(
        world
            .state()
            .entities
            .iter()
            .filter(|e| e.placement.as_deref() == Some("ambusher"))
            .count(),
        1
    );
}

#[test]
fn set_owner_hands_units_over() {
    let world = on_start("guard:SetOwner(NONE)");
    assert_eq!(entity(&world, "guard").unwrap().owner, Owner::Nobody);
    let world = on_start("guard:SetOwner(P2)");
    assert_eq!(entity(&world, "guard").unwrap().owner, Owner::Player(1));
    let world =
        on_start("Store.Set('owner', guard:GetOwner() == P1 and volunteer:GetOwner() == NONE)");
    assert_eq!(variable(&world, "owner"), boolean(true));
    assert_eq!(
        fails("guard:SetOwner(Player.Get(3))"),
        "Unit.SetOwner: The owner is not in this match"
    );
    assert_eq!(
        fails("volunteer:SetOwner(P1)"),
        "Unit.SetOwner: Only a military unit outside a camp changes hands"
    );
    assert_eq!(
        fails("hall:SetOwner(P1)"),
        "Unit.SetOwner: Only a military unit outside a camp changes hands"
    );
    assert_eq!(
        fails("guard:SetOwner(3)"),
        "Unit.SetOwner: owner must be a Player"
    );
}

fn wounded(script: &str) -> Mission {
    let mut fixture = Mission::new(script);
    fixture.entities[2]["initialState"] = json!({"health": 50});
    fixture.camp(json!({"id": "camp.ambush", "members": ["sleeper"], "home": {"x": 64, "y": 62}, "aggroRange": 6, "leash": 12, "aggression": "players"}))
}

#[test]
fn transform_keeps_identity_and_health_fraction() {
    let mut world = wounded(&script(
        "Store.Set('joined', volunteer:Transform('unit.brute', P1))",
    ))
    .world();
    let before = id(&world, "volunteer");
    world.step();
    assert_eq!(error(&world), None);
    assert_eq!(variable(&world, "joined"), boolean(true));
    let volunteer = entity(&world, "volunteer").unwrap();
    assert_eq!(volunteer.id, before);
    assert_eq!(
        world.catalog().id(volunteer.definition).as_str(),
        "unit.brute"
    );
    assert_eq!(volunteer.owner, Owner::Player(0));
    assert_eq!(volunteer.hp, Some(150), "half of 300");

    let mut world = wounded(&script(
        "Store.Set('ok', volunteer:Transform('unit.bandit', NONE, 'camp.ambush'))",
    ))
    .world();
    world.step();
    assert_eq!(variable(&world, "ok"), boolean(true));
    let MissionEffect::Transform { owner, camp, .. } = &effects(&world)[0] else {
        panic!("a transform");
    };
    assert_eq!(
        (*owner, camp.as_deref()),
        (Owner::Nobody, Some("camp.ambush"))
    );

    let mut world = Mission::new(&script("Store.Set('ok', Unit.Get('ambusher'):Transform('unit.warrior', P1))"))
        .entity(json!({"id": "ambusher", "definition": "unit.settler", "position": {"x": 80, "y": 80}, "owner": "none", "activation": "script"}))
        .world();
    world.step();
    assert_eq!(variable(&world, "ok"), boolean(false), "not spawned yet");

    let target = "Transformation target must be an ordinary unit with a matching camp assignment";
    for (call, expected) in [
        ("volunteer:Transform('unit.bandit', NONE)", target),
        ("volunteer:Transform('unit.marshal', P1)", target),
        ("volunteer:Transform('building.hall', P1)", target),
        (
            "volunteer:Transform('unit.warrior', P1, 'camp.ambush')",
            "Transformation requires an uncleared neutral camp",
        ),
        (
            "volunteer:Transform('unit.bandit', NONE, 'camp.missing')",
            "Transformation requires an uncleared neutral camp",
        ),
        (
            "hero:Transform('unit.warrior', P1)",
            "Transformation requires an ordinary uncontained unit",
        ),
        (
            "volunteer:Transform('unit.warrior', Player.Get(5))",
            "The owner is not in this match",
        ),
    ] {
        let mut world = wounded(&script(call)).world();
        world.step();
        let error = error(&world).unwrap_or_default();
        assert!(
            error.ends_with(&format!("Unit.Transform: {expected}")),
            "{call}: {error}"
        );
    }
}

#[test]
fn scenes_and_cameras() {
    let world = on_start("Scene.Begin(12.5, 30)");
    let scene = mission(&world).scene.clone().unwrap();
    assert_eq!(
        (scene.position, scene.camera),
        (
            Milli {
                x: 12_500,
                y: 30_000
            },
            None
        )
    );
    let world = on_start("Scene.Begin(1, 1) Scene.End()");
    assert_eq!(mission(&world).scene, None);

    let world = on_start("Scene.Follow(hero)");
    let scene = mission(&world).scene.clone().unwrap();
    assert_eq!(
        scene.position,
        Milli {
            x: 60_000,
            y: 60_000
        }
    );
    assert_eq!(scene.camera.unwrap().entity, "hero");

    assert_eq!(
        fails("Scene.Follow(Unit.Get('missing'))"),
        "Scene.Follow: unit is missing"
    );
    assert_eq!(
        fails("Scene.Follow(hall)"),
        "Scene.Follow: Only a unit is followed"
    );
}

#[test]
fn dialogue_lines() {
    let world = on_start(
        r#"Talk.Say("Marshal", "unit.marshal", "First.", {seconds = 1})
           Talk.Say("Guard", "unit.warrior", "Second.", {seconds = 1.5, cinematic = false, actor = guard})"#,
    );
    let line = mission(&world).dialogue.clone().unwrap();
    assert_eq!(line.id, 2);
    assert_eq!(mission(&world).next_dialogue, 3);
    assert_eq!(
        (
            line.speaker.as_str(),
            line.portrait.as_str(),
            line.text.as_str()
        ),
        ("Guard", "unit.warrior", "Second.")
    );
    assert_eq!(
        (line.duration_ticks, line.until, line.cinematic),
        (60, 60, false)
    );
    assert_eq!(line.actor, Some(id(&world, "guard")));

    assert_eq!(
        fails(
            r#"Talk.Say("M", "unit.marshal", "x", {seconds = 1, cinematic = true, actor = guard})"#
        ),
        "Talk.Say: The actor must be a living unit of the portrait's definition"
    );
    assert_eq!(
        fails(r#"Talk.Say("M", "unit.marshal", "x", {seconds = 1, actor = "hero"})"#),
        "Talk.Say: options.actor must be a Unit"
    );
    assert_eq!(
        fails(r#"Talk.Say("M", "unit.missing", "x", {seconds = 1})"#),
        "Talk.Say: No definition unit.missing for the portrait"
    );
    assert_eq!(
        fails(r#"Talk.Say("M", "unit.marshal", "x", {seconds = 1, cinematic = "yes"})"#),
        "Talk.Say: options.cinematic must be true or false"
    );
    assert_eq!(
        fails(r#"Talk.Say("M", "unit.marshal", "x", {seconds = 0.5})"#),
        "Talk.Say: options.seconds must be a number in 1..60"
    );
    assert_eq!(
        fails(r#"Talk.Say("M", "unit.marshal", "", {seconds = 1})"#),
        "Talk.Say: line must be a text key (at most 2000 characters)"
    );
    assert_eq!(
        fails(&format!(
            r#"Talk.Say("{}", "unit.marshal", "x", {{seconds = 1}})"#,
            "m".repeat(81)
        )),
        "Talk.Say: speaker must be a text key (at most 80 characters)"
    );
    assert_eq!(
        fails(r#"Talk.Say("M", "unit.marshal", "x", {duration = 1})"#),
        "Talk.Say: Unknown option duration (known: seconds, cinematic, actor)"
    );
    assert_eq!(
        fails(r#"Talk.Say("M", "unit.marshal", "x", 1)"#),
        "Talk.Say: options must be a table of named fields"
    );
}

#[test]
fn objectives() {
    let world = on_start(
        r#"Objective.Begin("reach") Objective.Begin("loot") Objective.Complete("reach")
           Objective.Begin("hold") Objective.Fail("loot")
           Store.Set("hold", Objective.GetState("hold"))
           Store.Set("reach", Objective.GetState("reach") == Enum.Objective.Completed)
           Store.Set("unstarted", Objective.GetState("escape") == nil)"#,
    );
    let states = &mission(&world).objective_states;
    assert_eq!(states["reach"], ObjectiveState::Completed);
    assert_eq!(states["hold"], ObjectiveState::Active);
    assert_eq!(states["loot"], ObjectiveState::Failed);
    assert_eq!(mission(&world).objective, "Hold the gate");
    assert_eq!(variable(&world, "hold"), string("Active"));
    assert_eq!(variable(&world, "reach"), boolean(true));
    assert_eq!(variable(&world, "unstarted"), boolean(true));
    let world = on_start(r#"Objective.Begin("reach") Objective.SetText("Custom text")"#);
    assert_eq!(mission(&world).objective, "Custom text");

    assert_eq!(
        fails(r#"Objective.Begin("reach") Objective.Begin("hold")"#),
        "Objective.Begin: Complete the current primary objective before starting another"
    );
    assert_eq!(
        fails(r#"Objective.Begin("loot") Objective.Begin("loot")"#),
        "Objective.Begin: Objective already started: loot"
    );
    assert_eq!(
        fails(r#"Objective.Complete("reach")"#),
        "Objective.Complete: Objective is not active: reach"
    );
    assert_eq!(
        fails(r#"Objective.Begin("reach") Objective.Fail("reach") Objective.Complete("reach")"#),
        "Objective.Complete: Objective is not active: reach"
    );
    assert_eq!(
        fails(r#"Objective.Begin("escape")"#),
        "Objective.Begin: Unknown objective: escape"
    );
    assert_eq!(
        fails(&format!(r#"Objective.SetText("{}")"#, "o".repeat(501))),
        "Objective.SetText: line must be a text key (at most 500 characters)"
    );
}

#[test]
fn win_and_lose_return_nothing() {
    let world = on_start(r##"Store.Set("n", select("#", Match.Win()))"##);
    assert_eq!(variable(&world, "n"), int(0));
    assert_eq!(effects(&world), [MissionEffect::Win(Owner::Player(0))]);
    let world = on_start("Match.Lose(P2)");
    assert_eq!(effects(&world), [MissionEffect::Lose(Owner::Player(1))]);
    assert_eq!(
        fails("Match.Win(1)"),
        "Match.Win: who must be a Player or a Team"
    );
}

/// Systems with a two-slot hero inventory, as M2.6 will provide.
struct Equipped(Vec<Option<Id>>);

impl Systems for Equipped {
    fn has_order(&self, entity: &Entity) -> bool {
        Current.has_order(entity)
    }
    fn equipment(&self, entity: &Entity) -> Option<Vec<Option<Id>>> {
        (entity.placement.as_deref() == Some("hero")).then(|| self.0.clone())
    }
    fn contained(&self, entity: &Entity) -> bool {
        Current.contained(entity)
    }
    fn fallen(&self, entity: &Entity) -> bool {
        Current.fallen(entity)
    }
    fn max_hp(&self, catalog: &canopy_sim::catalog::Catalog, entity: &Entity) -> u32 {
        Current.max_hp(catalog, entity)
    }
}

fn run(world: &World, state: &mut State, systems: &dyn Systems) -> Option<Vec<MissionEffect>> {
    let script = world.mission().unwrap().script.clone();
    mission::tick(state, world.catalog(), &script, systems)
}

fn store(state: &State) -> &BTreeMap<String, Scalar> {
    &state.mission.as_ref().unwrap().store
}

#[test]
fn item_exchanges_read_their_own_writes() {
    let world = world(&script(
        r#"Store.Set("gave", hero:GiveItem("item.charm"))
  Store.Set("has", hero:HasItem("item.charm"))
  Store.Set("taken", hero:TakeItem("item.charm"))
  Store.Set("twice", hero:TakeItem("item.charm"))
  Store.Set("a", hero:GiveItem("item.charm"))
  Store.Set("b", hero:GiveItem("item.charm"))
  Store.Set("full", hero:GiveItem("item.charm"))
  Store.Set("guard", guard:GiveItem("item.charm"))"#,
    ));
    let mut state = world.state().clone();
    let effects = run(&world, &mut state, &Equipped(vec![None, None])).unwrap();
    let kept = store(&state);
    for (key, value) in [
        ("gave", true),
        ("has", true),
        ("taken", true),
        ("twice", false),
        ("a", true),
        ("b", true),
        ("full", false),
        ("guard", false),
    ] {
        assert_eq!(kept[key], Scalar::Boolean(value), "{key}");
    }
    let hero = world
        .state()
        .entities
        .iter()
        .find(|e| e.placement.as_deref() == Some("hero"))
        .unwrap()
        .id;
    let charm = Some(Id::new("item.charm").unwrap());
    let equip = |slot, item: Option<Id>| MissionEffect::Equip {
        entity: hero,
        slot,
        item,
    };
    assert_eq!(
        effects,
        [
            equip(0, charm.clone()),
            equip(0, None),
            equip(0, charm.clone()),
            equip(1, charm)
        ]
    );

    // Without an inventory system every exchange is refused.
    let mut state = world.state().clone();
    run(&world, &mut state, &Current).unwrap();
    assert_eq!(store(&state)["gave"], Scalar::Boolean(false));

    assert_eq!(
        fails("hero:GiveItem('item.nectar')"),
        "Unit.GiveItem: item.nectar is no item a hero carries"
    );
    assert_eq!(
        fails("hero:HasItem(3)"),
        "Unit.HasItem: item must be a content id"
    );
    assert_eq!(
        fails("Unit.TakeItem('missing', 'item.charm')"),
        "Unit.TakeItem: unit must be a Unit"
    );
}

/// A script expression of a type of the spec, on the standard cast.
fn sample(ty: &spec::Type) -> String {
    use spec::{Text, Type};
    match ty {
        Type::Handle(kind) => match kind.name() {
            "Unit" => "hero".into(),
            "Player" => "P1".into(),
            "Team" => "P1:GetTeam()".into(),
            "Region" => "GATE".into(),
            "Timer" => "Timer.After(1, 'sample')".into(),
            _ => "Doodad.Get('none')".into(),
        },
        Type::Number(range) | Type::Integer(range) => {
            range.map_or("1".into(), |(low, _)| format!("{low}"))
        }
        Type::Cell => "1".into(),
        Type::Text(Text::Id, _) => "'unit.warrior'".into(),
        Type::Text(Text::Key, _) => "'line.test'".into(),
        Type::Text(..) => "'sample'".into(),
        Type::Boolean => "true".into(),
        Type::Table | Type::Record(_) => "{}".into(),
        Type::Any => "1".into(),
        Type::Enum(_, values) => format!("'{}'", values[0]),
        Type::List(item) => format!("{{{}}}", sample(item)),
        Type::Union(options) => sample(&options[0]),
    }
}

#[test]
fn every_function_of_the_spec_answers_through_the_api() {
    // Each, called with arguments of its signature's types, reaches its implementation,
    // which reads them as the spec types them (it may still refuse what the cast holds).
    // One world's first run, played again with each call.
    let map = Mission::new("").map();
    let world = Mission::new("").world();
    let refusal = |source: String| {
        let mut map = map.clone();
        map.mission.as_mut().expect("a mission").script = source;
        let script = mission::Script::new(&map, &setup())
            .expect("the script compiles")
            .expect("a mission");
        let mut state = world.state().clone();
        mission::tick(&mut state, world.catalog(), &script, &Current);
        state.mission.and_then(|m| m.error).unwrap_or_default()
    };
    for function in spec::FUNCTIONS {
        let params = spec::signature(function.name).expect("a signature");
        let args: Vec<String> = params.iter().map(|p| sample(&p.ty)).collect();
        let call = format!("{}({})", function.name, args.join(", "));
        let answer = refusal(if function.query() {
            format!("{CAST}\n{call}")
        } else {
            script(&call)
        });
        assert!(
            !answer.contains("the spec types this argument otherwise"),
            "{call}: {answer}"
        );
        if !function.query() {
            let top = refusal(format!("{}()", function.name));
            assert!(
                top.contains(&format!("{} changes the match", function.name)),
                "{top}"
            );
        }
    }
    // Every handle kind carries its namespace's functions as methods.
    let world = on_start(
        r#"Store.Set("all", hero.GetHealth == Unit.GetHealth and P1.GetStock == Player.GetStock
             and GATE.GetCenter == Region.GetCenter
             and Timer.After(1, "t").Cancel == Timer.Cancel)"#,
    );
    assert_eq!(variable(&world, "all"), boolean(true));
}

#[test]
fn a_script_sets_the_charges_an_item_shows() {
    let world = world(&script(
        r#"hero:GiveItem("item.charm")
  hero:SetItemCharges("item.charm", 7)"#,
    ));
    let mut state = world.state().clone();
    let effects = run(&world, &mut state, &Equipped(vec![None, None])).unwrap();
    let hero = world
        .state()
        .entities
        .iter()
        .find(|e| e.placement.as_deref() == Some("hero"))
        .unwrap()
        .id;
    assert!(effects.contains(&MissionEffect::ItemCharges {
        hero,
        slot: 0,
        charges: Some(7),
    }));
    assert_eq!(
        fails("hero:SetItemCharges('item.charm', 3)"),
        "Unit.SetItemCharges: The unit carries no item.charm"
    );
}
