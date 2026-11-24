//! The model index.

use canopy_content::{
    Error,
    assets::{
        models::{self, PublishedModel},
        package::AssetIndex,
    },
};
use serde_json::{Value, json};

fn model() -> Value {
    json!({
        "id": "model.test",
        "transform": {"scale": 1.0, "pivot": [0.0, 0.5, 0.0], "up": "Y", "forward": "-Z"},
        "capabilities": {
            "dimensions": {"radius": 0.5, "height": 1.0, "formationSpacing": 1.2},
            "teamColor": {"mode": "mask", "slots": ["Body"], "mask": {"role": "team_mask", "index": 1}},
            "animations": [{"semantic": "walk", "clip": "Walk", "loop": true, "nominalSpeed": 1.5,
                "events": [{"name": "step", "time": 0.25}]}],
            "sockets": [{"name": "hand", "node": "Hand.R", "offset": [0.0, 0.1, 0.0]}],
            "blocker": {"shape": "box", "size": [1.0, 2.0], "offset": [0.0, 0.0]},
            "groundContact": {"mode": "terrain", "ambientRadius": 2.0},
            "canopy": true,
            "harvesting": {"replacement": "model.stump"},
        },
        "groundContact": "terrain",
        "canopy": true,
        "geometry": ["model.test/geometry.glb"],
        "scenery": ["test-prop"],
    })
}

/// The model's index: its asset and its scenery.
fn index(model: PublishedModel) -> AssetIndex {
    AssetIndex {
        assets: vec![
            serde_json::from_value(json!({"id": "model.test", "name": "Test", "kind": "prop",
                "resources": [{"role": "geometry", "index": 1, "format": "glb"}]}))
            .unwrap(),
        ],
        scenery: vec![
            serde_json::from_value(
                json!({"id": "test-prop", "name": "Test", "category": "other",
                "type": "prop", "model": "model.test"}),
            )
            .unwrap(),
        ],
        models: vec![model],
        ..AssetIndex::default()
    }
}

fn check(raw: Value) -> Vec<Error> {
    let model: PublishedModel = serde_json::from_value(raw).unwrap();
    let mut errors = Vec::new();
    models::validate(&index(model), &mut errors);
    errors
}

#[test]
fn models_round_trip_and_resolve() {
    let parsed: PublishedModel = serde_json::from_value(model()).unwrap();
    assert!(
        parsed
            .capabilities
            .as_ref()
            .unwrap()
            .animations
            .as_ref()
            .unwrap()[0]
            .looping
    );
    assert_eq!(serde_json::to_value(&parsed).unwrap(), model());
    assert_eq!(check(model()), vec![]);
}

#[test]
fn models_are_strict() {
    let parse = |raw: Value| serde_json::from_value::<PublishedModel>(raw).is_err();
    let mut flag = model();
    flag["canopy"] = json!(false);
    assert!(parse(flag), "canopy is the literal true");
    let mut events = model();
    events["capabilities"]["animations"][0]
        .as_object_mut()
        .unwrap()
        .remove("events");
    assert!(parse(events), "zod defaults are written out");
    let mut extra = model();
    extra["capabilities"]["lod"] = json!(2);
    assert!(parse(extra));
}

#[test]
fn model_index_matches_the_asset_folders() {
    let mut copy = model();
    copy["groundContact"] = json!("pivot");
    assert!(check(copy)[0].message.contains("groundContact"));
    let mut stray = model();
    stray["geometry"] = json!(["model.test/other.glb"]);
    stray["scenery"] = json!(["other-prop"]);
    assert_eq!(check(stray).len(), 2);
    let mut unpublished = model();
    unpublished["id"] = json!("model.other");
    assert_eq!(check(unpublished)[0].location, "model.other");
}
