//! Reading `.utcmap` documents: what the old parser accepts, rejects and returns.

mod map_fixture;

use canopy_content::map::{
    DEFAULT_MAP_NAME, Exploration, HeightMode, StampVariant, UtcMap, WeatherKind,
};
use map_fixture::{map, parse, remove, set, with};
use serde_json::{Value, json};

fn rejected(document: Value) -> String {
    match parse(document) {
        Ok(_) => panic!("accepted an invalid map"),
        Err(errors) => errors.to_string(),
    }
}

#[test]
fn minimal_map_parses_with_defaults() {
    let mut document = map();
    remove(&mut document, "/name");
    remove(&mut document, "/stamps");
    let parsed = parse(document).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(parsed.name, DEFAULT_MAP_NAME);
    assert!(parsed.stamps.is_empty());
    assert!(!parsed.sandbox);
    assert_eq!(parsed.biome(), canopy_content::map::DEFAULT_BIOME);
    assert_eq!(parsed.exploration(), Exploration::Explored);
    let object = &parsed.authoring.objects[0];
    assert_eq!(
        (object.elevation, object.yaw, object.scale),
        (0.0, 0.0, 1.0)
    );
    assert_eq!(object.height_mode, HeightMode::Terrain);
    assert!(object.visible && !object.locked);
    assert_eq!(parsed.player_start(2).map(|s| s.x), Some(200.5));
}

#[test]
fn normalises_like_the_old_parser() {
    let mut document = map();
    set(&mut document, "/name", json!("  Spaced  "));
    set(&mut document, "/description", json!(" \n "));
    set(&mut document, "/sandbox", json!(false));
    set(
        &mut document,
        "/stamps",
        json!([
            {"id": "s1", "asset": "pebble", "x": 3, "y": 4, "scale": 1, "variant": "slate", "note": "ignored"},
            {"id": "s2", "asset": "pebble", "x": 5, "y": 6, "scale": 2},
        ]),
    );
    set(
        &mut document,
        "/landscape",
        json!({
            "environment": {"hour": 7, "playing": true, "season": "summer", "light": null, "weather": {"kind": "rain"}},
            "water": null,
        }),
    );
    let parsed = parse(document).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(parsed.name, "Spaced");
    assert_eq!(parsed.description, None);
    assert_eq!(parsed.stamps[0].scale, None);
    assert_eq!(parsed.stamps[0].variant, Some(StampVariant::Slate));
    assert_eq!(parsed.stamps[1].scale, Some(2.0));
    let landscape = parsed.landscape.as_ref().expect("landscape");
    assert_eq!(landscape.water, None);
    assert_eq!(
        landscape.environment.weather.as_ref().map(|w| w.kind),
        Some(WeatherKind::Rain)
    );
    let saved = serde_json::to_value(&parsed).expect("serialisable");
    assert_eq!(saved.get("sandbox"), None);
    assert_eq!(
        saved["landscape"],
        json!({"environment": {"hour": 7.0, "playing": true, "weather": {"kind": "rain"}}})
    );
    assert_eq!(saved["stamps"][0].get("note"), None);
}

#[test]
fn round_trips() {
    let mut document = with(
        "/mission",
        json!({
            "script": "Event.On(Enum.Event.MatchStart, function() end)",
            "regions": [{"id": "gate", "x": 4, "y": 5, "radius": 3}],
            "objectives": [{"id": "win", "title": "Win", "description": "Win it"}],
        }),
    );
    set(
        &mut document,
        "/playerStarts",
        json!([{"player": 1, "x": 40.5, "z": 40.5, "setup": "setup.test", "mainFort": "fort"}]),
    );
    let parsed = parse(document).unwrap_or_else(|e| panic!("{e}"));
    let mission = parsed.mission.as_ref().expect("mission");
    assert!(!mission.objectives.as_ref().expect("objectives")[0].optional);
    assert_eq!(parsed.exploration(), Exploration::Hidden);
    let again = parse(serde_json::to_value(&parsed).expect("serialisable")).expect("reparses");
    assert_eq!(again, parsed);
}

/// What scenery objects show besides their model (D118) is kept as written, and an object
/// without it saves exactly as before.
#[test]
fn scenery_looks_round_trip() {
    let plain = parse(map()).expect("parses");
    let saved = serde_json::to_value(&plain).expect("serialisable");
    let object = saved["authoring"]["objects"][0].as_object().unwrap();
    for key in ["pitch", "roll", "tint", "light", "effects"] {
        assert!(!object.contains_key(key), "{key} saved without being set");
    }
    let mut document = map();
    let look = json!({
        "pitch": 0.2, "roll": -0.1, "tint": "#c0a080",
        "light": {"color": "#ff8a35", "intensity": 3, "range": 7, "socket": "socket_flame",
                  "flicker": {"amount": 0.3, "rate": 6}},
        "effects": [{"effect": "effect.flame", "socket": "socket_flame", "y": 0.2}],
    });
    for (k, v) in look.as_object().unwrap() {
        document["authoring"]["objects"][0][k] = v.clone();
    }
    let parsed = parse(document).unwrap_or_else(|e| panic!("{e}"));
    let object = &parsed.authoring.objects[0];
    assert_eq!((object.pitch, object.roll), (0.2, -0.1));
    assert_eq!(object.tint.as_deref(), Some("#c0a080"));
    assert_eq!(object.light.as_ref().and_then(|l| l.range), Some(7.0));
    let again = parse(serde_json::to_value(&parsed).expect("serialisable")).expect("reparses");
    assert_eq!(again, parsed);
}

#[test]
fn packages_round_trip() {
    let folder = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("map-format");
    let _ = std::fs::remove_dir_all(&folder);
    let mut parsed = parse(map()).expect("parses");
    // A package keeps its terrain as blocks (D82).
    let path = folder.join("fixture.utcm");
    assert!(canopy_content::map::package::write(&parsed, "fixture", "1.0.0", &path).is_err());
    let mut blocks = canopy_content::map::blocks::Blocks::flat(parsed.size);
    blocks.set(5, 5, canopy_content::map::blocks::Block::ground(2));
    parsed.authoring.terrain = blocks.terrain(parsed.size);
    canopy_content::map::package::write(&parsed, "fixture", "1.0.0", &path).expect("written");
    let loaded = canopy_content::map::package::load(&path).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(loaded, parsed);
    // A package in the old format, its ground painted in map.json, is refused.
    let file = path.join("map.json");
    let mut old: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    old["terrain"] = json!({"paint": [], "waterProfiles": []});
    std::fs::write(&file, old.to_string()).unwrap();
    assert!(canopy_content::map::package::load(&path).is_err());
    let summary = canopy_content::map::package::summary(&path).unwrap();
    assert_eq!(summary.name, "Fixture");
    assert_eq!(summary.starts.len(), parsed.player_starts.len());
    assert!(canopy_content::map::package::load(&folder.join("missing.utcm")).is_err());
}

/// Lakes, ramps on outlines, rivers and hills (D191) are kept in `terrain/curves.json`
/// with what they made; a map without any has no such file.
#[test]
fn curves_round_trip_in_their_own_file() {
    use canopy_content::map::blocks::Blocks;
    use canopy_content::map::curves::{Hill, Lake, River};
    use canopy_content::map::outline::{Outline, OutlineKind};
    use canopy_content::map::package::{self, CURVES_FILE};
    let folder = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("map-curves");
    let _ = std::fs::remove_dir_all(&folder);
    let mut parsed = parse(map()).expect("parses");
    let size = parsed.size;
    let mut blocks = Blocks::flat(size);
    parsed.authoring.terrain = blocks.terrain(size);
    let path = folder.join("curves.utcm");
    package::write(&parsed, "curves", "1.0.0", &path).expect("written");
    assert!(!path.join(CURVES_FILE).exists());
    let prior = blocks.clone();
    blocks.outlines = vec![Outline {
        id: "pond".into(),
        points: vec![[20.0, 20.0], [30.0, 18.0], [32.0, 30.0], [21.0, 31.0]],
        sharp: Vec::new(),
        level: 1,
        kind: OutlineKind::Water,
        settings: Default::default(),
    }];
    blocks.curves.lakes = vec![Lake {
        outline: "pond".into(),
        surface: 2.1,
        depth: 1.5,
    }];
    blocks.curves.rivers = vec![River {
        id: "r".into(),
        points: vec![[5.0, 40.0], [40.0, 45.0]],
        sharp: Vec::new(),
        surface: vec![2.4, 2.0],
        width: vec![4.0],
        depth: vec![1.0],
    }];
    blocks.curves.hills = vec![Hill {
        id: "h".into(),
        points: vec![[40.0, 5.0], [55.0, 8.0], [50.0, 20.0]],
        sharp: vec![1],
        height: 2.0,
        falloff: 4.0,
    }];
    blocks.settle_outlines(&prior);
    parsed.authoring.terrain = blocks.terrain(size);
    package::write(&parsed, "curves", "1.0.0", &path).expect("written");
    let text = std::fs::read_to_string(path.join(CURVES_FILE)).unwrap();
    assert!(
        text.contains("\"lakes\"") && !text.contains("\"ramps\""),
        "{text}"
    );
    let loaded = package::load(&path).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(loaded, parsed);
    let mut bad: Value = serde_json::from_str(&text).unwrap();
    bad["rivers"][0]["wide"] = json!(3);
    std::fs::write(path.join(CURVES_FILE), bad.to_string()).unwrap();
    assert!(package::load(&path).is_err());
}

/// Ground details (D133) are kept in their own file, in the order they were placed; a
/// map without any has no such file, and one out of range is refused.
#[test]
fn ground_details_round_trip_in_their_own_file() {
    use canopy_content::map::Detail;
    use canopy_content::map::package::{self, DETAILS_FILE};
    let folder = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("map-details");
    let _ = std::fs::remove_dir_all(&folder);
    let mut parsed = parse(map()).expect("parses");
    parsed.authoring.terrain =
        canopy_content::map::blocks::Blocks::flat(parsed.size).terrain(parsed.size);
    let path = folder.join("details.utcm");
    package::write(&parsed, "details", "1.0.0", &path).expect("written");
    assert!(!path.join(DETAILS_FILE).exists());
    let detail = |piece: &str, x: f64, yaw: f64| Detail {
        set: "pebbles".into(),
        piece: piece.into(),
        x,
        z: 12.25,
        yaw,
        size: 1.4,
        patch: None,
    };
    parsed.authoring.details = vec![
        detail("slab", 40.5, 0.0),
        detail("stain", 8.0, 1.57),
        detail("slab", 9.75, -3.0),
    ];
    package::write(&parsed, "details", "1.0.0", &path).expect("written");
    let text = std::fs::read_to_string(path.join(DETAILS_FILE)).unwrap();
    assert!(text.contains("\"yaw\": 1.57") && text.matches("yaw").count() == 2);
    let loaded = package::load(&path).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(loaded, parsed);
    let mut bad: Value = serde_json::from_str(&text).unwrap();
    bad["details"][1]["size"] = json!(0.0);
    std::fs::write(path.join(DETAILS_FILE), bad.to_string()).unwrap();
    let error = package::load(&path).unwrap_err().to_string();
    assert!(error.contains("details[1].size"), "{error}");
    parsed.authoring.details.clear();
    package::write(&parsed, "details", "1.0.0", &path).expect("written");
    assert!(!path.join(DETAILS_FILE).exists());
}

/// The editor's patches (D169) are kept in their own file beside the scenery they made;
/// a piece naming a patch the map lacks is refused, and a map without any has no file.
#[test]
fn patches_round_trip_in_their_own_file_with_their_pieces() {
    use canopy_content::map::package::{self, PATCHES_FILE, SCENERY_FILE};
    use canopy_content::map::{AuthoredObject, Patch};
    let folder = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("map-patches");
    let _ = std::fs::remove_dir_all(&folder);
    let mut parsed = parse(map()).expect("parses");
    parsed.authoring.terrain =
        canopy_content::map::blocks::Blocks::flat(parsed.size).terrain(parsed.size);
    let path = folder.join("patches.utcm");
    parsed.authoring.patches = vec![Patch {
        id: "patch-1".into(),
        recipe: "patch.grove".into(),
        seed: 4,
        density: 1.5,
        outline: vec![vec![[10.0, 10.0], [30.0, 12.0], [20.0, 30.0]]],
        painted: vec![[14, 18, 6, 0], [15, 17, 8, 2]],
    }];
    parsed.authoring.objects.push(AuthoredObject {
        patch: Some("patch-1".into()),
        ..AuthoredObject::new("patch-1.1", "scenery.test", 20.0, 18.0)
    });
    package::write(&parsed, "patches", "1.0.0", &path).expect("written");
    let loaded = package::load(&path).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(loaded, parsed);
    let scenery = std::fs::read_to_string(path.join(SCENERY_FILE)).unwrap();
    let mut bad: Value = serde_json::from_str(&scenery).unwrap();
    let last = bad["objects"].as_array().unwrap().len() - 1;
    bad["objects"][last]["patch"] = json!("patch-9");
    std::fs::write(path.join(SCENERY_FILE), bad.to_string()).unwrap();
    let error = package::load(&path).unwrap_err().to_string();
    assert!(error.contains(".patch"), "{error}");
    parsed.authoring.patches.clear();
    parsed.authoring.objects.pop();
    package::write(&parsed, "patches", "1.0.0", &path).expect("written");
    assert!(!path.join(PATCHES_FILE).exists());
}

/// A mission's autoplay plan travels with its package (`autoplay.lua`) but is no part of
/// the map's identity: adding or changing it leaves the digest as it was.
#[test]
fn an_autoplay_plan_travels_outside_the_identity() {
    use canopy_content::map::package::{self, AUTOPLAY_SCRIPT};
    let folder = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("map-autoplay");
    let _ = std::fs::remove_dir_all(&folder);
    let mut document = with(
        "/mission",
        json!({"script": "Event.On(Enum.Event.MatchStart, function() end)", "regions": []}),
    );
    set(&mut document, "/playerStarts", json!([]));
    let mut parsed = parse(document).unwrap_or_else(|e| panic!("{e}"));
    parsed.authoring.terrain =
        canopy_content::map::blocks::Blocks::flat(parsed.size).terrain(parsed.size);
    let path = folder.join("plan.utcm");
    package::write(&parsed, "plan", "1.0.0", &path).expect("written");
    assert!(!path.join(AUTOPLAY_SCRIPT).exists());
    let digest = |p: &std::path::Path| {
        canopy_content::package::Package::open(p)
            .unwrap()
            .digest()
            .unwrap()
    };
    let without = digest(&path);
    parsed.mission.as_mut().unwrap().autoplay = Some("go(10, 10)\n".into());
    package::write(&parsed, "plan", "1.0.0", &path).expect("written");
    assert_eq!(
        std::fs::read_to_string(path.join(AUTOPLAY_SCRIPT)).unwrap(),
        "go(10, 10)\n"
    );
    let loaded = package::load(&path).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(loaded, parsed);
    assert_eq!(digest(&path), without);
    // The mission script is part of it.
    std::fs::write(path.join("mission.lua"), "x = 2").unwrap();
    assert_ne!(digest(&path), without);
}

#[test]
fn accepts_what_the_old_parser_tolerates() {
    for (pointer, value) in [
        (
            "/stamps",
            json!([{"id": "s", "asset": "a", "x": 1, "y": 2, "anything": null}]),
        ),
        (
            "/landscape",
            json!({"environment": {"hour": 0, "playing": false, "extra": null}, "water": {"rippleScale": 9}}),
        ),
        (
            "/landscape",
            json!({"environment": {"hour": 24, "playing": false}, "decals": []}),
        ),
        (
            "/landscape",
            json!({"environment": {"hour": 18.5, "playing": true, "dayMinutes": 120}}),
        ),
        ("/initialExploration", json!("hidden")),
        ("/biome", json!("test-match")),
        ("/v", json!(3.0)),
    ] {
        if let Err(errors) = parse(with(pointer, value.clone())) {
            panic!("{pointer} = {value}: {errors}");
        }
    }
}

#[test]
fn rejects_what_the_old_parser_rejects() {
    let start = |player: u32, x: f64| json!({"player": player, "x": x, "z": 100, "setup": "s", "mainFort": "f"});
    let entity = |id: &str, x: f64| json!({"id": id, "definition": "unit.a", "position": {"x": x, "y": 3}, "owner": "none"});
    let cases: Vec<(&str, Value)> = vec![
        ("/v", json!(2)),
        ("/size", json!(300)),
        ("/unknown", json!(1)),
        ("/height", json!([])),
        ("/waterLevel", json!(0)),
        // Whether a biome exists is the content's to say (map_rules); its id is the map's.
        ("/biome", json!("lava pit!")),
        ("/biome", Value::Null),
        ("/name", json!(5)),
        ("/name", Value::Null),
        ("/description", json!("x".repeat(1201))),
        ("/description", Value::Null),
        ("/sandbox", json!("yes")),
        ("/initialExploration", json!("partial")),
        ("/playerStarts", json!([start(1, 40.0), start(1, 80.0)])),
        ("/playerStarts", json!([start(1, 40.25), start(2, 80.0)])),
        ("/playerStarts", json!([start(1, 256.0), start(2, 80.0)])),
        ("/playerStarts", json!([start(0, 40.0), start(2, 80.0)])),
        ("/playerStarts/0/rotation", json!(45)),
        ("/playerStarts/0/extra", json!(1)),
        ("/entities", json!([entity("a", 256.0)])),
        ("/entities", json!([entity("", 3.0)])),
        ("/entities", json!([entity("a", 3.25)])),
        (
            "/camps",
            json!([{"id": "c", "members": [], "home": {"x": 1, "y": 1}, "aggroRange": 4, "leash": 8, "aggression": "players"}]),
        ),
        (
            "/camps",
            json!([{"id": "c", "members": ["m"], "home": {"x": 1.5, "y": 1}, "aggroRange": 4, "leash": 8, "aggression": "players"}]),
        ),
        (
            "/camps",
            json!([{"id": "c", "members": ["m"], "home": {"x": 1, "y": 1}, "aggroRange": 65, "leash": 8, "aggression": "players"}]),
        ),
        (
            "/camps",
            json!([{"id": "c", "members": ["m"], "home": {"x": 1, "y": 1}, "aggroRange": 4, "leash": 8, "aggression": "players", "lootPool": "loot.a", "fixedDrops": ["item.a"]}]),
        ),
        (
            "/stamps",
            json!([{"id": "s", "asset": "a", "x": 1, "y": 2, "pitch": 2}]),
        ),
        (
            "/stamps",
            json!([{"id": "s", "asset": "a", "x": 1, "y": 2, "heightScale": 5}]),
        ),
        (
            "/stamps",
            json!([{"id": "s", "asset": "a", "x": 1, "y": 2, "elevation": 33}]),
        ),
        (
            "/stamps",
            json!([{"id": "s", "asset": "a", "x": 1, "y": 2, "yaw": null}]),
        ),
        (
            "/stamps",
            json!([{"id": "s", "asset": "a", "x": 1, "y": 2, "variant": "blue"}]),
        ),
        (
            "/stamps",
            json!([{"id": "s", "asset": "a", "x": 1, "y": 2, "walk": {"level": 0}}]),
        ),
        (
            "/stamps",
            json!([{"id": "s", "asset": "a", "x": 1, "y": 2, "walk": {"level": 1, "mesh": {"positions": [[0,0,0],[1,0,0],[0,0,1]], "indices": [0, 1, 3]}}}]),
        ),
        (
            "/stamps",
            json!([{"id": "s", "asset": "a", "x": 1, "y": 2, "sourceTransform": {"height": 0, "quaternion": [0, 0, 0, 2]}}]),
        ),
        ("/stamps", json!([{"asset": "a", "x": 1, "y": 2}])),
        ("/stamps", json!({})),
        (
            "/landscape",
            json!({"environment": {"hour": 25, "playing": false}}),
        ),
        (
            "/landscape",
            json!({"environment": {"hour": 1, "playing": false}, "strokes": []}),
        ),
        (
            "/landscape",
            json!({"environment": {"hour": 1, "playing": false, "weather": null}}),
        ),
        ("/landscape", json!({"water": {}})),
        ("/landscape", Value::Null),
        (
            "/landscape",
            json!({"environment": {"hour": 1, "playing": true, "dayMinutes": 0}}),
        ),
        (
            "/landscape",
            json!({"environment": {"hour": 1, "playing": false}, "decals": [{"id": "d", "kind": "pebbles", "x": 0, "z": 0, "size": 40, "rotation": 0, "opacity": 1}]}),
        ),
        ("/mission", Value::Null),
        ("/authoring/terrain/size", json!(512)),
        ("/authoring/terrain/version", json!(2)),
        ("/authoring/terrain/heights", json!("AAAA")),
        (
            "/authoring/terrain/waterProfiles",
            json!(["water.a", "water.a"]),
        ),
        (
            "/authoring/terrain/paint",
            json!([{"material": "", "weights": ""}]),
        ),
        (
            "/authoring/terrain/textureGrid",
            json!({"cellSize": 0.5, "origin": [0, 0]}),
        ),
        ("/authoring/layers", json!([])),
        (
            "/authoring/objects/1",
            json!({"id": "rock.1", "asset": "asset.models.rock", "x": 1, "z": 1}),
        ),
        ("/authoring/objects/0/scale", json!(0)),
        ("/authoring/objects/0/id", json!("_rock")),
        ("/authoring/objects/0/x", json!(5000)),
        ("/authoring/objects/0/pitch", json!(2.0)),
        ("/authoring/objects/0/tint", json!("red")),
        (
            "/authoring/objects/0/effects",
            json!([{"effect": "effect.flame", "y": 100}]),
        ),
    ];
    for (pointer, value) in cases {
        let mut document = map();
        if pointer.starts_with("/authoring/objects/1") {
            document["authoring"]["objects"]
                .as_array_mut()
                .expect("objects")
                .push(value.clone());
        } else {
            set(&mut document, pointer, value.clone());
        }
        assert!(parse(document).is_err(), "accepted {pointer} = {value}");
    }
}

#[test]
fn thirty_two_players_and_no_more() {
    // 32 starts in 4 rows of 8 (D218); a 33rd, or a player 33, is refused.
    let start = |n: u32| {
        let (column, row) = (f64::from((n - 1) % 8), f64::from((n - 1) / 8));
        json!({"player": n, "x": 20.5 + 28.0 * column, "z": 20.5 + 60.0 * row,
            "setup": "s", "mainFort": "f"})
    };
    let starts =
        |players: Vec<u32>| with("/playerStarts", players.into_iter().map(start).collect());
    let parsed = parse(starts((1..=32).collect())).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(parsed.player_starts.len(), 32);
    assert!(rejected(starts((1..=33).collect())).contains("playerStarts"));
    assert!(rejected(starts(vec![1, 2, 33])).contains("playerStarts[2].player"));
    // Owners and mission players name players up to 32.
    let unit = |owner: &str| {
        with(
            "/entities",
            json!([{"id": "u", "definition": "unit.a", "position": {"x": 3, "y": 3}, "owner": owner}]),
        )
    };
    let owned = parse(unit("player.32")).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        owned.entities[0].owner,
        canopy_content::placement::Owner::Player(31)
    );
    for owner in ["player.33", "player.032"] {
        assert!(parse(unit(owner)).is_err(), "accepted {owner}");
    }
    let mission = |player: u8| {
        let mut document = with("/mission", json!({"script": "x = 1", "regions": []}));
        set(
            &mut document,
            "/mission/players",
            json!([{"player": player, "team": "enemy", "color": "pear"}]),
        );
        document
    };
    parse(mission(32)).unwrap_or_else(|e| panic!("{e}"));
    assert!(rejected(mission(33)).contains("must be 2 to 32"));
}

#[test]
fn mission_rules() {
    let mission = || json!({"script": "x = 1", "regions": []});
    let one_start = json!([{"player": 1, "x": 40.5, "z": 40.5, "setup": "s", "mainFort": "f"}]);
    let mut base = with("/mission", mission());
    set(&mut base, "/playerStarts", one_start);
    parse(base.clone()).unwrap_or_else(|e| panic!("{e}"));
    let player = |n: u8| json!({"player": n, "team": "enemy"});
    let wave = |changes: Value| {
        let mut line = json!({"after": 120, "every": 90, "units": [{"unit": "unit.a", "count": 2}],
            "grow": {"every": 3, "unit": "unit.a", "count": 1}, "hero": true,
            "from": "trained", "target": "base"});
        for (key, value) in changes.as_object().expect("object") {
            line[key] = value.clone();
        }
        json!({"player": 2, "team": "enemy", "ai": {"behaviour": "waves", "waves": [line]}})
    };
    let skirmish = |changes: Value| {
        let mut limits = json!({"style": "rush", "armyCap": 12, "pace": 2, "income": 0.5});
        for (key, value) in changes.as_object().expect("object") {
            limits[key] = value.clone();
        }
        json!({"player": 3, "team": "ally", "vision": false, "ai": {"behaviour": "skirmish", "skirmish": limits}})
    };
    // The documented shapes read and round-trip.
    let mut players = base.clone();
    set(
        &mut players,
        "/mission/players",
        json!([
            wave(json!({})),
            wave(json!({"from": {"region": "edge"}, "target": {"region": "gate"}, "until": 600})),
            skirmish(json!({})),
            {"player": 4, "race": "test", "team": "ally", "color": "#8a7a99", "ai": {"behaviour": "base", "dormant": true, "rebuild": false}},
        ])
        .as_array()
        .map(|list| {
            let mut list = list.clone();
            list[1]["player"] = json!(5);
            Value::Array(list)
        })
        .unwrap(),
    );
    let parsed = parse(players.clone()).unwrap_or_else(|e| panic!("{e}"));
    let read = &parsed.mission.as_ref().unwrap().players;
    assert_eq!(read.len(), 4);
    assert_eq!(
        read[1].ai.waves[0].from,
        canopy_content::map::WaveSource::Region("edge".into())
    );
    assert!(!read[2].shares_vision());
    // A player's own colour: `#rrggbb` or a player colour's name.
    use canopy_content::map::PlayerColor;
    assert_eq!(read[3].color(), Some(PlayerColor::Rgb([0x8a, 0x7a, 0x99])));
    assert_eq!(PlayerColor::parse("purple"), Some(PlayerColor::Palette(5)));
    let text = serde_json::to_string(read).unwrap();
    let back: Vec<canopy_content::map::MissionPlayer> = serde_json::from_str(&text).unwrap();
    assert_eq!(&back, read);
    // A map of its own (D198): no script, players on lobby teams, waves down a path, its
    // victory as a skirmish's.
    let mut own = base.clone();
    set(&mut own, "/mission/script", json!(""));
    set(&mut own, "/mission/victory", json!("skirmish"));
    set(
        &mut own,
        "/mission/players",
        json!([
            {"player": 7, "team": 1, "ai": {"behaviour": "waves", "waves": [{"after": 30, "units": [{"unit": "unit.a", "count": 2}],
                "from": {"region": "edge"}, "path": ["edge", "gate"], "target": "base"}]}},
            {"player": 8, "team": 2},
        ]),
    );
    let parsed = parse(own.clone()).unwrap_or_else(|e| panic!("{e}"));
    let read = &parsed.mission.as_ref().unwrap().players;
    assert_eq!(read[0].team.lobby(), Some(0));
    assert_eq!(read[0].ai.waves[0].path, ["edge", "gate"]);
    for players in [
        json!([{"player": 7, "team": 5}]),
        json!([{"player": 7, "team": 1}, {"player": 8, "team": "enemy"}]),
    ] {
        let mut document = own.clone();
        set(&mut document, "/mission/players", players.clone());
        assert!(parse(document).is_err(), "accepted {players}");
    }
    for (pointer, value) in [
        // Campaign fields moved to campaign.json (D85).
        ("/mission/campaign", json!("c")),
        ("/mission/order", json!(1)),
        ("/mission/race", json!("ants")),
        ("/mission/nextMission", json!("next")),
        ("/mission/company", json!(["a"])),
        ("/mission/heroLevelCap", json!(3)),
        (
            "/mission/regions",
            json!([{"id": "1a", "x": 1, "y": 1, "radius": 1}]),
        ),
        (
            "/mission/regions",
            json!([{"id": "a", "x": 1, "y": 1, "radius": 0}]),
        ),
        (
            "/mission/regions",
            json!([{"id": "a", "x": 1, "y": 1, "radius": 1}, {"id": "a", "x": 2, "y": 2, "radius": 1}]),
        ),
        (
            "/mission/objectives",
            json!([{"id": "o", "title": "", "description": "d"}]),
        ),
        ("/mission/presentation", json!({"chapter": "One"})),
        ("/mission/extra", json!(1)),
        ("/mission/players", json!([player(1)])),
        ("/mission/players", json!([player(2), player(2)])),
        (
            "/mission/players",
            json!([{"player": 2, "team": "enemy", "vision": true}]),
        ),
        ("/mission/players", json!([{"player": 2, "team": "foe"}])),
        (
            "/mission/players",
            json!([{"player": 2, "team": "enemy", "color": "chartreuse"}]),
        ),
        (
            "/mission/players",
            json!([{"player": 2, "team": "enemy", "color": "#8a7a9"}]),
        ),
        (
            "/mission/players",
            json!([{"player": 2, "team": "enemy", "ai": {"behaviour": "rush"}}]),
        ),
        ("/mission/players", json!([wave(json!({"every": 0}))])),
        ("/mission/players", json!([wave(json!({"after": -1}))])),
        ("/mission/players", json!([wave(json!({"units": []}))])),
        (
            "/mission/players",
            json!([wave(json!({"units": [{"unit": "unit.a", "count": 0}]}))]),
        ),
        (
            "/mission/players",
            json!([wave(
                json!({"grow": {"every": 0, "unit": "unit.a", "count": 1}})
            )]),
        ),
        ("/mission/players", json!([wave(json!({"from": "edge"}))])),
        ("/mission/players", json!([wave(json!({"target": "home"}))])),
        (
            "/mission/players",
            json!([skirmish(json!({"style": "turtle"}))]),
        ),
        ("/mission/players", json!([skirmish(json!({"pace": 0.5}))])),
        ("/mission/players", json!([skirmish(json!({"income": 5}))])),
        ("/sandbox", json!(true)),
    ] {
        let mut document = base.clone();
        set(&mut document, pointer, value.clone());
        assert!(parse(document).is_err(), "accepted {pointer} = {value}");
    }
}

#[test]
fn sandbox_rules() {
    let mut document = with("/sandbox", json!(true));
    set(
        &mut document,
        "/playerStarts",
        json!([{"player": 1, "x": 40.5, "z": 40.5, "setup": "s", "mainFort": "f"}]),
    );
    assert!(
        parse(document.clone())
            .unwrap_or_else(|e| panic!("{e}"))
            .sandbox
    );
    set(&mut document, "/playerStarts/0/player", json!(2));
    assert!(rejected(document).contains("testbed uses player 1"));
    assert!(rejected(with("/sandbox", json!(true))).contains("playerStarts"));
}

#[test]
fn errors_name_the_offending_field() {
    assert!(rejected(with("/size", json!(300))).contains("size"));
    assert!(
        rejected(with("/authoring/terrain/heights", json!("AAAA")))
            .contains("authoring.terrain.heights")
    );
    assert!(
        rejected(with(
            "/stamps",
            json!([{"id": "s", "asset": "a", "x": 1, "y": 2, "pitch": 2}])
        ))
        .contains("stamps[0]")
    );
    assert!(parse(json!([])).is_err());
    assert!(UtcMap::parse(b"{", "broken.utcmap").is_err());
}
