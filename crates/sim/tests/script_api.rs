//! The map script API (docs/scripting.md, D202): as a script uses it (handles, events
//! and their filters, timers, the store, randomness, the top level's limits, saves), then
//! function by function (what each call reads, the effects it queues and the reasons it
//! refuses), every function of the spec answering through the real API.

use crate::mission_fixture;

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

/// The world after the first run of `script`, failing on a script error.
fn ran(script: &str) -> World {
    started(script)
}

fn failed(script: &str) -> String {
    let mut world = world(script);
    world.step();
    error(&world)
        .unwrap_or_else(|| panic!("{script} succeeded"))
        .to_string()
}

#[test]
fn handles_compare_and_carry_methods() {
    let world = ran(r#"
        local hero = Unit.Get("hero")
        Event.On(Enum.Event.MatchStart, function()
          Store.Set("same", hero == Unit.Get("hero"))
          Store.Set("other", hero == Unit.Get("guard"))
          Store.Set("name", hero:GetName())
          Store.Set("owner", hero:GetOwner():GetNumber())
          Store.Set("alive", hero:IsAlive())
          Store.Set("text", tostring(hero))
          Store.Set("none", Unit.Get("nobody") == nil)
          local keyed = {[hero] = 1}
          Store.Set("keyed", keyed[Unit.Get("hero")])
          local x, y = Region.Get("gate"):GetCenter()
          Store.Set("gate", x + y)
        end)
    "#);
    assert_eq!(variable(&world, "same"), boolean(true));
    assert_eq!(variable(&world, "other"), boolean(false));
    assert_eq!(variable(&world, "name"), string("hero"));
    assert_eq!(variable(&world, "owner"), int(1));
    assert_eq!(variable(&world, "alive"), boolean(true));
    assert_eq!(variable(&world, "text"), string("Unit(hero)"));
    assert_eq!(variable(&world, "none"), boolean(true));
    assert_eq!(variable(&world, "keyed"), int(1));
    assert_eq!(variable(&world, "gate"), int(124));
}

#[test]
fn the_top_level_only_reads() {
    let error = failed(r#"Unit.Get("hero"):Kill()"#);
    assert!(error.contains("Unit.Kill changes the match"), "{error}");
    let error = failed(r#"Event.On("NoSuchEvent", function() end)"#);
    assert!(error.contains("no event NoSuchEvent"), "{error}");
    let error = failed(
        r#"Event.On(Enum.Event.MatchStart, function() Event.On(Enum.Event.Tick, function() end) end)"#,
    );
    assert!(error.contains("top level"), "{error}");
    let error = failed(
        r#"Event.On(Enum.Event.MatchStart, function() Unit.Get("hero"):IssueMove("x", 1) end)"#,
    );
    assert!(
        error.starts_with("[string \"mission.lua\"]:1: Unit.IssueMove: "),
        "{error}"
    );
}

#[test]
fn events_reach_the_handlers_that_match() {
    let mut world = world(
        r#"
        local hero, guard = Unit.Get("hero"), Unit.Get("guard")
        Event.On(Enum.Event.MatchStart, function()
          guard:Kill()
          Event.Raise("rang", {by = hero, n = 2})
        end)
        Event.On(Enum.Event.UnitDied, function(e)
          Store.Set("died", e.unit:GetName())
          Store.Set("dead owner", e.owner:GetNumber())
        end, {units = {guard}})
        Event.On(Enum.Event.UnitDied, function(e)
          Store.Set("wrong", true)
        end, {units = {hero}})
        Event.On(Enum.Event.Custom, function(e)
          Store.Set("rang", e.data.n)
          Store.Set("by", e.data.by == hero)
        end, {name = "rang"})
        Event.On(Enum.Event.Tick, function(e)
          Store.Set("ticks", (Store.Get("ticks") or 0) + 1)
        end)
    "#,
    );
    steps(&mut world, 12);
    assert_eq!(error(&world), None);
    assert_eq!(variable(&world, "died"), string("guard"));
    assert_eq!(variable(&world, "dead owner"), int(1));
    assert_eq!(variable(&world, "wrong"), None);
    assert_eq!(variable(&world, "rang"), int(2));
    assert_eq!(variable(&world, "by"), boolean(true));
    // A run every fourth tick: the first, then ticks 4 and 8 (and 12 when stepped to).
    assert!(matches!(
        variable(&world, "ticks"),
        Some(Scalar::Integer(3 | 4))
    ));
}

#[test]
fn timers_fire_in_game_time_and_repeat() {
    let mut world = world(
        r#"
        Event.On(Enum.Event.MatchStart, function()
          Timer.After(0.5, "once", {say = "hi"})
          Timer.Every(0.25, "often")
          Timer.After(10, "never")
        end)
        Event.On(Enum.Event.Timer, function(e)
          Store.Set("once", e.data.say)
          Store.Set("once at", Match.GetTick())
          Timer.Get("never"):Remove()
        end, {name = "once"})
        Event.On(Enum.Event.Timer, function(e)
          Store.Set("often", (Store.Get("often") or 0) + 1)
        end, {name = "often"})
        Event.On(Enum.Event.Timer, function() Store.Set("never", true) end, {name = "never"})
    "#,
    );
    steps(&mut world, 41);
    assert_eq!(error(&world), None);
    assert_eq!(variable(&world, "once"), string("hi"));
    assert!(matches!(
        variable(&world, "once at"),
        Some(Scalar::Integer(20..=23))
    ));
    assert!(matches!(
        variable(&world, "often"),
        Some(Scalar::Integer(4..=5))
    ));
    steps(&mut world, 400);
    assert_eq!(variable(&world, "never"), None);
    assert!(mission(&world).timers.iter().all(|t| t.name == "often"));
}

#[test]
fn the_store_keeps_tables_and_handles_across_saves() {
    let fixture = Mission::new(
        r#"
        Event.On(Enum.Event.MatchStart, function()
          Store.Set("plan", {hero = Unit.Get("hero"), wave = 3, path = {"a", "b"}})
          Timer.After(1, "later")
        end)
        Event.On(Enum.Event.Timer, function()
          local plan = Store.Get("plan")
          Store.Set("seen", plan.hero:GetName() .. plan.wave .. plan.path[2])
        end, {name = "later"})
    "#,
    );
    let mut world = fixture.world();
    steps(&mut world, 8);
    let mut world = reload(&world, &fixture);
    steps(&mut world, 60);
    assert_eq!(error(&world), None);
    assert_eq!(variable(&world, "seen"), string("hero3b"));
}

#[test]
fn regions_report_who_enters_and_leaves() {
    let mut world = world(
        r#"
        local hero, gate = Unit.Get("hero"), Region.Get("gate")
        Event.On(Enum.Event.MatchStart, function() hero:IssueMove(60, 75) end)
        Event.On(Enum.Event.UnitLeftRegion, function(e)
          Store.Set("left", e.unit:GetName())
        end, {region = gate, units = {hero}})
        Event.On(Enum.Event.UnitEnteredRegion, function(e)
          Store.Set("entered", e.unit:GetName())
        end, {region = gate})
    "#,
    );
    steps(&mut world, 40 * 20);
    assert_eq!(error(&world), None);
    // The hero stood in the gate when it was first watched: it only left.
    assert_eq!(variable(&world, "left"), string("hero"));
    assert_eq!(variable(&world, "entered"), None);
}

#[test]
fn created_units_are_heard_and_found() {
    let mut world = world(
        r#"
        Event.On(Enum.Event.MatchStart, function()
          Store.Set("made", Unit.Create("unit.warrior", Player.Get(1), 70, 70))
        end)
        Event.On(Enum.Event.UnitCreated, function(e)
          Store.Set("heard", e.unit == Store.Get("made"))
          Store.Set("found", #Unit.Find({definitions = {"unit.warrior"}, owners = {Player.Get(1)}}))
        end)
    "#,
    );
    steps(&mut world, 12);
    assert_eq!(error(&world), None);
    assert_eq!(variable(&world, "heard"), boolean(true));
    assert_eq!(variable(&world, "found"), int(2));
}

#[test]
fn randomness_is_the_matchs_own() {
    let script = r#"
        Event.On(Enum.Event.MatchStart, function()
          Store.Set("a", Rng.Integer(1, 1000))
          Store.Set("b", Rng.Integer(1, 1000))
          Store.Set("pick", Rng.Pick({"x", "y", "z"}))
        end)
    "#;
    let one = ran(script);
    let two = ran(script);
    assert_eq!(variable(&one, "a"), variable(&two, "a"));
    assert_ne!(variable(&one, "a"), variable(&one, "b"));
    assert!(matches!(variable(&one, "pick"), Some(Scalar::String(_))));
}

#[test]
fn objectives_announce_their_changes() {
    let mut world = world(
        r#"
        Event.On(Enum.Event.MatchStart, function() Objective.Begin("reach") end)
        Event.On(Enum.Event.ObjectiveChanged, function(e)
          Store.Set(e.id, e.state)
          if e.state == Enum.Objective.Active then Objective.Complete(e.id) end
        end)
    "#,
    );
    steps(&mut world, 12);
    assert_eq!(error(&world), None);
    assert_eq!(variable(&world, "reach"), string("Completed"));
    let _ = json!(null);
}

#[test]
fn scenes_play_their_statements_once_in_order() {
    let mut world = world(
        r#"
        local hero = Unit.Get("hero")
        Event.On(Enum.Event.MatchStart, function() Scene.Play("walk") end)
        function Scenes.walk()
          Store.Set("steps", (Store.Get("steps") or 0) + 1)
          Scene.SetCinematic(true)
          hero:IssueMove(62, 60)
          Scene.Wait(0.5)
          Store.Set("waited at", Match.GetTick())
          Store.Set("steps", (Store.Get("steps") or 0) + 1)
          Scene.WaitArrived(hero)
          Scene.SetCinematic(false)
          Store.Set("done", Scene.GetPlaying())
        end
    "#,
    );
    steps(&mut world, 40 * 15);
    assert_eq!(error(&world), None);
    // Each statement once, however often the scene's function ran.
    assert_eq!(variable(&world, "steps"), int(2));
    assert!(matches!(
        variable(&world, "waited at"),
        Some(Scalar::Integer(20..=24))
    ));
    assert_eq!(variable(&world, "done"), string("walk"));
    assert_eq!(mission(&world).cinema.scene, None);
    assert!(!mission(&world).cinema.on);
}

#[test]
fn units_are_read_and_set_through_their_handles() {
    let mut world = world(
        r#"
        local hero, guard = Unit.Get("hero"), Unit.Get("guard")
        Event.On(Enum.Event.MatchStart, function()
          local info = hero:GetInfo()
          Store.Set("info", info.name .. info.definition .. info.level .. tostring(info.hero))
          Store.Set("nearest", Unit.FindNearest(64, 60, {definitions = {"unit.warrior"}}):GetName())
          guard:SetHealth(40)
          hero:AddExperience(150)
          guard:SetPosition(70, 70)
          guard:SetFacing(90)
        end)
        Event.On(Enum.Event.HeroLeveled, function(e)
          Store.Set("leveled", e.unit:GetName() .. e.level)
        end)
        Event.On(Enum.Event.Tick, function(e)
          if e.tick == 4 then
            Store.Set("health", guard:GetHealth())
            Store.Set("facing", guard:GetFacing())
            local x, y = guard:GetPosition()
            Store.Set("at", x .. "," .. y)
          end
        end)
    "#,
    );
    steps(&mut world, 12);
    assert_eq!(error(&world), None);
    assert_eq!(variable(&world, "info"), string("herounit.marshal1true"));
    assert_eq!(variable(&world, "nearest"), string("guard"));
    assert_eq!(variable(&world, "leveled"), string("hero2"));
    assert_eq!(variable(&world, "health"), int(40));
    assert_eq!(variable(&world, "at"), string("70,70"));
    let facing = match variable(&world, "facing") {
        Some(Scalar::Integer(n)) => n as f64,
        Some(Scalar::Number(f)) => f,
        other => panic!("{other:?}"),
    };
    assert!((facing - 90.0).abs() < 0.01, "{facing}");
}

#[test]
fn cues_reach_only_their_audience() {
    let world = ran(r##"
        Event.On(Enum.Event.MatchStart, function()
          Minimap.Ping(60, 64, {colour = "#ff0000"})
          FloatingText.Show(60, 64, 25, {players = {Player.Get(2)}})
          FloatingText.Show(60, 64, "line.test", {players = Player.Get(1)})
          Minimap.Ping(60, 64, {players = Enum.Audience.All})
          Camera.Focus(Enum.Audience.All, 60, 64)
        end)
    "##);
    let cues = &mission(&world).cinema.cues;
    assert_eq!(cues.len(), 5);
    let seen = |viewer: Option<u8>| -> Vec<u32> {
        cues.iter()
            .filter(|c| c.audience.reaches(viewer))
            .map(|c| c.id)
            .collect()
    };
    assert_eq!(seen(Some(0)), [1, 3, 4, 5]);
    // An observer sees what everyone is shown.
    assert_eq!(seen(None), [1, 4, 5]);
    let error =
        failed(r#"Event.On(Enum.Event.MatchStart, function() Sound.Play("sound.none") end)"#);
    assert!(
        error.contains("Sound.Play: Unknown sound: sound.none"),
        "{error}"
    );
}

#[test]
fn the_log_changes_nothing_and_outlives_a_failed_run() {
    let body = |log: &str| {
        format!(
            r#"
        Event.On(Enum.Event.MatchStart, function()
          {log}
          Store.Set("n", Rng.Integer(1, 100))
          Unit.Get("guard"):Kill()
        end)
        Event.On(Enum.Event.UnitDied, function(e)
          {log}
          error("stop")
        end)
    "#
        )
    };
    let mut quiet = world(&body(""));
    let mut logged = world(&body(r#"Debug.Log({wave = 2, who = Unit.Get("hero")})"#));
    steps(&mut quiet, 12);
    steps(&mut logged, 12);
    assert_eq!(quiet.state(), logged.state(), "logging changes nothing");
    let lines: Vec<String> = logged
        .take_script_log()
        .into_iter()
        .map(|l| l.text)
        .collect();
    // The failed run's line is kept: it explains the failure.
    assert_eq!(lines, ["{wave = 2, who = Unit(hero)}"; 2]);
    assert!(logged.take_script_log().is_empty());
    assert!(error(&logged).unwrap().ends_with("stop"));
}

#[test]
fn names_the_match_lacks_are_warned_about_once() {
    let mut world = world(
        r#"
        Event.On(Enum.Event.Tick, function()
          FloatingText.Show(60, 60, "line.test.nowhere")
          UI.Show(Enum.Audience.All, "nowhere")
          UI.SetVisible(Enum.Audience.All, "hud/minimap", true)
        end)
    "#,
    );
    steps(&mut world, 12);
    assert_eq!(error(&world), None);
    let warnings: Vec<(bool, String)> = world
        .take_script_log()
        .into_iter()
        .map(|l| (l.warning, l.text))
        .collect();
    assert_eq!(
        warnings,
        [
            (
                true,
                "FloatingText.Show: no text has the key line.test.nowhere".to_string()
            ),
            (
                true,
                "UI.Show: no layout nowhere (the map's: none; built-in: boss-bar, banner, countdown, scoreboard, hero-pick)"
                    .to_string()
            ),
        ]
    );
}

#[test]
fn scripted_buildings_stand_where_the_maps_own_could() {
    let world = on_start(r#"Store.Set("made", Unit.Create("building.stall", P1, 61.5, 61.5))"#);
    assert!(variable(&world, "made").is_some());
    assert_eq!(
        fails(r#"Unit.Create("building.stall", P1, 62, 61.5)"#),
        "Unit.Create: building.stall at 62, 61.5: Align the building footprint to the building grid (footprint edges at -0.5 + 2k, facing in 90-degree steps; the nearest place is 61.5, 61.5)"
    );
    assert_eq!(
        fails(r#"Unit.Create("building.stall", P1, 43.5, 41.5)"#),
        "Unit.Create: building.stall at 43.5, 41.5 overlaps hall"
    );
    assert_eq!(
        fails(
            r#"Unit.Create("building.stall", P1, 61.5, 61.5) Unit.Create("building.stall", P1, 63.5, 61.5)"#
        ),
        "Unit.Create: building.stall at 63.5, 61.5 overlaps created.1"
    );
}

#[test]
fn the_generated_reference_is_current() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    for (file, wanted) in [
        (
            "docs/scripting-reference.md",
            canopy_sim::mission::spec::reference(),
        ),
        (
            "tools/lua/canopy.lua",
            canopy_sim::mission::spec::annotations(),
        ),
        (
            "docs/content-reference.md",
            canopy_content::schema::reference(),
        ),
    ] {
        let found = std::fs::read_to_string(root.join(file)).unwrap_or_default();
        assert!(
            found == wanted,
            "{file} is out of date: run `just script-docs`"
        );
    }
}

#[test]
fn the_interface_reaches_its_audience_and_answers_presses() {
    use canopy_content::placement::Owner;
    use canopy_sim::{action::Action, mission::ui::Field};
    let mut world = world(
        r#"
        local hero = Unit.Get("hero")
        Event.On(Enum.Event.MatchStart, function()
          UI.Show(Enum.Audience.All, "boss-bar")
          UI.SetText(Enum.Audience.All, "boss-bar/panel/name", "unit.marshal.name")
          UI.SetText(Player.Get(2), "boss-bar/panel/name", "someone else")
          UI.Bind(Enum.Audience.All, "boss-bar/panel/health", {unit = hero, stat = "health"})
          UI.SetList(Player.Get(1), "scoreboard/panel/rows", {{name = "a", score = 3}})
          hero:Damage(25)
        end)
        Event.On(Enum.Event.UIAction, function(e)
          Store.Set("pressed", e.node .. ":" .. e.action .. ":" .. e.index .. ":" .. e.player:GetNumber())
        end)
    "#,
    );
    world.step();
    assert_eq!(error(&world), None);
    let tick = world.tick();
    for seq in 0..2 {
        world
            .enqueue(canopy_sim::Queued {
                tick,
                player: 0,
                seq,
                action: Action::Interface {
                    node: "hero-pick/panel/heroes/2".into(),
                    action: "pick".into(),
                    index: Some(2),
                },
            })
            .unwrap();
    }
    steps(&mut world, 12);
    assert_eq!(error(&world), None);
    // Pressed twice before the script ran: heard once.
    assert_eq!(
        variable(&world, "pressed"),
        string("hero-pick/panel/heroes/2:pick:3:1")
    );
    let view = world.view(Owner::Player(0));
    let m = view.mission.as_ref().unwrap();
    let name =
        m.ui.iter()
            .find(|s| s.path == "boss-bar/panel/name" && s.field == Field::Text)
            .unwrap();
    assert_eq!(name.value, Scalar::String("unit.marshal.name".into()));
    assert!(m.ui.iter().any(|s| s.field == Field::List));
    let bar = &m.bound["boss-bar/panel/health"];
    assert!(bar.fill.is_some_and(|f| f < 1.0 && f > 0.0), "{bar:?}");
    // An observer sees what everyone is shown, not what one player is.
    let observer = world.observer_view();
    let m = observer.mission.as_ref().unwrap();
    assert!(!m.ui.iter().any(|s| s.field == Field::List));
    let error = failed(
        r#"Event.On(Enum.Event.MatchStart, function() UI.Bind(Enum.Audience.All, "x/y", {unit = 3}) end)"#,
    );
    assert!(error.contains("UI.Bind: Expected a Unit"), "{error}");
}

#[test]
fn a_players_persistent_store_carries_over_and_hears_the_matchs_end() {
    let fixture = Mission::new(
        r#"
        local P1, P2 = Player.Get(1), Player.Get(2)
        local function add(p, key)
          PersistentStore.Set(p, key, (PersistentStore.Get(p, key) or 0) + 1)
        end
        Event.On(Enum.Event.MatchStart, function()
          add(P1, "games")
          add(P2, "games")
          Store.Set("mine", PersistentStore.IsAvailable(P1))
          Store.Set("theirs", PersistentStore.IsAvailable(P2))
          Store.Set("keys", table.concat(PersistentStore.GetKeys(P1), ","))
          Timer.After(1, "win")
        end)
        Event.On(Enum.Event.Timer, function() Match.Win(P1) end, {name = "win"})
        Event.On(Enum.Event.MatchEnded, function(e)
          for _, p in ipairs(e.winners) do add(p, "wins") end
          Store.Set("ended", (Store.Get("ended") or 0) + 1)
        end)
    "#,
    );
    let mut kept = std::collections::BTreeMap::new();
    kept.insert("games".to_string(), Scalar::Integer(4));
    kept.insert("best".to_string(), Scalar::String("9 kills".into()));
    // A handle names something of one match only: it is never kept.
    let hero =
        canopy_sim::mission::sandbox::Handle::new(canopy_sim::mission::sandbox::Kind::Unit, "hero");
    kept.insert("hero".to_string(), Scalar::Handle(hero));
    let mut setup = setup();
    setup.stores.insert(0, kept);
    let mut world = World::new(content(), &fixture.map(), setup).unwrap();
    steps(&mut world, 8);
    let mut world = reload(&world, &fixture);
    steps(&mut world, 80);
    assert_eq!(error(&world), None);
    assert_eq!(variable(&world, "mine"), boolean(true));
    assert_eq!(variable(&world, "theirs"), boolean(false));
    assert_eq!(variable(&world, "keys"), string("best,games"));
    assert_eq!(variable(&world, "ended"), int(1), "the end is heard once");
    let store = world.persistent(0).expect("player 1's store");
    assert_eq!(store.get("games"), Some(&Scalar::Integer(5)));
    assert_eq!(store.get("wins"), Some(&Scalar::Integer(1)));
    assert_eq!(store.get("best"), Some(&Scalar::String("9 kills".into())));
    assert!(
        world.persistent(1).is_none(),
        "a store the game never loaded is the match's"
    );

    let error = failed(
        r#"Event.On(Enum.Event.MatchStart, function()
          PersistentStore.Set(Player.Get(1), "hero", Unit.Get("hero"))
        end)"#,
    );
    assert!(error.contains("never handles"), "{error}");
}

#[test]
fn chat_lines_and_the_lobbys_options_reach_the_script() {
    let fixture = Mission::new(
        r#"
        Event.On(Enum.Event.MatchStart, function()
          Store.Set("mode", Match.GetOption("mode"))
          Store.Set("rounds", Match.GetOption("rounds"))
          Store.Set("other", Match.GetOption("nothing") == nil)
        end)
        Event.On(Enum.Event.ChatMessage, function(e)
          Store.Set("said", e.player:GetNumber() .. ":" .. e.text)
        end)
    "#,
    );
    let mut map = fixture.map();
    let option = |id: &str, choices: &[&str]| canopy_content::map::MapOption {
        id: id.into(),
        name: format!("option.{id}"),
        choices: choices
            .iter()
            .map(|c| canopy_content::map::OptionChoice {
                id: (*c).into(),
                name: format!("option.{id}.{c}"),
            })
            .collect(),
    };
    let mission = map.mission.as_mut().unwrap();
    mission.options = vec![
        option("mode", &["all-pick", "random"]),
        option("rounds", &["three", "five"]),
    ];
    let mut setup = setup();
    setup.options.insert("mode".into(), "random".into());
    // A choice the map does not offer plays its default.
    setup.options.insert("rounds".into(), "ninety".into());
    let mut world = World::new(content(), &map, setup).unwrap();
    world.step();
    let tick = world.tick();
    world
        .enqueue(canopy_sim::Queued {
            tick,
            player: 0,
            seq: 0,
            action: canopy_sim::Action::Say {
                text: "-repick".into(),
            },
        })
        .unwrap();
    steps(&mut world, 12);
    assert_eq!(error(&world), None);
    assert_eq!(variable(&world, "mode"), string("random"));
    assert_eq!(variable(&world, "rounds"), string("three"));
    assert_eq!(variable(&world, "other"), boolean(true));
    assert_eq!(variable(&world, "said"), string("1:-repick"));
}

#[test]
fn scripts_cast_grant_statuses_research_reveal_and_realign() {
    let fixture = Mission::new(
        r#"
        local GUARD, HERO = Unit.Get("warden"), Unit.Get("hero")
        local P1, P2 = Player.Get(1), Player.Get(2)
        Event.On(Enum.Event.MatchStart, function()
          GUARD:IssueCast("ward")
          HERO:AddStatus("ability.test.ward", "blessed", {seconds = 30})
          GUARD:SetAbilityRank("ward", 2)
          P1:AddResearch("research.test.plating")
          GUARD:Damage(7)
          Vision.Reveal(P1, 100, 100, 6, 10, {detect = true})
          Camera.Focus(P1, 80, 90)
          Selection.Set(P1, {HERO, GUARD})
          P1:SetAlliance(P2, Enum.Alliance.Ally)
          P1:SetSharedVision(P2, true)
          Timer.After(1, "later")
        end)
        Event.On(Enum.Event.AbilityCast, function(e)
          Store.Set("cast", e.unit:GetName() .. ":" .. e.ability)
          Store.Set("cooling", GUARD:GetCooldown("ward") > 0)
          local listed = GUARD:GetAbilities()[1]
          Store.Set("listed", listed.binding .. ":" .. listed.ability .. ":" .. listed.rank
            .. ":" .. tostring(listed.cooldown > 0))
        end)
        Event.On(Enum.Event.UnitDamaged, function(e)
          Store.Set("hurt", e.unit:GetName() .. ":" .. e.amount)
        end, {units = {GUARD}})
        Event.On(Enum.Event.Timer, function()
          Store.Set("rank", GUARD:GetAbilityRank("ward"))
          Store.Set("blessed", HERO:HasStatus("ability.test.ward", "blessed"))
          Store.Set("researched", P1:HasResearch("research.test.plating"))
          Store.Set("allied", P1:GetAlliance(P2))
          GUARD:ResetCooldown("ward")
          HERO:RemoveStatus("ability.test.ward")
          Timer.After(1, "last")
        end, {name = "later"})
        Event.On(Enum.Event.Timer, function()
          Store.Set("ready", GUARD:GetCooldown("ward"))
          Store.Set("still", HERO:HasStatus("ability.test.ward"))
        end, {name = "last"})
    "#,
    )
    .entity(unit("warden", "unit.warden", 58.0, 60.0));
    let mut setup = setup();
    let mut second = setup.slots[0].clone();
    second.player = 1;
    setup.slots.push(second);
    // Player 2 plays from its start, moved onto the building grid.
    let mut map = fixture.map();
    map.player_starts[0].x = 141.5;
    map.player_starts[0].z = 141.5;
    let mut world = World::new(content(), &map, setup).unwrap();
    steps(&mut world, 120);
    assert_eq!(error(&world), None);
    assert_eq!(variable(&world, "cast"), string("warden:ability.test.ward"));
    assert_eq!(variable(&world, "cooling"), boolean(true));
    assert_eq!(variable(&world, "hurt"), string("warden:7"));
    assert_eq!(variable(&world, "rank"), int(2));
    assert_eq!(variable(&world, "blessed"), boolean(true));
    assert_eq!(variable(&world, "researched"), boolean(true));
    assert_eq!(variable(&world, "allied"), string("Ally"));
    assert_eq!(variable(&world, "ready"), int(0));
    assert_eq!(variable(&world, "still"), boolean(false));
    // The research's health reached the warrior (100 + 20, less the blow).
    assert_eq!(entity(&world, "warden").and_then(|e| e.hp), Some(113));
    assert_eq!(
        variable(&world, "listed"),
        string("ward:ability.test.ward:2:true")
    );
    let state = world.state();
    assert!(state.knowledge.spells.iter().any(|v| v.detect_invisible));
    assert_eq!(state.shared_vision, [(0, 1)]);
    use canopy_content::placement::Owner;
    use canopy_sim::{mission::cinema::CueKind, teams::Relation};
    assert_eq!(
        world.teams().relation(Owner::Player(0), Owner::Player(1)),
        Relation::Ally,
        "the script's alliance reaches combat"
    );
    let mine = world.view(Owner::Player(0));
    let kinds: Vec<&CueKind> = mine
        .mission
        .as_ref()
        .unwrap()
        .cinema
        .cues
        .iter()
        .map(|c| &c.kind)
        .collect();
    assert!(kinds.iter().any(|k| matches!(k, CueKind::Look { .. })));
    assert!(
        kinds
            .iter()
            .any(|k| matches!(k, CueKind::Select { units } if units.len() == 2))
    );
    let theirs = world.view(Owner::Player(1));
    assert!(
        theirs.mission.as_ref().unwrap().cinema.cues.is_empty(),
        "player 1's alone"
    );
}

#[test]
fn libraries_are_required_from_the_content() {
    let mut content = (*content()).clone();
    content.scripts.insert(
        "lanes.score".into(),
        r#"
        local Score = {}
        function Score.Add(n) Store.Set("score", (Store.Get("score") or 0) + n) end
        Event.On(Enum.Event.MatchStart, function() Score.Add(10) end)
        return Score
        "#
        .into(),
    );
    let fixture = Mission::new(
        r#"
        local Score = require("lanes.score")
        Event.On(Enum.Event.MatchStart, function()
          Score.Add(1)
          Store.Set("same", rawequal(Score, require("lanes.score")))
        end)
    "#,
    );
    let mut world = World::new(std::sync::Arc::new(content), &fixture.map(), setup()).unwrap();
    world.step();
    assert_eq!(error(&world), None);
    // The library's own handler ran first: it registered before the script's.
    assert_eq!(variable(&world, "score"), int(11));
    assert_eq!(variable(&world, "same"), boolean(true));
}

#[test]
fn scripts_read_and_set_a_shops_stock() {
    let fixture = Mission::new(
        r#"
        local STALL = Unit.Get("stall")
        Event.On(Enum.Event.MatchStart, function()
          Store.Set("before", STALL:GetWareStock("item.charm"))
          STALL:SetWareStock("item.charm", 0)
          Timer.After(0.5, "look")
        end)
        Event.On(Enum.Event.Timer, function()
          Store.Set("after", STALL:GetWareStock("item.charm"))
          Timer.After(0.75, "later")
        end, {name = "look"})
        Event.On(Enum.Event.Timer, function()
          Store.Set("later", STALL:GetWareStock("item.charm"))
        end, {name = "later"})
    "#,
    )
    .entity(json!({"id": "stall", "definition": "building.stall", "position": {"x": 81.5, "y": 81.5}, "owner": "none", "initialState": {"construction": "complete"}}));
    let mut world = fixture.world();
    steps(&mut world, 120);
    assert_eq!(error(&world), None);
    assert_eq!(variable(&world, "before"), int(2));
    assert_eq!(variable(&world, "after"), int(0));
    // Sold out, it grows back one at a time.
    assert_eq!(variable(&world, "later"), int(1));
}

#[test]
fn a_fallen_heros_return_is_read_from_its_timer() {
    let mut world = started(
        r#"
        local HERO = Unit.Get("hero")
        Event.On(Enum.Event.MatchStart, function() HERO:Kill() end)
        Event.On(Enum.Event.UnitDied, function(e)
          Timer.After(9, "revive." .. e.unit:GetName(), {hero = e.unit})
          Timer.After(2, "look")
        end, {heroes = true})
        Event.On(Enum.Event.Timer, function()
          Store.Set("alive", HERO:IsAlive())
          Store.Set("left", math.ceil(Timer.Get("revive." .. HERO:GetName()):GetRemaining()))
        end, {name = "look"})
    "#,
    );
    steps(&mut world, 120);
    assert_eq!(error(&world), None);
    assert_eq!(variable(&world, "alive"), boolean(false));
    assert_eq!(variable(&world, "left"), int(7));
}

#[test]
fn scripts_give_units_bonuses_stats_and_set_the_reward_rates() {
    let fixture = Mission::new(
        r#"
        local HERO = Unit.Get("hero")
        Event.On(Enum.Event.MatchStart, function()
          HERO:SetBonus({maxHealth = 100, armour = 5, attackSpeed = 20})
          HERO:SetStat("strength", 24, 4)
          Match.SetRewardRates(200, 150)
          Timer.After(0.5, "look")
        end)
        Event.On(Enum.Event.Timer, function()
          Store.Set("health", HERO:GetMaxHealth())
        end, {name = "look"})
    "#,
    );
    let mut map = fixture.map();
    map.mission.as_mut().unwrap().stats = vec![canopy_content::map::MapStat {
        id: "strength".into(),
        name: "stat.strength".into(),
        icon: None,
        description: None,
    }];
    let mut world = World::new(content(), &map, setup()).unwrap();
    steps(&mut world, 40);
    assert_eq!(error(&world), None);
    let hero = entity(&world, "hero").unwrap();
    let scripted = hero.scripted.as_ref().expect("scripted");
    assert_eq!(scripted.bonus.max_hp, 100);
    assert_eq!(scripted.bonus.attack_speed_permille, 200);
    assert_eq!(scripted.stats.get("strength"), Some(&(24, 4)));
    // The bonus is part of the unit's stats: 100 health of its level and 100 more.
    assert_eq!(variable(&world, "health"), int(200));
    let rates = world.state().reward_rates;
    assert_eq!(
        (rates.bounty_permille, rates.experience_permille),
        (2000, 1500)
    );
}

#[test]
fn the_nearest_unit_is_found_among_all_of_them() {
    // More units than a search answers, the nearest made last.
    let mut world = world(
        r#"
        Event.On(Enum.Event.MatchStart, function()
          for i = 1, 110 do Unit.Create("unit.warrior", Player.None(), 20, 20) end
          Unit.Create("unit.warrior", Player.None(), 80, 80)
        end)
        Event.On(Enum.Event.Tick, function(e)
          if e.tick > 0 then
            Store.Set("nearest", Unit.FindNearest(80, 80, {owners = {Player.None()}}):GetName())
          end
        end)
    "#,
    );
    steps(&mut world, 5);
    assert_eq!(error(&world), None);
    assert_eq!(variable(&world, "nearest"), string("created.111"));
}

#[test]
fn stock_and_health_changes_in_one_run_add_up() {
    let mut world = world(
        r#"
        local P1, guard = Player.Get(1), Unit.Get("guard")
        Event.On(Enum.Event.MatchStart, function()
          P1:SetStock("item.nectar", 100)
          P1:SetStock("item.nectar", 50)
          P1:AddStock("item.nectar", 7)
          guard:SetHealth(10)
        end)
        Event.On(Enum.Event.Tick, function(e)
          if e.tick == 4 then
            guard:AddHealth(5)
            guard:AddHealth(5)
            P1:AddStock("item.nectar", 3)
            P1:SetStock("item.nectar", 20)
          end
        end)
    "#,
    );
    let stock = |world: &World| {
        world.state().wallets[&canopy_content::placement::Owner::Player(0)]
            .get("item.nectar")
            .copied()
    };
    world.step();
    assert_eq!(error(&world), None);
    assert_eq!(stock(&world), Some(57));
    steps(&mut world, 4);
    assert_eq!(stock(&world), Some(20));
    assert_eq!(entity(&world, "guard").unwrap().hp, Some(20));
}

#[test]
fn a_kill_kills_whatever_its_health() {
    // Health past any damage a scripted hit could deal.
    let mut world = world(
        r#"
        local guard = Unit.Get("guard")
        Event.On(Enum.Event.MatchStart, function()
          guard:SetBonus({maxHealth = 100000})
          guard:SetHealth(1000000)
        end)
        Event.On(Enum.Event.Tick, function(e)
          if e.tick == 4 then Store.Set("killed", guard:Kill()) end
          if e.tick == 8 then Store.Set("again", guard:Kill()) end
        end)
    "#,
    );
    world.step();
    assert_eq!(entity(&world, "guard").unwrap().hp, Some(100_100));
    steps(&mut world, 5);
    assert_eq!(error(&world), None);
    assert_eq!(variable(&world, "killed"), boolean(true));
    assert!(entity(&world, "guard").is_none(), "the guard died");
    steps(&mut world, 4);
    assert_eq!(variable(&world, "again"), boolean(false));
}

#[test]
fn what_the_saved_state_cannot_hold_is_refused() {
    for (call, refusal) in [
        (
            "Timer.After(1, 't', {x = 0/0})",
            "Timer.After: A timer's data holds only finite numbers",
        ),
        (
            "Event.Raise('e', {1/0})",
            "Event.Raise: An event's data holds only finite numbers",
        ),
    ] {
        let error = failed(&format!(
            "Event.On(Enum.Event.MatchStart, function() {call} end)"
        ));
        assert!(error.ends_with(refusal), "{call}: {error}");
    }
}

// Function by function.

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
        r#"Store.Set("warriors", P1:GetUnitCount("unit.warrior"))
           Store.Set("halls", P1:GetUnitCount("building.hall"))
           Store.Set("neutral", NONE:GetUnitCount("unit.settler"))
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
        fails("P1:GetUnitCount('item.nectar')"),
        "Player.GetUnitCount: item.nectar is no unit or building"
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
           Store.Set("contains", GATE:HasPoint(60, 68) and not GATE:HasPoint(60, 68.5))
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
           hero:Restore()"#,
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
            MissionEffect::Restore {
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
        fails("hall:Restore()"),
        "Unit.Restore: Only a unit is restored"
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
  ambusher:Activate()
  ambusher:IssueMove(90, 90)
  Store.Set("now", Player.None():GetUnitCount("unit.bandit"))
end)
Event.On(Enum.Event.Tick, function()
  Store.Set("later", Player.None():GetUnitCount("unit.bandit"))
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
            "Unit.Get('ambusher'):Activate() Unit.Get('ambusher'):Activate()",
            "ambusher was already activated",
        ),
        ("guard:Activate()", "guard is not held for the script"),
    ] {
        let mut world = ambush(&script(body)).world();
        world.step();
        assert!(error(&world).unwrap().ends_with(expected), "{body}");
    }
    // A later run cannot spawn it again either.
    let mut world = ambush(
        r#"
local ambusher = Unit.Get("ambusher")
Event.On(Enum.Event.MatchStart, function() ambusher:Activate() end)
Event.On(Enum.Event.Tick, function(e) if e.tick > 0 then ambusher:Activate() end end)"#,
    )
    .world();
    steps(&mut world, 5);
    assert!(
        error(&world)
            .unwrap()
            .ends_with("Unit.Activate: ambusher was already activated")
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
        "Store.Set('joined', volunteer:SetDefinition('unit.brute', P1))",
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
        "Store.Set('ok', volunteer:SetDefinition('unit.bandit', NONE, 'camp.ambush'))",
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

    let mut world = Mission::new(&script("Store.Set('ok', Unit.Get('ambusher'):SetDefinition('unit.warrior', P1))"))
        .entity(json!({"id": "ambusher", "definition": "unit.settler", "position": {"x": 80, "y": 80}, "owner": "none", "activation": "script"}))
        .world();
    world.step();
    assert_eq!(variable(&world, "ok"), boolean(false), "not spawned yet");

    let target = "definition must be an ordinary unit, a camp's when camp is given";
    for (call, expected) in [
        ("volunteer:SetDefinition('unit.bandit', NONE)", target),
        ("volunteer:SetDefinition('unit.marshal', P1)", target),
        ("volunteer:SetDefinition('building.hall', P1)", target),
        (
            "volunteer:SetDefinition('unit.warrior', P1, 'camp.ambush')",
            "camp must be an uncleared camp, for a unit of nobody's",
        ),
        (
            "volunteer:SetDefinition('unit.bandit', NONE, 'camp.missing')",
            "camp must be an uncleared camp, for a unit of nobody's",
        ),
        (
            "hero:SetDefinition('unit.warrior', P1)",
            "Only an ordinary unit outside any other changes definition",
        ),
        (
            "volunteer:SetDefinition('unit.warrior', Player.Get(5))",
            "The owner is not in this match",
        ),
    ] {
        let mut world = wounded(&script(call)).world();
        world.step();
        let error = error(&world).unwrap_or_default();
        assert!(
            error.ends_with(&format!("Unit.SetDefinition: {expected}")),
            "{call}: {error}"
        );
    }
}

#[test]
fn dialogue_lines() {
    let world = on_start(
        r#"Talk.Show("Marshal", "unit.marshal", "First.", {seconds = 1})
           Talk.Show("Guard", "unit.warrior", "Second.", {seconds = 1.5, cinematic = false, actor = guard})"#,
    );
    let line = mission(&world).dialogue.last().cloned().unwrap();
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
            r#"Talk.Show("M", "unit.marshal", "x", {seconds = 1, cinematic = true, actor = guard})"#
        ),
        "Talk.Show: The actor must be a living unit of the portrait's definition"
    );
    assert_eq!(
        fails(r#"Talk.Show("M", "unit.marshal", "x", {seconds = 1, actor = "hero"})"#),
        "Talk.Show: options.actor must be a Unit"
    );
    assert_eq!(
        fails(r#"Talk.Show("M", "unit.missing", "x", {seconds = 1})"#),
        "Talk.Show: No definition unit.missing for the portrait"
    );
    assert_eq!(
        fails(r#"Talk.Show("M", "unit.marshal", "x", {seconds = 1, cinematic = "yes"})"#),
        "Talk.Show: options.cinematic must be true or false"
    );
    assert_eq!(
        fails(r#"Talk.Show("M", "unit.marshal", "x", {seconds = 0.5})"#),
        "Talk.Show: options.seconds must be a number in 1..60"
    );
    assert_eq!(
        fails(r#"Talk.Show("M", "unit.marshal", "", {seconds = 1})"#),
        "Talk.Show: line must be a text key (at most 2000 characters)"
    );
    assert_eq!(
        fails(&format!(
            r#"Talk.Show("{}", "unit.marshal", "x", {{seconds = 1}})"#,
            "m".repeat(81)
        )),
        "Talk.Show: speaker must be a text key (at most 80 characters)"
    );
    assert_eq!(
        fails(r#"Talk.Show("M", "unit.marshal", "x", {duration = 1})"#),
        "Talk.Show: Unknown option duration (known: seconds, cinematic, actor, players)"
    );
    assert_eq!(
        fails(r#"Talk.Show("M", "unit.marshal", "x", 1)"#),
        "Talk.Show: options must be a table of named fields"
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
    assert_eq!(mission(&world).objective_lines[0].text, "Hold the gate");
    assert_eq!(variable(&world, "hold"), string("Active"));
    assert_eq!(variable(&world, "reach"), boolean(true));
    assert_eq!(variable(&world, "unstarted"), boolean(true));
    let world = on_start(r#"Objective.Begin("reach") Objective.SetText("Custom text")"#);
    assert_eq!(
        mission(&world).objective_lines.last().unwrap().text,
        "Custom text"
    );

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
    let world = on_start(r##"Store.Set("n", select("#", Match.Win(P1)))"##);
    assert_eq!(variable(&world, "n"), int(0));
    assert_eq!(effects(&world), [MissionEffect::Win(Owner::Player(0))]);
    let world = on_start("Match.Lose(P2)");
    assert_eq!(effects(&world), [MissionEffect::Lose(Owner::Player(1))]);
    assert_eq!(
        fails("Match.Win(1)"),
        "Match.Win: who must be a Player or a Team"
    );
    assert_eq!(fails("Match.Lose()"), "Match.Lose: who is missing");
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
    mission::tick(
        state,
        world.catalog(),
        &script,
        systems,
        &mut Default::default(),
    )
}

fn store(state: &State) -> &BTreeMap<String, Scalar> {
    &state.mission.as_ref().unwrap().store
}

#[test]
fn item_exchanges_read_their_own_writes() {
    let world = world(&script(
        r#"Store.Set("gave", hero:AddItem("item.charm"))
  Store.Set("has", hero:HasItem("item.charm"))
  Store.Set("taken", hero:RemoveItem("item.charm"))
  Store.Set("twice", hero:RemoveItem("item.charm"))
  Store.Set("a", hero:AddItem("item.charm"))
  Store.Set("b", hero:AddItem("item.charm"))
  Store.Set("full", hero:AddItem("item.charm"))
  Store.Set("guard", guard:AddItem("item.charm"))"#,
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
        fails("hero:AddItem('item.nectar')"),
        "Unit.AddItem: item.nectar is no item a hero carries"
    );
    assert_eq!(
        fails("hero:HasItem(3)"),
        "Unit.HasItem: item must be a content id"
    );
    assert_eq!(
        fails("Unit.RemoveItem('missing', 'item.charm')"),
        "Unit.RemoveItem: unit must be a Unit"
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
        mission::tick(
            &mut state,
            world.catalog(),
            &script,
            &Current,
            &mut Default::default(),
        );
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
             and Timer.After(1, "t").Remove == Timer.Remove)"#,
    );
    assert_eq!(variable(&world, "all"), boolean(true));
}

#[test]
fn a_script_sets_the_charges_an_item_shows() {
    let world = world(&script(
        r#"hero:AddItem("item.charm")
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

/// Scripted damage from nobody credits no player and no unit with the kill.
#[test]
fn a_scripted_kill_from_nobody_names_no_killer() {
    let mut world = started(
        r#"
        local guard = Unit.Get("guard")
        Event.On(Enum.Event.MatchStart, function() guard:Damage(100000) end)
        Event.On(Enum.Event.UnitDied, function(e)
          Store.Set("nobody", e.killer == nil and e.killerUnit == nil)
        end, {units = {guard}})
    "#,
    );
    steps(&mut world, 12);
    assert_eq!(variable(&world, "nobody"), boolean(true));
}

/// What a script needs to play a seat as a player would (Defense of the Forest's bots): one
/// read of every unit a player sees, a unit's order, a shop's wares, a purchase as the
/// owner's command, what an item is and what a kill pays.
#[test]
fn a_script_reads_orders_and_shops_as_a_player() {
    let fixture = Mission::new(
        r#"
        local hero, STALL = Unit.Get("buyer"), Unit.Get("stall")
        Event.On(Enum.Event.MatchStart, function()
          local mine = 0
          for _, r in ipairs(Unit.FindInfo({owners = {Player.Get(1)}})) do
            if r.unit == hero and r.hero and r.range == 1 and r.damage == 1 then mine = mine + 1 end
          end
          Store.Set("mine", mine)
          local ware = STALL:GetWares(hero)[1]
          Store.Set("ware", ware.item .. ware.stock .. #ware.price)
          Store.Set("tier", Item.GetInfo("item.charm").tier)
          Store.Set("bounty", Unit.Get("cart"):GetBounty()[1].amount)
          Store.Set("stash", #Player.Get(1):GetStash())
          hero:IssueBuy(STALL, "item.charm")
          hero:IssueMove(70, 60)
        end)
        Event.On(Enum.Event.Tick, function(e)
          if e.tick == 4 then
            local order = hero:GetOrder()
            Store.Set("order", order.kind .. order.x .. order.y)
            Store.Set("items", #hero:GetItems())
          end
        end)
    "#,
    )
    .entity(json!({"id": "stall", "definition": "building.stall", "position": {"x": 61.5, "y": 55.5}, "owner": "none", "initialState": {"construction": "complete"}}))
    .entity(json!({"id": "cart", "definition": "unit.cart", "position": {"x": 80, "y": 80}, "owner": "none"}))
    // A hero that sees: a shop sells only to a player who sees it.
    .entity(unit("buyer", "unit.captain", 60.0, 58.0));
    let mut world = fixture.world();
    steps(&mut world, 8);
    assert_eq!(error(&world), None);
    assert_eq!(variable(&world, "mine"), int(1));
    assert_eq!(variable(&world, "ware"), string("item.charm20"));
    assert_eq!(variable(&world, "tier"), int(1));
    assert_eq!(variable(&world, "bounty"), int(30));
    assert_eq!(variable(&world, "stash"), int(0));
    assert_eq!(variable(&world, "order"), string("Move7060"));
    assert_eq!(variable(&world, "items"), int(1));
}

/// A map whose script plays its computer seats (`mission.computers: script`) gets no
/// skirmish AI for them; the script still knows them as computers. Without the declaration
/// the skirmish AI plays them.
#[test]
fn a_map_may_play_its_computer_seats_itself() {
    let fixture = Mission::new(
        r#"
        Event.On(Enum.Event.MatchStart, function()
          Store.Set("computer", Player.Get(1):IsComputer())
        end)
    "#,
    );
    let mut setup = setup();
    setup.slots[0].kind = canopy_sim::SlotKind::Ai;
    let skirmish = World::new(content(), &fixture.map(), setup.clone()).expect("a match");
    assert_eq!(skirmish.ai_summaries().len(), 1);
    let mut map = fixture.map();
    map.mission.as_mut().expect("a mission").computers =
        Some(canopy_content::map::Computers::Script);
    let mut scripted = World::new(content(), &map, setup).expect("a match");
    assert!(scripted.ai_summaries().is_empty());
    steps(&mut scripted, 4);
    assert_eq!(variable(&scripted, "computer"), boolean(true));
}
