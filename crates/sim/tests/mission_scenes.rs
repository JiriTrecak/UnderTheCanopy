//! Mission scenes (docs/campaign.md "Scenes"): statements and waits, cinematic mode,
//! cameras, fades, lines and animations, the skip, saves and determinism.

mod mission_fixture;

use canopy_sim::{
    Action, Queued, World,
    entity::Milli,
    mission::{self, sandbox, spec},
};
use mission_fixture::*;
use serde_json::json;

/// A hero walks in on a fade from black, the camera cuts to the road and blends to the
/// gate; at the gate the hero turns to the guard and speaks, the guard salutes, and
/// after a beat the player gets the game back.
const INTRO: &str = r#"
local HERO, GUARD = Unit.Get("hero"), Unit.Get("guard")

Event.On(Enum.Event.MatchStart, function()
  Scene.Play("intro")
end)

Event.On(Enum.Event.Tick, function()
  if not Scene.GetPlaying() then Store.Set("free", Match.GetTick()) end
end)

function Scenes.intro()
  Scene.SetCinematic(true)
  Camera.FadeOut(0)
  Camera.FadeIn(1)
  Camera.Show("road", 0)
  HERO:IssueMove(70, 60)
  Camera.Show("gate", 2)
  Scene.WaitArrived(HERO)
  Store.Set("arrived", Match.GetTick())
  HERO:IssueFace(70, 66)
  Scene.WaitFacing(HERO)
  Unit.Say(HERO, "Open the gate.", {seconds = 1})
  GUARD:PlayAnimation("attack")
  Scene.Wait(0.5)
  Scene.SetCinematic(false)
  Camera.Reset(1)
  Store.Set("ended", true)
end
"#;

fn cameras(mission: Mission) -> Mission {
    mission
        .camera(json!({"id": "road", "x": 60, "y": 60, "distance": 30, "pitch": 40, "yaw": 20, "fov": 40}))
        .camera(json!({"id": "gate", "x": 70.5, "y": 61, "height": 1.5, "distance": 12, "pitch": 15, "yaw": -30, "fov": 35, "roll": 2}))
}

fn intro() -> Mission {
    let mut mission = cameras(Mission::new(INTRO));
    // The guard stands at the gate, out of the hero's way.
    mission.entities[1]["position"] = json!({"x": 70, "y": 66});
    mission
}

fn command(world: &mut World, action: Action) {
    command_from(world, 0, action);
}

fn command_from(world: &mut World, player: u8, action: Action) {
    let tick = world.tick();
    world
        .enqueue(Queued {
            tick,
            player,
            seq: 0,
            action,
        })
        .unwrap();
}

/// The standard cast with a second person playing, player 2, from the map's start.
fn two_players(script: &str) -> World {
    let mut setup = setup();
    let mut second = setup.slots[0].clone();
    second.player = 1;
    setup.slots.push(second);
    let mut map = Mission::new(script).map();
    map.player_starts[0].x = 141.5;
    map.player_starts[0].z = 141.5;
    World::new(content(), &map, setup).unwrap()
}

fn refusals(world: &World) -> usize {
    world
        .state()
        .facts
        .iter()
        .filter(|f| f.message == "A cinematic is playing")
        .count()
}

/// Steps until `done` holds, at most `limit` ticks; the ticks taken.
fn until(world: &mut World, limit: u32, done: impl Fn(&World) -> bool) -> u32 {
    for taken in 0..limit {
        if done(world) {
            return taken;
        }
        world.step();
    }
    panic!("not done in {limit} ticks: {:?}", mission(world).cinema);
}

#[test]
fn a_scene_plays_its_statements_and_waits_in_order() {
    let mut world = intro().world();
    world.step();
    assert_eq!(error(&world), None);
    let cinema = &mission(&world).cinema;
    assert!(cinema.on);
    let play = cinema.scene.as_ref().expect("the intro plays");
    assert_eq!((play.name.as_str(), play.done), ("intro", 6));
    // Black at once, then a second's fade in.
    let fade = cinema.fade.clone().unwrap();
    assert_eq!(
        (fade.from, fade.to, fade.start, fade.ticks),
        (1000, 0, 0, 40)
    );
    // A cut to the road, then a blend to the gate.
    let shot = cinema.shot.clone().unwrap();
    assert_eq!(shot.from.camera.as_deref(), Some("road"));
    assert_eq!(shot.to.camera.as_deref(), Some("gate"));
    assert_eq!(shot.ticks, 80);

    // The player's commands wait; the hero walks.
    command(&mut world, Action::Ping { position: None });
    world.step();
    assert_eq!(refusals(&world), 1);
    let walked = until(&mut world, 2000, |w| variable(w, "arrived").is_some());
    assert!(walked > 100, "{walked}");
    let hero = entity(&world, "hero").unwrap();
    assert!((hero.position.x - 70_000).abs() <= 500);

    // A turn, then the line, which holds the scene for its second.
    until(&mut world, 400, |w| {
        !w.state().mission.as_ref().unwrap().dialogue.is_empty()
    });
    let line = mission(&world).dialogue.last().cloned().unwrap();
    assert_eq!(line.text, "Open the gate.");
    assert_eq!(line.speaker, "unit.marshal.name", "the unit's name, by key");
    assert_eq!(line.actor, Some(entity(&world, "hero").unwrap().id));
    assert!(!line.cinematic, "a scene's line never pauses the game");
    let spoke = world.state().tick;
    until(&mut world, 400, |w| {
        !w.state()
            .mission
            .as_ref()
            .unwrap()
            .cinema
            .animations
            .is_empty()
    });
    assert!(world.state().tick >= spoke + 40);
    let animation = &mission(&world).cinema.animations[0];
    assert_eq!(
        (animation.placement.as_str(), animation.name.as_str()),
        ("guard", "attack")
    );
    let view = world.observer_view();
    let shown = &view.mission.as_ref().unwrap().animations;
    assert_eq!(shown[0].0, entity(&world, "guard").unwrap().id);

    // Half a second later the game is the player's again.
    until(&mut world, 200, |w| variable(w, "ended").is_some());
    let cinema = &mission(&world).cinema;
    assert!(!cinema.on);
    assert_eq!(cinema.scene, None);
    let shot = cinema.shot.clone().unwrap();
    assert_eq!(shot.to.camera, None, "back to the game's camera");
    assert_eq!(
        shot.to.target,
        Some(Milli {
            x: 70_500,
            y: 61_000
        })
    );
    steps(&mut world, 8);
    assert!(variable(&world, "free").is_some());
    command(&mut world, Action::Ping { position: None });
    world.step();
    assert_eq!(refusals(&world), 1);
    assert_eq!(cinema_fade_at(&world), 0);
}

fn cinema_fade_at(world: &World) -> u16 {
    mission(world)
        .cinema
        .fade
        .as_ref()
        .map_or(0, |f| f.at(world.state().tick))
}

#[test]
fn a_skip_leaves_the_world_as_the_scene_would() {
    let mut world = intro().world();
    steps(&mut world, 30);
    assert!(mission(&world).cinema.scene.is_some());
    command(&mut world, Action::SkipScene);
    world.step();
    assert_eq!(error(&world), None);
    let cinema = &mission(&world).cinema;
    assert_eq!(cinema.scene, None);
    assert!(!cinema.on);
    assert_eq!(cinema.skipped, Some(30));
    assert!(cinema.animations.is_empty(), "the salute was skipped");
    assert!(mission(&world).dialogue.is_empty(), "the line was dropped");
    assert_eq!(variable(&world, "ended"), boolean(true));
    assert!(variable(&world, "arrived").is_some());
    // The walk ended at the gate, facing the guard; the camera cut back.
    let hero = entity(&world, "hero").unwrap();
    assert_eq!(
        hero.position,
        Milli {
            x: 70_000,
            y: 60_000
        }
    );
    assert_eq!(hero.rotation, 0);
    assert!(hero.unit.as_ref().unwrap().order.is_none());
    let shot = cinema.shot.clone().unwrap();
    assert_eq!((shot.to.camera.clone(), shot.ticks), (None, 0));
    // The game goes on from there.
    steps(&mut world, 40);
    assert_eq!(
        entity(&world, "hero").unwrap().position,
        Milli {
            x: 70_000,
            y: 60_000
        }
    );
    command(&mut world, Action::Ping { position: None });
    world.step();
    assert_eq!(refusals(&world), 0);
}

#[test]
fn only_skippable_scenes_skip() {
    let script = INTRO.replace(
        r#"Scene.Play("intro")"#,
        r#"Scene.Play("intro", {skippable = false})"#,
    );
    let mut world = cameras(Mission::new(&script)).world();
    steps(&mut world, 10);
    command(&mut world, Action::SkipScene);
    steps(&mut world, 5);
    let play = mission(&world).cinema.scene.clone().expect("still playing");
    assert!(!play.skipping);
    assert_eq!(variable(&world, "ended"), None);
}

#[test]
fn scenes_refuse_what_they_cannot_do() {
    let run = |body: &str| {
        let script = format!(
            "Event.On(Enum.Event.MatchStart, function() Scene.Play('s') end)\nfunction Scenes.s()\n{body}\nend"
        );
        let mut world = cameras(Mission::new(&script)).world();
        steps(&mut world, 5);
        error(&world).map(str::to_string)
    };
    assert_eq!(run("Scene.SetCinematic(true)"), None);
    for (body, refusal) in [
        (
            "Camera.Show('nowhere')",
            "Camera.Show: Unknown camera: nowhere",
        ),
        (
            "Camera.Pan(10, 10)",
            "Camera.Pan: Pans a saved camera: cut to one with Camera.Show first",
        ),
        (
            "Scene.Play('again')",
            "Scene.Play: A scene is already playing",
        ),
        ("Camera.FadeOut(1, 'red')", "Camera.FadeOut: Fade colour"),
        (
            "Unit.Get('hall'):PlayAnimation('idle')",
            "Unit.PlayAnimation: Only units play animations",
        ),
        (
            "Unit.Say(Unit.Get('sleeper'), 'Hi')",
            "Unit.Say: The speaker must be a living unit",
        ),
    ] {
        let error = run(body).unwrap_or_default();
        assert!(error.contains(refusal), "{body}: {error}");
    }
    let mut world = world("Event.On(Enum.Event.MatchStart, function() Scene.Wait(1) end)");
    world.step();
    let refusal = error(&world).unwrap();
    assert!(
        refusal.ends_with("Scene.Wait: works only inside a scene"),
        "{refusal}"
    );
    let mut world = world_without_scene();
    world.step();
    assert_eq!(error(&world), Some("Scenes.missing must be a function"));
}

fn world_without_scene() -> World {
    world("Event.On(Enum.Event.MatchStart, function() Scene.Play('missing') end)")
}

#[test]
fn a_script_error_hands_the_game_back() {
    let script = r#"
Event.On(Enum.Event.MatchStart, function() Scene.Play("s") end)
Event.On(Enum.Event.Tick, function(e) if e.tick == 8 then Unit.IsAlive(Unit.Get("nobody")) end end)
function Scenes.s() Scene.SetCinematic(true) Camera.FadeOut(0) Scene.Wait(60) end"#;
    let mut world = Mission::new(script).world();
    world.step();
    assert!(mission(&world).cinema.on);
    steps(&mut world, 10);
    assert!(error(&world).is_some());
    assert!(mission(&world).cinema.is_empty());
    command(&mut world, Action::Ping { position: None });
    world.step();
    assert_eq!(refusals(&world), 0);
}

#[test]
fn replayed_statements_do_not_spend_the_call_budget() {
    // 200 statements before a long wait, replayed every run.
    let script = r#"
Event.On(Enum.Event.MatchStart, function() Scene.Play("s") end)
function Scenes.s()
  for i = 1, 200 do Store.Set("v", i) end
  Scene.Wait(5)
  Store.Set("done", true)
end"#;
    let mut world = Mission::new(script).world();
    steps(&mut world, 240);
    assert_eq!(error(&world), None);
    assert_eq!(variable(&world, "v"), int(200));
    assert_eq!(variable(&world, "done"), boolean(true));
}

#[test]
fn a_scene_does_not_hang_on_a_walk_that_cannot_go_on() {
    // A crowd the scene holds still stands all round the hero: its walk can never start.
    let script = r#"
local HERO = Unit.Get("hero")
Event.On(Enum.Event.MatchStart, function() Scene.Play("s") end)
function Scenes.s()
  Scene.SetCinematic(true)
  HERO:IssueMove(80, 60)
  Scene.WaitArrived(HERO)
  Scene.SetCinematic(false)
  Store.Set("over", Match.GetTick())
end"#;
    let mut crowded = Mission::new(script);
    crowded.entities.retain(|e| e["id"] == "hero");
    let around = (-2..=2).flat_map(|dx| (-2..=2).map(move |dy| (dx, dy)));
    for (i, (dx, dy)) in around.filter(|&d| d != (0, 0)).enumerate() {
        crowded = crowded.entity(unit(
            &format!("crowd.{i}"),
            "unit.warrior",
            f64::from(60 + dx),
            f64::from(60 + dy),
        ));
    }
    let mut world = crowded.world();
    let taken = until(&mut world, 2400, |w| variable(w, "over").is_some());
    assert_eq!(error(&world), None);
    assert!(taken > 100, "the walk is given its time first: {taken}");
    assert!(!mission(&world).cinema.on);
}

fn snapshot(world: &World) -> String {
    serde_json::to_string(&world.save()).unwrap()
}

#[test]
fn scenes_are_deterministic_and_survive_save_and_restore() {
    let fixture = intro();
    let play = |skip_at: Option<u32>| {
        let mut world = fixture.world();
        let mut trace = Vec::new();
        for tick in 0..700 {
            if Some(tick) == skip_at {
                command(&mut world, Action::SkipScene);
            }
            world.step();
            trace.push(snapshot(&world));
        }
        (world, trace)
    };
    let (reference, trace) = play(None);
    assert_eq!(error(&reference), None);
    assert_eq!(variable(&reference, "ended"), boolean(true));
    assert_eq!(play(None).1, trace);
    let (skipped, skipped_trace) = play(Some(50));
    assert_eq!(variable(&skipped, "ended"), boolean(true));
    assert_eq!(play(Some(50)).1, skipped_trace);

    // Mid-blend (10), mid-walk (150) and mid-line: each resumes as if never saved.
    let spoke = trace
        .iter()
        .position(|s| s.contains("Open the gate."))
        .expect("the line") as u32
        + 10;
    for at in [10, 150, spoke] {
        let mut first = fixture.world();
        steps(&mut first, at);
        let mut resumed = reload(&first, &fixture);
        assert_eq!(snapshot(&resumed), trace[at as usize - 1]);
        for expected in &trace[at as usize..] {
            resumed.step();
            assert_eq!(&snapshot(&resumed), expected, "resumed at {at}");
        }
    }
}

#[test]
fn a_wait_ends_the_run_without_failing_it() {
    let mut calls = Vec::new();
    struct Host<'a>(&'a mut Vec<String>);
    impl sandbox::Host for Host<'_> {
        fn call(
            &mut self,
            name: &'static str,
            _: Vec<sandbox::Scalar>,
        ) -> Result<Vec<sandbox::Scalar>, String> {
            self.0.push(name.to_string());
            if name == "Scene.Wait" {
                Err(sandbox::SUSPEND.into())
            } else {
                Ok(Vec::new())
            }
        }
        fn query(&self, name: &str) -> bool {
            spec::function(name).is_some_and(|f| f.query())
        }
        fn scene(&mut self) -> Option<String> {
            Some("s".into())
        }
    }
    let ran = sandbox::execute(
        "function Scenes.s() Store.Set('a', 1) Scene.Wait(1) Store.Set('b', 2) end",
        &Default::default(),
        &mission::shape(),
        &mut Host(&mut calls),
    )
    .unwrap();
    assert_eq!(ran.scene, Some(false));
    assert_eq!(calls, ["Store.Set", "Scene.Wait"]);
}

#[test]
fn clicks_reach_a_script_that_listens() {
    let script = r#"
local VOLUNTEER = Unit.Get("volunteer")
Event.On(Enum.Event.UnitClicked, function(e)
  Store.Set("clicks", (Store.Get("clicks") or 0) + 1)
  Store.Set("by", e.player:GetNumber())
end, {units = {VOLUNTEER}})"#;
    let mut world = started(script);
    assert!(
        world.observer_view().mission.unwrap().clicks,
        "the game is told to report them"
    );
    let volunteer = entity(&world, "volunteer").unwrap().id.0;
    for _ in 0..3 {
        command(&mut world, Action::Clicked { actor: volunteer });
        world.step();
    }
    steps(&mut world, 4);
    assert_eq!(variable(&world, "clicks"), int(3));
    assert_eq!(variable(&world, "by"), int(1));
    // Not while cinematic mode holds the game, nor for a script that does not listen.
    let mut world =
        started("Event.On(Enum.Event.MatchStart, function() Scene.SetCinematic(true) end)");
    assert!(!world.observer_view().mission.unwrap().clicks);
    command(&mut world, Action::Clicked { actor: volunteer });
    world.step();
    assert!(mission(&world).events.is_empty());
}

/// Who may skip a scene is its audience: player 2's Escape passes over a scene for player 1.
#[test]
fn only_the_scenes_players_skip_it() {
    let script = r#"
Event.On(Enum.Event.MatchStart, function() Scene.Play("long", {players = Player.Get(1)}) end)
function Scenes.long()
  Scene.Wait(30)
end"#;
    let mut world = two_players(script);
    world.step();
    command_from(&mut world, 1, Action::SkipScene);
    world.step();
    assert!(!mission(&world).cinema.scene.as_ref().unwrap().skipping);
    command_from(&mut world, 0, Action::SkipScene);
    steps(&mut world, 2);
    assert_eq!(mission(&world).cinema.scene, None);
}

/// A cinematic line holds the whole game: refused while two people play.
#[test]
fn a_cinematic_line_needs_one_person_playing() {
    let mut world = two_players(
        r#"Event.On(Enum.Event.MatchStart, function() Talk.Show("M", "unit.marshal", "Hold.", {cinematic = true}) end)"#,
    );
    world.step();
    let error = error(&world).unwrap_or_default();
    assert!(
        error.ends_with("Talk.Show: A cinematic line holds the game: only while one person plays"),
        "{error}"
    );
}

/// Lines and objectives reach their audience: player 2 sees neither player 1's line nor
/// its objective, an observer only what everyone sees.
#[test]
fn lines_and_objectives_reach_their_audience() {
    let world = started(
        r#"Event.On(Enum.Event.MatchStart, function()
  local P1, P2 = Player.Get(1), Player.Get(2)
  Objective.Begin("reach", P1)
  Objective.Begin("hold", P2)
  Objective.SetText("Everyone's")
  Talk.Show("M", "unit.marshal", "To you all.", {seconds = 5})
  Talk.Show("M", "unit.marshal", "To one.", {seconds = 5, players = P1})
  Store.Set("busy", Talk.IsBusy(P2))
end)"#,
    );
    let view = |owner| {
        world
            .view(canopy_content::placement::Owner::Player(owner))
            .mission
            .unwrap()
    };
    let (one, two, observer) = (view(0), view(1), world.observer_view().mission.unwrap());
    assert_eq!(one.dialogue.unwrap().text, "To one.");
    assert_eq!(two.dialogue.unwrap().text, "To you all.");
    assert_eq!(observer.dialogue.unwrap().text, "To you all.");
    assert!(one.objectives.contains_key("reach") && !one.objectives.contains_key("hold"));
    assert!(two.objectives.contains_key("hold") && !two.objectives.contains_key("reach"));
    assert!(observer.objectives.is_empty());
    assert_eq!(one.objective, "Everyone's");
    assert_eq!(variable(&world, "busy"), boolean(true));
}

/// A bandit beats the hero at the gate; at tick 120 a scene turns cinematic mode on for
/// five seconds, in which the script walks the guard away.
const HOLD: &str = r#"
local GUARD = Unit.Get("guard")

Event.On(Enum.Event.Tick, function()
  if Match.GetTick() >= 120 and not Store.Get("began") then
    Store.Set("began", Match.GetTick())
    Scene.Play("hold")
  end
end)

function Scenes.hold()
  Scene.SetCinematic(true)
  Scene.Wait(1)
  GUARD:IssueMove(52, 56)
  Scene.Wait(4)
  Scene.SetCinematic(false)
  Store.Set("over", Match.GetTick())
end
"#;

fn brawl() -> Mission {
    let mut mission = Mission::new(HOLD)
        .entity(json!({"id": "raider", "definition": "unit.brute", "position": {"x": 62, "y": 60}, "owner": "none"}))
        .camp(json!({"id": "camp.gate", "members": ["raider"], "home": {"x": 62, "y": 60}, "aggroRange": 6, "leash": 12, "aggression": "players"}));
    mission.entities[1]["position"] = json!({"x": 52, "y": 62});
    mission
}

fn hp(world: &World, placement: &str) -> u32 {
    entity(world, placement).and_then(|e| e.hp).unwrap_or(0)
}

#[test]
fn cinematic_mode_holds_the_battle_and_the_cast_still_acts() {
    let mut world = brawl().world();
    steps(&mut world, 120);
    assert_eq!(error(&world), None);
    let (hero, raider) = (hp(&world, "hero"), hp(&world, "raider"));
    assert!(hero < 100, "the raider fights the hero: {hero} {raider}");
    // The scene starts this tick; a swing already released may still land.
    steps(&mut world, 12);
    assert!(mission(&world).cinema.on);
    let (hero, raider) = (hp(&world, "hero"), hp(&world, "raider"));
    let hero_at = entity(&world, "hero").unwrap().position;
    // A second of stillness: nobody the script does not direct fights or moves.
    steps(&mut world, 28);
    assert_eq!(hp(&world, "hero"), hero);
    assert_eq!(hp(&world, "raider"), raider);
    assert_eq!(entity(&world, "hero").unwrap().position, hero_at);
    // The guard, sent by the script, walks; the raider still holds its swing.
    let guard_at = entity(&world, "guard").unwrap().position;
    steps(&mut world, 40);
    assert_ne!(entity(&world, "guard").unwrap().position, guard_at);
    assert_eq!(mission(&world).cinema.actors, ["guard"]);
    assert_eq!((hp(&world, "hero"), hp(&world, "raider")), (hero, raider));
    // When the mode ends, the cast is dismissed and the fight goes on by itself.
    until(&mut world, 200, |w| variable(w, "over").is_some());
    assert!(mission(&world).cinema.actors.is_empty());
    until(&mut world, 200, |w| hp(w, "hero") < hero);
}

#[test]
fn a_skipped_hold_hands_the_battle_back() {
    let mut world = brawl().world();
    steps(&mut world, 130);
    assert!(mission(&world).cinema.on);
    let hero = hp(&world, "hero");
    command(&mut world, Action::SkipScene);
    world.step();
    let cinema = &mission(&world).cinema;
    assert!(!cinema.on && cinema.actors.is_empty() && cinema.scene.is_none());
    // The guard stands where the scene sent it, and the fight resumes.
    assert_eq!(
        entity(&world, "guard").unwrap().position,
        Milli {
            x: 52_000,
            y: 56_000
        }
    );
    until(&mut world, 200, |w| hp(w, "hero") < hero);
}

#[test]
fn a_held_battle_is_deterministic_across_saves() {
    let fixture = brawl();
    let mut reference = fixture.world();
    let mut trace = Vec::new();
    for _ in 0..500 {
        reference.step();
        trace.push(snapshot(&reference));
    }
    for at in [125, 170, 260] {
        let mut first = fixture.world();
        steps(&mut first, at);
        let mut resumed = reload(&first, &fixture);
        for expected in &trace[at as usize..] {
            resumed.step();
            assert_eq!(&snapshot(&resumed), expected, "resumed at {at}");
        }
    }
}

/// The hero walks to the gate and speaks over the guard's shoulder; a single on the
/// guard answers; the scene ends on a wide shot of the gate's region and hands the
/// camera back where that shot looked.
const PRESETS: &str = r#"
local HERO, GUARD, GATE = Unit.Get("hero"), Unit.Get("guard"), Region.Get("gate")

Event.On(Enum.Event.MatchStart, function()
  Scene.Play("talk")
end)

function Scenes.talk()
  Scene.SetCinematic(true)
  Camera.Shot(Enum.Shot.Wide, {HERO}, { distance = 30, seconds = 2 })
  HERO:IssueMove(66, 60)
  Scene.WaitArrived(HERO)
  Camera.Shot(Enum.Shot.Over, {GUARD, HERO}, { side = Enum.Side.Left, fov = 28 })
  Unit.Say(HERO, "Open the gate.", {seconds = 1})
  Camera.Shot(Enum.Shot.Single, {GUARD}, { height = 1.2, roll = -2 })
  Unit.Say(GUARD, "Who asks?", {seconds = 1})
  Camera.Shot(Enum.Shot.Two, {HERO, GUARD})
  Camera.Shot(Enum.Shot.Wide, {GATE}, { seconds = 3 })
  Scene.Wait(1)
  Scene.SetCinematic(false)
  Camera.Reset(1)
  Store.Set("ended", true)
end
"#;

fn preset(world: &World) -> Option<canopy_sim::mission::cinema::Preset> {
    mission(world).cinema.shot.as_ref()?.to.preset.clone()
}

/// Presets keep the actors and what the scene asked for, not a camera: the picture
/// frames the actors wherever their walk left them.
#[test]
fn shot_presets_frame_actors_wherever_they_stand() {
    use canopy_sim::mission::cinema::{Pose, PresetKind, Side};
    let mut world = Mission::new(PRESETS).world();
    world.step();
    assert_eq!(error(&world), None);
    // A wide shot on the hero, blended in, at the distance asked for.
    let wide = preset(&world).expect("a preset");
    assert_eq!(wide.kind, PresetKind::Wide);
    assert_eq!(wide.actors, ["hero"]);
    assert_eq!(wide.distance, Some(30_000));
    assert_eq!(mission(&world).cinema.shot.as_ref().unwrap().ticks, 80);

    // Over the guard's left shoulder onto the hero, cut.
    until(&mut world, 2000, |w| {
        preset(w).is_some_and(|p| p.kind == PresetKind::Over)
    });
    let over = preset(&world).unwrap();
    assert_eq!(over.actors, ["guard", "hero"]);
    assert_eq!((over.side, over.fov), (Some(Side::Left), Some(28_000)));
    assert_eq!(mission(&world).cinema.shot.as_ref().unwrap().ticks, 0);
    until(&mut world, 400, |w| {
        preset(w).is_some_and(|p| p.kind == PresetKind::Single)
    });
    let single = preset(&world).unwrap();
    assert_eq!((single.height, single.roll), (Some(1_200), Some(-2_000)));
    // The region's wide shot keeps its centre and radius.
    until(&mut world, 400, |w| {
        preset(w).is_some_and(|p| p.kind == PresetKind::Wide && p.actors.is_empty())
    });
    let region = preset(&world).unwrap().region.expect("a region");
    assert_eq!(
        region,
        (
            Milli {
                x: 60_000,
                y: 64_000
            },
            4_000
        )
    );
    // Back to the game's camera over where the gate's shot looked.
    until(&mut world, 400, |w| variable(w, "ended").is_some());
    let shot = mission(&world).cinema.shot.clone().unwrap();
    assert_eq!(
        shot.to,
        Pose {
            target: Some(Milli {
                x: 60_000,
                y: 64_000
            }),
            ..Pose::default()
        }
    );
}

#[test]
fn a_skip_cuts_past_presets_and_presets_resume_alike() {
    let fixture = Mission::new(PRESETS);
    let mut world = fixture.world();
    steps(&mut world, 20);
    command(&mut world, Action::SkipScene);
    world.step();
    assert_eq!(error(&world), None);
    assert_eq!(variable(&world, "ended"), boolean(true));
    let shot = mission(&world).cinema.shot.clone().unwrap();
    assert_eq!(shot.ticks, 0, "a skip cuts");
    assert_eq!(shot.to.preset, None, "the camera is the player's again");

    // Saved with a preset in place, a world resumes as if never saved.
    let mut reference = fixture.world();
    let mut trace = Vec::new();
    for _ in 0..400 {
        reference.step();
        trace.push(snapshot(&reference));
    }
    assert!(trace.iter().any(|s| s.contains("\"preset\"")));
    for at in [5, 200] {
        let mut first = fixture.world();
        steps(&mut first, at);
        let mut resumed = reload(&first, &fixture);
        for expected in &trace[at as usize..] {
            resumed.step();
            assert_eq!(&snapshot(&resumed), expected, "resumed at {at}");
        }
    }
}

#[test]
fn shot_presets_refuse_what_they_cannot_frame() {
    let run = |body: &str| {
        let script = format!(
            "local HERO, GUARD, HALL = Unit.Get('hero'), Unit.Get('guard'), Unit.Get('hall')\n\
             Event.On(Enum.Event.MatchStart, function() Scene.Play('s') end)\n\
             function Scenes.s()\n{body}\nend"
        );
        let mut world = Mission::new(&script).world();
        steps(&mut world, 3);
        error(&world).map(str::to_string)
    };
    assert_eq!(run("Camera.Shot(Enum.Shot.Single, {HERO})"), None);
    assert_eq!(
        run("Camera.Shot(Enum.Shot.Over, {HERO, GUARD}, {side = Enum.Side.Right})"),
        None
    );
    for (body, refusal) in [
        (
            "Camera.Shot(Enum.Shot.Close, {HERO})",
            "Camera.Shot: kind is missing",
        ),
        (
            "Camera.Shot('close', {HERO})",
            "kind must be Enum.Shot (Single, Over, Two, Wide)",
        ),
        (
            "Camera.Shot(Enum.Shot.Single, HERO)",
            "Camera.Shot: subjects must be a list",
        ),
        (
            "Camera.Shot(Enum.Shot.Single, {HALL})",
            "A shot frames units: hall",
        ),
        ("Camera.Shot(Enum.Shot.Single, {})", "Camera.Shot: "),
        (
            "Camera.Shot(Enum.Shot.Two, {HERO, HERO})",
            "frames two units",
        ),
        (
            "Camera.Shot(Enum.Shot.Single, {HERO}, {zoom = 2})",
            "Unknown option zoom",
        ),
        (
            "Camera.Shot(Enum.Shot.Single, {HERO}, {side = 'up'})",
            "options.side must be Enum.Side (Left, Right)",
        ),
        (
            "Camera.Shot(Enum.Shot.Single, {HERO}, {fov = 5})",
            "options.fov must be a number in 10..100",
        ),
        (
            "Camera.Shot(Enum.Shot.Single, {HERO}, 3)",
            "options must be a table of named fields",
        ),
        (
            "Camera.Shot(Enum.Shot.Single, {HERO}, {seconds = -1})",
            "options.seconds must be a number in 0..600",
        ),
    ] {
        let error = run(body).unwrap_or_default();
        assert!(error.contains(refusal), "{body}: {error}");
    }
}

/// A unit the engine made has no placement and goes by `#<id>` in the script; its pose
/// reaches the view like a placed unit's.
#[test]
fn a_unit_without_a_placement_shows_its_animation() {
    let mut world = Mission::new(
        r#"
        Event.On(Enum.Event.MatchStart, function() Timer.After(0.1, "pose") end)
        Event.On(Enum.Event.Timer, function()
          for _, unit in ipairs(Unit.Find({near = {x = 63, y = 60, radius = 1}})) do
            unit:PlayAnimation("attack")
          end
        end, {name = "pose"})
    "#,
    )
    .world();
    let guard = entity(&world, "guard").unwrap().id;
    world.state_mut().entities.get_mut(guard).unwrap().placement = None;
    steps(&mut world, 20);
    assert_eq!(error(&world), None);
    let animation = &mission(&world).cinema.animations[0];
    assert_eq!(animation.placement, format!("#{}", guard.0));
    let view = world.observer_view();
    let shown = &view.mission.as_ref().unwrap().animations;
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0].0, guard);
}
