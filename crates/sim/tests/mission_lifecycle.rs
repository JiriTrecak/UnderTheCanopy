//! Map script lifecycle: run timing, transactions, limits, the cinematic pause, saves and
//! determinism.

mod mission_fixture;

use canopy_content::placement::Owner;
use canopy_sim::{
    Action, Queued, World,
    mission::{
        self,
        sandbox::{self, Scalar},
        spec,
        state::MAX_STORE,
    },
    state::FactKind,
};
use mission_fixture::*;

const COUNTER: &str = r#"
Event.On(Enum.Event.MatchStart, function() Store.Set("start", Match.GetTick()) end)
Event.On(Enum.Event.Tick, function(e)
  Store.Set("runs", (Store.Get("runs") or 0) + 1)
  Store.Set("last", e.tick)
end)"#;

#[test]
fn match_start_runs_once_then_tick_closes_every_run() {
    let mut world = world(COUNTER);
    world.step();
    assert_eq!(variable(&world, "start"), int(0));
    assert_eq!(variable(&world, "runs"), int(1));
    assert!(mission(&world).started);
    steps(&mut world, 4);
    assert_eq!(variable(&world, "runs"), int(2));
    assert_eq!(variable(&world, "last"), int(4));
    steps(&mut world, 8);
    assert_eq!(variable(&world, "runs"), int(4));
    assert_eq!(variable(&world, "last"), int(12));
    assert_eq!(variable(&world, "start"), int(0));
}

#[test]
fn a_script_without_handlers_is_harmless() {
    let mut world = world("local x = 1");
    steps(&mut world, 9);
    assert_eq!(error(&world), None);
    assert!(mission(&world).started);
}

#[test]
fn a_failed_run_applies_nothing_and_stops_the_script_for_good() {
    let script = r#"
local ambusher, guard = Unit.Get("ambusher"), Unit.Get("guard")
Event.On(Enum.Event.MatchStart, function()
  Store.Set("before", true)
  Objective.Begin("reach")
  Scene.Begin(10, 10)
  Scene.SetCinematic(true)
  ambusher:Spawn()
  guard:SetOwner(Player.None())
  Timer.After(1, "later")
  Match.Win()
  guard:IssueAttack(Unit.Get("missing"))
end)
Event.On(Enum.Event.Tick, function() Store.Set("ran", true) end)"#;
    let mut world = Mission::new(script)
        .entity(serde_json::json!({"id": "ambusher", "definition": "unit.warrior", "position": {"x": 80, "y": 80}, "owner": "none", "activation": "script"}))
        .world();
    let entities = world.state().entities.len();
    steps(&mut world, 12);
    let state = mission(&world);
    let expected = "[string \"mission.lua\"]:12: Unit.IssueAttack: target is missing";
    assert_eq!(state.error.as_deref(), Some(expected));
    assert!(state.store.is_empty());
    assert!(state.timers.is_empty());
    assert!(state.objective_states.is_empty());
    assert!(state.spawned.is_empty());
    assert_eq!(state.scene, None);
    assert!(!state.cinema.on);
    assert!(!state.started);
    assert_eq!(world.state().entities.len(), entities);
    assert_eq!(entity(&world, "guard").unwrap().owner, Owner::Player(0));
    assert_eq!(world.state().outcome, None);
    let fact = world.state().facts.last().unwrap();
    assert_eq!(fact.kind, FactKind::Error);
    assert_eq!(fact.owner, Owner::Player(0));
    assert_eq!(fact.message, format!("Mission script stopped: {expected}"));
    assert_eq!(world.state().facts.len(), 1, "reported once");
}

#[test]
fn an_error_clears_the_scene_and_turning_but_keeps_progress() {
    let script = r#"
Event.On(Enum.Event.MatchStart, function()
  Store.Set("kept", 1)
  Scene.Begin(5, 5)
  Scene.SetCinematic(true)
  Unit.Get("hero"):IssueFace(70, 60)
end)
Event.On(Enum.Event.Tick, function(e) if e.tick > 0 then Store.Get(function() end) end end)"#;
    let mut world = world(script);
    world.step();
    assert!(mission(&world).scene.is_some());
    assert!(mission(&world).cinema.on);
    assert_eq!(mission(&world).facing.len(), 1);
    steps(&mut world, 4);
    let state = mission(&world);
    let error = state.error.as_deref().unwrap();
    assert!(
        error
            .ends_with("The API takes nil, booleans, numbers, strings, handles and tables of them"),
        "{error}"
    );
    assert_eq!(state.scene, None);
    assert!(!state.cinema.on, "the player gets the game back");
    assert!(state.facing.is_empty());
    assert_eq!(variable(&world, "kept"), int(1));
}

/// Keys `1..=first` at the start, then keys up to `last` in the next run.
fn keys(first: usize, last: usize) -> String {
    format!(
        "Event.On(Enum.Event.MatchStart, function() for i = 1, {first} do Store.Set('k' .. i, i) end end)
         Event.On(Enum.Event.Tick, function(e)
           if e.tick == 4 then for i = {first} + 1, {last} do Store.Set('k' .. i, i) end Store.Set('k1', 'again') end
         end)"
    )
}

#[test]
fn the_store_has_limits() {
    // Two runs, since one run's calls could not fill it.
    let half = MAX_STORE / 2;
    let mut world = world(&keys(half, MAX_STORE));
    steps(&mut world, 5);
    assert_eq!(error(&world), None);
    assert_eq!(mission(&world).store.len(), MAX_STORE);
    assert_eq!(
        variable(&world, "k1"),
        string("again"),
        "a kept key changes"
    );
    let mut world = world_of(&keys(half, MAX_STORE + 1));
    steps(&mut world, 5);
    let full = error(&world).unwrap();
    assert!(
        full.ends_with(&format!(
            "Store.Set: The store holds at most {MAX_STORE} keys"
        )),
        "{full}"
    );
    assert_eq!(
        mission(&world).store.len(),
        half,
        "the failed run left nothing"
    );

    let start = |body: &str| format!("Event.On(Enum.Event.MatchStart, function() {body} end)");
    // A value is judged by what the run leaves behind.
    let long = "local s = 'x' for i = 1, 11 do s = s .. s end";
    started(&start(&format!(
        "{long} Store.Set('s', s) Store.Set('s', nil)"
    )));
    for (body, key) in [
        (format!("{long} Store.Set('s', s)"), "s"),
        ("Store.Set('n', 0/0)".to_string(), "n"),
        ("Store.Set('t', {a = {1, 1/0}})".to_string(), "t"),
    ] {
        let mut world = world_of(&start(&body));
        world.step();
        let error = error(&world).unwrap_or_default();
        assert!(
            error.starts_with(&format!("Stored value {key} must")),
            "{body}: {error}"
        );
        assert!(mission(&world).store.is_empty());
    }
    let mut world = world_of(&start(
        "local a = {} for i = 1, 200 do a[i] = i end Store.Set('big', {a, a, a})",
    ));
    world.step();
    let error = error(&world).unwrap();
    assert!(
        error.contains("Store.Set: A stored value holds at most"),
        "{error}"
    );
}

fn world_of(script: &str) -> World {
    world(script)
}

#[test]
fn limits_stop_the_script() {
    let start = |body: &str| format!("Event.On(Enum.Event.MatchStart, function() {body} end)");
    let at = "[string \"mission.lua\"]:1: ";
    for (script, expected) in [
        (
            start("local s = 'x' for i = 1, 17 do s = s .. s end"),
            "A string of the script is longer than 64 KiB".to_string(),
        ),
        (
            "Match.Win()".to_string(),
            format!("{at}Match.Win changes the match: call it from a handler or a scene, not the script's top level"),
        ),
        (
            start(&format!("for i = 1, {} do Match.GetTick() end", mission::CALL_LIMIT + 1)),
            format!("{at}Match.GetTick: The script made more than 4096 calls in a run"),
        ),
        (
            "Event.On(Enum.Event.MatchStart, 1)".to_string(),
            format!("{at}Event.On takes the handler function second"),
        ),
        (
            "Event.On(Enum.Event.MatchStart, function() Event.On(Enum.Event.Tick, function() end) end)".to_string(),
            format!("{at}Event.On belongs at the script's top level"),
        ),
        (
            format!(
                "for i = 1, {} do Event.On(Enum.Event.Tick, function() end) end",
                sandbox::HANDLER_LIMIT + 1
            ),
            format!("A script registers at most {} handlers", sandbox::HANDLER_LIMIT),
        ),
    ] {
        let mut world = world(&script);
        world.step();
        assert_eq!(error(&world), Some(expected.as_str()), "{script}");
    }
    let mut world = world(&start("while true do end"));
    world.step();
    let error = error(&world).unwrap();
    assert!(
        error.ends_with("The script ran more than 1000000 instructions"),
        "{error}"
    );
    started(&start(&format!(
        "for i = 1, {} do Match.GetTick() end",
        mission::CALL_LIMIT
    )));
}

#[test]
fn scripts_must_compile_when_the_map_loads() {
    let error = World::new(
        content(),
        &Mission::new("Event.On(Enum.Event.MatchStart, function(").map(),
        setup(),
    )
    .err()
    .expect("a syntax error");
    assert!(
        error.to_string().contains("[string \"mission.lua\"]:1:"),
        "{error}"
    );
}

/// Takes `Store.Set` calls and hands the script one `Tick`.
struct Echo(Vec<Vec<Scalar>>);

impl sandbox::Host for Echo {
    fn call(&mut self, name: &'static str, args: Vec<Scalar>) -> Result<Vec<Scalar>, String> {
        assert_eq!(name, "Store.Set");
        self.0.push(args);
        Ok(Vec::new())
    }
    fn query(&self, name: &str) -> bool {
        spec::function(name).is_some_and(|f| f.query())
    }
    fn events(&mut self) -> Vec<(String, Scalar)> {
        vec![("Tick".into(), Scalar::Table(Vec::new()))]
    }
}

#[test]
fn instruction_counts_are_fixed() {
    // Pinned: every platform must count the same instructions.
    let script = "local function f(x) return x * 2 end
Event.On(Enum.Event.Tick, function() local s = 0 for i = 1, 10 do s = s + f(i) end Store.Set('s', s) end)";
    let mut host = Echo(Vec::new());
    let ran = sandbox::execute(script, &Default::default(), &mission::shape(), &mut host).unwrap();
    assert_eq!(
        host.0,
        [vec![Scalar::String("s".into()), Scalar::Integer(110)]]
    );
    assert_eq!(ran.instructions, 90);
}

fn ping(world: &mut World) {
    let tick = world.tick();
    world
        .enqueue(Queued {
            tick,
            player: 0,
            seq: 0,
            action: Action::Ping { position: None },
        })
        .unwrap();
}

fn refusals(world: &World) -> usize {
    world
        .state()
        .facts
        .iter()
        .filter(|f| f.message == "Cinematic dialogue is playing")
        .count()
}

#[test]
fn cinematic_dialogue_pauses_the_game_but_not_the_clock() {
    let script = r#"
local hero = Unit.Get("hero")
Event.On(Enum.Event.MatchStart, function()
  Talk.Say("Marshal", "unit.marshal", "Hold.", {seconds = 2, cinematic = true, actor = hero})
end)
Event.On(Enum.Event.Tick, function(e) Store.Set("busy", Talk.IsBusy()) Store.Set("at", e.tick) end)"#;
    let mut world = world(script);
    world.step();
    let line = mission(&world).dialogue.clone().unwrap();
    assert_eq!(
        (line.duration_ticks, line.remaining, line.until),
        (80, 80, 80)
    );
    assert_eq!(line.actor, Some(entity(&world, "hero").unwrap().id));
    assert_eq!(variable(&world, "busy"), boolean(true));
    for paused in 1..=80 {
        ping(&mut world);
        world.step();
        assert_eq!(world.state().tick, 1, "game time stands still");
        assert_eq!(world.tick(), 1 + paused, "the clock runs on");
    }
    assert_eq!(refusals(&world), 80);
    let line = mission(&world).dialogue.clone().unwrap();
    assert_eq!((line.remaining, line.until), (0, 1));
    assert_eq!(mission(&world).paused_ticks, 80);
    ping(&mut world);
    steps(&mut world, 4);
    assert_eq!(refusals(&world), 80, "commands flow again");
    assert_eq!(world.state().tick, 5);
    assert_eq!(variable(&world, "at"), int(4));
    assert_eq!(variable(&world, "busy"), boolean(false));
}

#[test]
fn ordinary_dialogue_does_not_pause() {
    let script = r#"
Event.On(Enum.Event.MatchStart, function() Talk.Say("Guard", "unit.warrior", "Over here.", {seconds = 1}) end)
Event.On(Enum.Event.Tick, function()
  if Store.Get("first") == nil then Store.Set("first", Talk.IsBusy()) end
  Store.Set("busy", Talk.IsBusy())
end)"#;
    let mut world = world(script);
    world.step();
    let line = mission(&world).dialogue.clone().unwrap();
    assert!(!line.cinematic);
    assert_eq!(
        (line.duration_ticks, line.remaining, line.until),
        (40, 0, 40)
    );
    steps(&mut world, 44);
    assert_eq!(world.state().tick, 45);
    assert_eq!(variable(&world, "first"), boolean(true));
    assert_eq!(variable(&world, "busy"), boolean(false));
}

#[test]
fn scenes_refuse_commands_until_they_end() {
    let script = r#"
Event.On(Enum.Event.MatchStart, function() Scene.Begin(30, 30) Timer.After(0.2, "cut") end)
Event.On(Enum.Event.Timer, function() Scene.End() end, {name = "cut"})"#;
    let mut world = world(script);
    world.step();
    ping(&mut world);
    world.step();
    assert_eq!(refusals(&world), 1);
    steps(&mut world, 8);
    assert_eq!(mission(&world).scene, None);
    ping(&mut world);
    world.step();
    assert_eq!(refusals(&world), 1);
}

#[test]
fn winning_ends_the_script() {
    let script = r#"
Event.On(Enum.Event.Tick, function(e)
  Store.Set("ran", e.tick)
  if e.tick == 8 then Match.Win() end
end)"#;
    let mut world = world(script);
    steps(&mut world, 20);
    let outcome = world.state().outcome.clone().unwrap();
    assert_eq!(outcome.winner, Some(Owner::Player(0)));
    assert_eq!(variable(&world, "ran"), int(8));
    let mut world =
        world_of("Event.On(Enum.Event.MatchStart, function() Match.Lose(Player.Get(1)) end)");
    world.step();
    let outcome = world.state().outcome.clone().unwrap();
    assert_eq!(
        (outcome.winner, outcome.defeated),
        (None, vec![Owner::Player(0)])
    );
}

const BUSY: &str = r#"
local hero, ambusher = Unit.Get("hero"), Unit.Get("ambusher")
Event.On(Enum.Event.MatchStart, function()
  Objective.Begin("reach")
  hero:IssueFace(70, 70)
  Store.Set("f", 0.1 + 0.2)
  Store.Set("plan", {hero = hero, path = {"a", "b"}})
  Timer.Every(0.3, "beat", {step = 2})
end)
Event.On(Enum.Event.Tick, function(e)
  local t = e.tick
  Store.Set("t" .. (t % 3), t / 7)
  if t == 12 then Talk.Say("Marshal", "unit.marshal", "Onward.", {seconds = 1, cinematic = true}) end
  if t == 40 then Objective.Complete("reach") Objective.Begin("hold") ambusher:Spawn() end
  if t == 60 then Scene.Follow(hero) end
end)
Event.On(Enum.Event.Timer, function(e)
  Store.Set("beats", (Store.Get("beats") or 0) + e.data.step * Rng.Integer(1, 6))
end, {name = "beat"})
Event.On(Enum.Event.ObjectiveChanged, function(e) Store.Set(e.id, e.state) end)"#;

fn busy() -> Mission {
    Mission::new(BUSY).entity(serde_json::json!({"id": "ambusher", "definition": "unit.warrior", "position": {"x": 80, "y": 80}, "owner": "none", "activation": "script"}))
}

fn snapshot(world: &World) -> String {
    serde_json::to_string(&world.save()).unwrap()
}

#[test]
fn missions_are_deterministic_and_survive_save_and_restore() {
    let fixture = busy();
    let mut reference = fixture.world();
    let mut trace = Vec::new();
    for _ in 0..200 {
        reference.step();
        trace.push(snapshot(&reference));
    }
    assert_eq!(error(&reference), None);
    assert_eq!(mission(&reference).paused_ticks, 40);
    assert!(entity(&reference, "ambusher").is_some());
    assert!(mission(&reference).scene.is_some());
    assert_eq!(variable(&reference, "hold"), string("Active"));
    assert!(matches!(
        variable(&reference, "beats"),
        Some(Scalar::Integer(_))
    ));

    let mut again = fixture.world();
    for expected in &trace {
        again.step();
        assert_eq!(&snapshot(&again), expected);
    }

    // Mid-turn (tick 3), mid-pause (tick 30) and mid-mission (tick 100).
    for at in [3, 30, 100] {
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
fn saves_belong_to_their_map() {
    let world = started(COUNTER);
    let save = world.save();
    let mut plain = Mission::new(COUNTER).map();
    plain.mission = None;
    assert!(World::restore(content(), &plain, save).is_err());
}

#[test]
fn the_runtime_reports_its_latest_effects() {
    let mut world = world("Event.On(Enum.Event.MatchStart, function() Match.Win() end)");
    world.step();
    assert_eq!(
        world.mission().unwrap().effects(),
        [mission::MissionEffect::Win(Owner::Player(0))]
    );
}
