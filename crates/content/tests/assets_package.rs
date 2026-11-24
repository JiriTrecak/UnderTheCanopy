//! Asset folders, scenery and landscape files of packages, and the registries built from
//! them (docs/packages.md). Test-owned ids only.

use canopy_content::{
    assets::{Files, package::index},
    package::Package,
};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// Writes a package `id` of `kind` with `files` (path, JSON or raw bytes) under `root`.
fn package(root: &Path, id: &str, kind: &str, files: &[(&str, Value)]) -> Package {
    let dir = root.join(id);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("package.json"),
        json!({"format": 1, "id": id, "kind": kind, "name": id, "version": "1.0.0"}).to_string(),
    )
    .unwrap();
    for (path, value) in files {
        let file = dir.join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        let bytes = match value {
            Value::String(text) => text.clone().into_bytes(),
            other => other.to_string().into_bytes(),
        };
        std::fs::write(file, bytes).unwrap();
    }
    Package::open(&dir).unwrap()
}

fn root(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("canopy-assets-{name}-{}", std::process::id()))
}

/// A water profile whose ripples are `ripples`.
fn water(ripples: &str) -> Value {
    json!({"id": "water.clear", "name": "Clear", "water": {"unreal": {
        "absorption": [0.6, 0.18, 0.28], "scattering": [0.03, 0.04, 0.035], "anisotropy": 0.1,
        "refractionNear": 1.1, "refractionFar": 1.02, "refractionDistance": 50.0,
        "roughness": 0.02, "fresnelRoughness": 0.1, "specular": 0.255, "ripples": ripples,
        "rippleNear": 4.0, "rippleFar": 25.0, "rippleFarStart": 50.0, "rippleFarLength": 100.0,
        "rippleStrength": 0.25, "distantStrength": [0.25, 0.3], "distantPower": 9.0,
        "rippleSpeed": 0.6, "bend": 0.2}}})
}

fn pine() -> Value {
    json!({"id": "asset.pine", "name": "Pine", "kind": "tree",
        "resources": [{"role": "geometry", "index": 1, "format": "glb"},
                      {"role": "source", "index": 1, "format": "blend"}],
        "transform": {"scale": 1, "pivot": [0, 0, 0], "up": "Y", "forward": "+Z"},
        "capabilities": {"vegetationClearance": 1.5},
        "display": {"scale": 2, "healthHeight": 3}})
}

#[test]
fn asset_folders_build_the_registries() {
    let root = root("build");
    let base = package(
        &root,
        "base",
        "base",
        &[
            ("assets/forest/pine/asset.json", pine()),
            ("assets/forest/pine/geometry.glb", json!("glb")),
            ("assets/forest/pine/source.blend", json!("blend")),
            (
                "scenery/pine.json",
                json!({"id": "scenery.pine", "name": "Pine", "category": "foliage",
                "type": "prop", "model": "asset.pine", "harvesting": {"definition": "resource.tree"}}),
            ),
            (
                "landscape/water/clear.json",
                water("asset.pine/geometry.glb"),
            ),
        ],
    );
    let mut errors = Vec::new();
    let built = index(&[base], Files::Check, &mut errors);
    assert!(errors.is_empty(), "{errors:?}");
    // Runtime files are named by asset id; working sources are not cooked.
    let asset = &built.assets[0];
    let runtime: Vec<String> = asset.runtime_files().map(|f| asset.entry(f)).collect();
    assert_eq!(runtime, ["asset.pine/geometry.glb"]);
    assert!(built.sources["asset.pine/geometry.glb"].ends_with("assets/forest/pine/geometry.glb"));
    assert!(!built.sources.contains_key("asset.pine/source.blend"));
    let ids: Vec<&str> = built.render.iter().map(|r| r.id.as_str()).collect();
    assert_eq!(ids, ["asset.pine", "scenery.pine"]);
    assert_eq!(built.render[0].scale, Some(2.0));
    assert_eq!(
        built.render[1].scenery_asset.as_deref(),
        Some("scenery.pine")
    );
    assert_eq!(built.models[0].geometry, ["asset.pine/geometry.glb"]);
    assert_eq!(built.models[0].scenery[0].as_str(), "scenery.pine");
    let entry = |id: &str| {
        built
            .catalogue
            .iter()
            .find(|c| c.id.as_str() == id)
            .unwrap()
    };
    assert_eq!(
        entry("scenery.pine").harvesting.as_ref().unwrap().asset,
        "scenery.pine"
    );
    assert_eq!(entry("asset.pine").clearance, 1.5);
    assert!(entry("water.clear").water.is_some());
    // A water's ripples are a runtime file of an asset.
    let broken = package(
        &root.join("broken"),
        "base",
        "base",
        &[
            ("assets/forest/pine/asset.json", pine()),
            ("assets/forest/pine/geometry.glb", json!("glb")),
            ("assets/forest/pine/source.blend", json!("blend")),
            ("landscape/water/clear.json", water("asset.pine/normal.png")),
        ],
    );
    let mut errors = Vec::new();
    index(&[broken], Files::Check, &mut errors);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert_eq!(errors[0].location, "water.unreal.ripples");
}

#[test]
fn missing_files_and_unknown_fields_are_reported() {
    let root = root("problems");
    let mut wrong = pine();
    wrong["id"] = json!("asset.odd");
    wrong["colour"] = json!("green");
    let base = package(
        &root,
        "base",
        "base",
        &[
            ("assets/pine/asset.json", pine()),
            ("assets/odd/asset.json", wrong),
            (
                "scenery/rock.json",
                json!({"id": "scenery.rock", "name": "Rock", "category": "landmark",
                "type": "prop", "model": "asset.nothing"}),
            ),
        ],
    );
    let mut errors = Vec::new();
    index(std::slice::from_ref(&base), Files::Check, &mut errors);
    let text: Vec<String> = errors.iter().map(ToString::to_string).collect();
    let has = |part: &str| text.iter().any(|t| t.contains(part));
    assert!(
        has("base/assets/pine/asset.json · resources: missing geometry.glb"),
        "{text:#?}"
    );
    assert!(
        has("base/assets/odd/asset.json · colour: unknown field"),
        "{text:#?}"
    );
    assert!(
        has("base/scenery/rock.json · model: asset.nothing is not a model asset"),
        "{text:#?}"
    );
    // A packaged game has no asset files beside the pack.
    let mut errors = Vec::new();
    index(&[base], Files::Skip, &mut errors);
    assert!(!errors.iter().any(|e| e.message.starts_with("missing")));
}

/// A kit: geometry-only pieces bind a texture asset's images and carry hand-made levels
/// of detail; what they name is checked.
#[test]
fn kit_pieces_bind_texture_assets_and_list_their_levels() {
    let root = root("kit");
    let geometry = |index: u32| json!({"role": "geometry", "index": index, "format": "glb"});
    let piece = |id: &str, textures: Value, lods: Value| {
        json!({"id": id, "name": id, "kind": "prop",
            "resources": [geometry(1), geometry(2), geometry(3)],
            "textures": textures, "lods": lods})
    };
    let kit = json!({"id": "asset.kit", "name": "Kit", "kind": "texture",
        "resources": [{"role": "albedo", "index": 1, "format": "png"},
                      {"role": "albedo", "index": 2, "format": "png"}]});
    let files = |folder: &str, asset: Value| {
        vec![
            (format!("assets/{folder}/asset.json"), asset),
            (format!("assets/{folder}/geometry.glb"), json!("glb")),
            (format!("assets/{folder}/geometry_2.glb"), json!("glb")),
            (format!("assets/{folder}/geometry_3.glb"), json!("glb")),
        ]
    };
    let mut all = vec![
        ("assets/kit/asset.json".to_string(), kit),
        ("assets/kit/albedo.png".to_string(), json!("png")),
        ("assets/kit/albedo_2.png".to_string(), json!("png")),
    ];
    all.extend(files(
        "good",
        piece(
            "asset.good",
            json!([{"asset": "asset.kit", "baseColor": "albedo"},
                   {"asset": "asset.kit", "material": "Trim", "baseColor": "albedo_2"}]),
            json!([{"geometry": 2, "screenSize": 0.3}, {"geometry": 3, "screenSize": 0.1}]),
        ),
    ));
    all.extend(files(
        "bad",
        piece(
            "asset.bad",
            json!([{"asset": "asset.good", "baseColor": "albedo"},
                   {"asset": "asset.kit", "baseColor": "albedo_9"}]),
            json!([{"geometry": 1}, {"geometry": 3, "screenSize": 0.1}]),
        ),
    ));
    let listed: Vec<(&str, Value)> = all.iter().map(|(p, v)| (p.as_str(), v.clone())).collect();
    let base = package(&root, "base", "base", &listed);
    let mut errors = Vec::new();
    let built = index(&[base], Files::Check, &mut errors);
    let text: Vec<String> = errors.iter().map(ToString::to_string).collect();
    let has = |part: &str| text.iter().any(|t| t.contains(part));
    assert!(has("asset.good is not a texture asset"), "{text:#?}");
    assert!(has("every material is bound twice"), "{text:#?}");
    assert!(has("asset.kit has no image albedo_9"), "{text:#?}");
    assert!(
        has("geometry 1 is not a further glb geometry file"),
        "{text:#?}"
    );
    assert!(has("every level sets screenSize or none does"), "{text:#?}");
    assert!(
        !text.iter().any(|t| t.contains("assets/good/")),
        "{text:#?}"
    );

    let good = built
        .models
        .iter()
        .find(|m| m.id.as_str() == "asset.good")
        .unwrap();
    // Levels are not geometries of their own.
    assert_eq!(good.geometry, ["asset.good/geometry.glb"]);
    let lods: Vec<(&str, Option<f64>)> = good
        .lods
        .iter()
        .map(|l| (l.geometry.as_str(), l.screen_size))
        .collect();
    assert_eq!(
        lods,
        [
            ("asset.good/geometry_2.glb", Some(0.3)),
            ("asset.good/geometry_3.glb", Some(0.1))
        ]
    );
    assert_eq!(good.textures[0].material, None);
    assert_eq!(
        good.textures[0].slots.base_color.as_deref(),
        Some("asset.kit/albedo.png")
    );
    assert_eq!(good.textures[1].material.as_deref(), Some("Trim"));
    assert_eq!(
        good.textures[1].slots.base_color.as_deref(),
        Some("asset.kit/albedo_2.png")
    );
}

#[test]
fn a_later_package_replaces_the_files_it_has() {
    let root = root("layers");
    let base = package(
        &root,
        "base",
        "base",
        &[
            ("assets/pine/asset.json", pine()),
            ("assets/pine/geometry.glb", json!("old")),
            ("assets/pine/source.blend", json!("blend")),
        ],
    );
    let map = package(
        &root,
        "isle",
        "map",
        &[
            (
                "assets/trees/pine/asset.json",
                json!({"id": "asset.pine", "display": {"scale": 3}}),
            ),
            ("assets/trees/pine/geometry.glb", json!("new")),
        ],
    );
    let mut errors = Vec::new();
    let built = index(&[base, map], Files::Check, &mut errors);
    assert!(errors.is_empty(), "{errors:?}");
    assert!(
        built.sources["asset.pine/geometry.glb"].ends_with("isle/assets/trees/pine/geometry.glb")
    );
    assert_eq!(built.render[0].scale, Some(3.0));
}
