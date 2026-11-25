//! A map script's doodads (D204, docs/scripting.md "Doodads"): a scenery object a script
//! hides is not drawn and the ground it closed opens, through saves; one it shows closes
//! that ground again.

use crate::terrain_fixture;

use canopy_sim::{World, mission::sandbox::Scalar};
use serde_json::json;
use terrain_fixture::{content, map, object, parse, setup};

fn world(script: &str) -> (canopy_content::map::UtcMap, World) {
    let mut document = map();
    // A 6 × 1 wall along row 60, from x 117 to 123 with its margin.
    document["authoring"]["objects"] = json!([object("gate", "asset.wall", 120.0, 60.0)]);
    document["mission"] = json!({"victory": "script", "regions": [], "script": script});
    let map = parse(document);
    let world = World::new(content(), &map, setup(2)).unwrap_or_else(|e| panic!("{e}"));
    (map, world)
}

fn open(world: &World, x: u32, y: u32) -> bool {
    world.spatial().walkable(y * terrain_fixture::SIZE + x)
}

fn store(world: &World, key: &str) -> Option<Scalar> {
    world.state().mission.as_ref()?.store.get(key).cloned()
}

#[test]
fn a_hidden_doodad_opens_its_ground_and_a_shown_one_closes_it() {
    let (map, mut world) = world(
        r#"
        local GATE = Doodad.Get("gate")
        Event.On(Enum.Event.MatchStart, function()
          local x, y = GATE:GetPosition()
          Store.Set("at", x .. "," .. y)
          Store.Set("found", #Doodad.Find({near = {x = 121, y = 60, radius = 3}}))
          Store.Set("none", Doodad.Get("nothing") == nil)
          Timer.After(1, "open")
          Timer.After(3, "close")
        end)
        Event.On(Enum.Event.Timer, function()
          GATE:SetVisible(false)
          Store.Set("shown", GATE:IsVisible())
        end, {name = "open"})
        Event.On(Enum.Event.Timer, function() GATE:SetVisible(true) end, {name = "close"})
    "#,
    );
    world.step();
    assert_eq!(store(&world, "at"), Some(Scalar::String("120,60".into())));
    assert_eq!(store(&world, "found"), Some(Scalar::Integer(1)));
    assert_eq!(store(&world, "none"), Some(Scalar::Boolean(true)));
    assert!(!open(&world, 120, 60), "the wall closes its row");
    for _ in 0..60 {
        world.step();
    }
    let m = world.state().mission.as_ref().unwrap();
    assert_eq!(m.error, None);
    assert_eq!(store(&world, "shown"), Some(Scalar::Boolean(false)));
    assert!(world.state().hidden_doodads.contains("gate"));
    assert!((118..=122).all(|x| open(&world, x, 60)), "hidden, it opens");
    // A save keeps it open.
    let mut world = World::restore(content(), &map, world.save()).unwrap();
    assert!(open(&world, 120, 60));
    for _ in 0..90 {
        world.step();
    }
    assert!(!open(&world, 120, 60), "shown again, it closes");
    assert!(world.state().hidden_doodads.is_empty());
}
