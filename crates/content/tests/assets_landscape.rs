//! The landscape catalogue: water profiles, ground textures, placeable models and the rules
//! tying them to the asset folders.

use canopy_content::{
    Error,
    assets::{
        landscape::{self, LandscapeAsset},
        package::{AssetDefinition, SceneryDefinition},
    },
    game::{Definition, RenderAsset},
};
use serde_json::{Value, json};

fn with(mut base: Value, fields: Value) -> Value {
    for (key, value) in fields.as_object().unwrap() {
        base[key] = value.clone();
    }
    base
}

fn asset(id: &str, kind: &str, fields: Value) -> Value {
    with(
        json!({"id": id, "name": id, "kind": kind, "scale": 1.0, "clearance": 0.0}),
        fields,
    )
}

fn ground_texture() -> Value {
    let image = |index: u32| json!({"role": "albedo", "index": index});
    json!({
        "tileWorldSize": 8.0, "projection": {"type": "cliff", "verticalWorldSize": 4.0,
            "startSlope": 0.5, "fullSlope": 1.0},
        "reflectance": 1.0, "shading": "painted", "sourceIds": ["Ldrt"],
        "albedo": image(1), "normal": {"role": "normal", "index": 1},
        "occlusion": {"role": "occlusion", "index": 1}, "roughness": {"role": "roughness", "index": 1},
        "metalness": {"role": "metalness", "index": 1}, "thumbnail": {"role": "image", "index": 1},
        "runtime": {"albedoRoughness": {"role": "data", "index": 1},
            "normalOpacity": {"role": "data", "index": 2}, "occlusionMetalness": {"role": "data", "index": 3}},
        "atlas": {"columns": 1, "rows": 1, "fullTiles": [0], "corners": [null, 0, null, null,
            null, null, null, null, null, null, null, null, null, null, null, 0]},
    })
}

/// Records: models with scenery, a ground texture and a water profile.
fn catalogue() -> Vec<Value> {
    let model = |id: &str| asset(id, "foliage", json!({"scenery": format!("{id}-prop")}));
    let mut assets: Vec<Value> = ["rock", "reed", "tree", "flower"].map(model).into();
    assets[2]["harvesting"] =
        json!({"definition": "resource.test.tree", "asset": "asset.test.tree"});
    assets.push(asset(
        "ground.test",
        "terrain-material",
        json!({
            "terrain": ground_texture(),
            "terrainImages": {"albedo": "ground.test/albedo.png"},
        }),
    ));
    assets.push(asset(
        "water.test",
        "water-profile",
        json!({"water": {"unreal": {
        "absorption": [0.6, 0.18, 0.28], "scattering": [0.03, 0.04, 0.035], "anisotropy": 0.1,
        "refractionNear": 1.1, "refractionFar": 1.02, "refractionDistance": 50.0,
        "roughness": 0.02, "fresnelRoughness": 0.1, "specular": 0.255,
        "ripples": "asset.test.ripples/normal.png", "rippleNear": 4.0, "rippleFar": 25.0,
        "rippleFarStart": 50.0, "rippleFarLength": 100.0, "rippleStrength": 0.25,
        "distantStrength": [0.25, 0.3], "distantPower": 9.0, "rippleSpeed": 0.6, "bend": 0.2}}}),
    ));
    assets
}

/// What the asset folders hold for `catalogue`: an asset with an albedo image per entry, the
/// scenery its models name, and the tree's render asset.
struct Folders {
    assets: Vec<AssetDefinition>,
    scenery: Vec<SceneryDefinition>,
    render: Vec<RenderAsset>,
}

fn folders(catalogue: &[Value]) -> Folders {
    let mut out = Folders {
        assets: Vec::new(),
        scenery: Vec::new(),
        render: Vec::new(),
    };
    for entry in catalogue {
        let id = entry["id"].as_str().unwrap();
        out.assets.push(
            serde_json::from_value(json!({"id": id, "name": id, "kind": "data",
                "resources": [{"role": "albedo", "index": 1, "format": "png"}]}))
            .unwrap(),
        );
        if let Some(scenery) = entry.get("scenery") {
            out.scenery.push(
                serde_json::from_value(json!({"id": scenery, "name": id, "category": "foliage",
                    "type": "prop", "model": id}))
                .unwrap(),
            );
        }
        if id == "tree" {
            out.render.push(
                serde_json::from_value(json!({"id": "asset.test.tree", "file": "tree/albedo.png"}))
                    .unwrap(),
            );
        }
    }
    out
}

fn resource() -> Vec<Definition> {
    vec![
        serde_json::from_value(json!({"id": "resource.test.tree", "kind": "resource",
            "name": "Tree", "description": "", "model": "asset.test.tree",
            "icon": "asset.test.icon", "behaviors": {}}))
        .unwrap(),
    ]
}

fn validate(catalogue: &[Value], folders: &Folders) -> Vec<Error> {
    let catalogue: Vec<LandscapeAsset> =
        serde_json::from_value(Value::from(catalogue.to_vec())).unwrap();
    let mut errors = Vec::new();
    landscape::validate(
        &catalogue,
        &folders.assets,
        &folders.scenery,
        &folders.render,
        &resource(),
        &mut errors,
    );
    errors
}

#[test]
fn a_consistent_catalogue_passes() {
    let assets = catalogue();
    let errors = validate(&assets, &folders(&assets));
    assert_eq!(errors, vec![]);
}

#[test]
fn references_must_resolve() {
    let assets = catalogue();
    let published = folders(&assets);
    let broken = |index: usize, fields: Value| {
        let mut assets = assets.clone();
        assets[index] = with(assets[index].clone(), fields);
        let errors = validate(&assets, &published);
        assert_eq!(errors.len(), 1, "{errors:?}");
        errors[0].message.clone()
    };
    assert!(
        broken(
            2,
            json!({"harvesting": {"definition": "unit.test.tree", "asset": "asset.test.tree"}})
        )
        .contains("resource definition")
    );
    assert!(
        broken(
            2,
            json!({"harvesting": {"definition": "resource.test.tree", "asset": ""}})
        )
        .contains("render asset")
    );
    assert!(
        broken(4, json!({"terrainImages": {"albedo": "x/albedo.png"}}))
            .contains("not a runtime file")
    );
    assert!(broken(0, json!({"scenery": "elsewhere"})).contains("unknown scenery"));
}
