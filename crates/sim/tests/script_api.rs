//! The map script API (docs/scripting.md, D202) as a script uses it: handles, events and
//! their filters, timers, the store, randomness, the top level's limits, and saves.

mod mission_fixture;

use canopy_sim::{World, mission::sandbox::Scalar};
use mission_fixture::*;
use serde_json::json;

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
        world
            .combat_teams()
            .relation(Owner::Player(0), Owner::Player(1)),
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
