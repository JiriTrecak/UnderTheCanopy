//! Cooking test-owned data folders end to end.

#![allow(linker_messages)]

mod fixture;

use canopy_assets::{AlphaMode, GroundContact, Motion, Pack, Primitive, TextureFormat};
use canopy_cook::{Options, PACK_FILE, cook, diag::Severity};
use fixture::{BUILDING, CREATURE, ICON, SOUND, SPARK};
use std::path::Path;

fn options(data: &Path, out: &Path) -> Options {
    Options {
        data: data.to_owned(),
        out: out.to_owned(),
        force: false,
        allow_lfs_pointers: false,
        release: false,
        effect_budget: None,
    }
}

fn apply(m: &[f32; 12], p: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|r| {
        m[r * 4] * p[0] + m[r * 4 + 1] * p[1] + m[r * 4 + 2] * p[2] + m[r * 4 + 3]
    })
}

fn close(a: [f32; 3], b: [f32; 3]) -> bool {
    a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-3)
}

#[test]
fn folds_transforms_and_keeps_team_masks_lossless() {
    let data = fixture::data_folder("static", |_| {});
    let report = cook(&options(&data, &data.join("out"))).unwrap();
    assert_eq!(report.errors(), 0, "{:?}", report.diagnostics);
    let pack = Pack::load(&data.join("out").join(PACK_FILE)).unwrap();

    let model = pack.model(BUILDING).unwrap();
    let m = &model.meta;
    assert_eq!(m.ground, GroundContact::Terrain);
    // The node scale doubles the quad (y −1..1); the soil offset lifts it onto y = 0.
    assert!((m.ground_offset - 1.0).abs() < 1e-6);
    assert!(m.rest_bounds.min[1].abs() < 1e-4, "{:?}", m.rest_bounds);
    assert!(
        (m.rest_bounds.max[1] - 2.8).abs() < 1e-3,
        "{:?}",
        m.rest_bounds
    );
    // Forward −Z turns the model half way: the quad's +x corner is now at −x.
    let positions: Vec<[f32; 3]> = model
        .vertices()
        .iter()
        .map(|v| model.position(v.position))
        .collect();
    assert!(
        positions.iter().any(|p| close(*p, [-1.0, 0.0, 0.0])),
        "{positions:?}"
    );
    assert_eq!(m.sections.len(), 2);
    assert_eq!(m.vertex_count, 7);

    let team = &m.materials[m.sections[0].material as usize];
    assert_eq!(team.name, "Team");
    let colour = team.team_color.as_ref().expect("team colour");
    assert_eq!(colour.source_max, 0.5);
    assert_eq!(team.alpha, AlphaMode::Opaque);
    let base = pack
        .texture(team.textures.base_color.as_deref().unwrap())
        .unwrap();
    assert_eq!(base.meta.format, TextureFormat::Bc7RgbaUnormSrgb);
    let mask = pack
        .texture(team.textures.team_mask.as_deref().unwrap())
        .unwrap();
    assert_eq!(mask.meta.format, TextureFormat::R8Unorm);
    let expected: Vec<u8> = (0..8)
        .flat_map(|y| (0..8).map(move |x| fixture::team_alpha(x, y)))
        .collect();
    assert_eq!(mask.level(0), expected.as_slice());
    assert_eq!(mask.meta.mips.len(), 4);

    let leaf = &m.materials[m.sections[1].material as usize];
    assert_eq!(leaf.alpha, AlphaMode::Mask);
    assert!(leaf.foliage && leaf.double_sided);
    assert_eq!(m.depth.masked, vec![1]);
    assert_eq!(m.depth.index_count, 6);
    assert_eq!(m.depth.vertex_count, 4);
    // The fallback path decodes BC7 to RGBA8.
    assert_eq!(base.decode_level(0).len(), 8 * 8 * 4);

    let scenery = pack.scenery().unwrap();
    let hut = &scenery.prototypes[0];
    assert_eq!(
        (hut.id.as_str(), hut.model.as_str()),
        ("scenery.fixture-hut", BUILDING)
    );
    assert_eq!(hut.blockers.len(), 1);
    assert_eq!(hut.light.as_ref().unwrap().color, [1.0; 3]);

    let icon = pack.texture(ICON).unwrap();
    assert_eq!((icon.meta.width, icon.meta.mips.len()), (16, 5));
    let sound = pack.sound(SOUND).unwrap();
    assert_eq!(sound.samples(), &[0, 1000, -1000, 32767, -32768]);
    std::fs::remove_dir_all(&data).ok();
}

#[test]
fn bakes_skinning_clips_states_and_sockets() {
    let data = fixture::data_folder("skinned", |_| {});
    cook(&options(&data, &data.join("out"))).unwrap();
    let pack = Pack::load(&data.join("out").join(PACK_FILE)).unwrap();
    let model = pack.model(CREATURE).unwrap();
    let m = &model.meta;
    let joints = m.skeleton.as_ref().unwrap().joints.len();
    assert_eq!(joints, 2);
    let clip = &m.clips[0];
    assert_eq!((clip.name.as_str(), clip.frame_count), ("bend", 31));
    let state = model.state("attack").unwrap();
    assert!(!state.looping);
    assert_eq!(state.events[0].name, "hit");
    assert!((state.events[0].time - 0.5).abs() < 1e-6);

    // The arm's tip (0, 2, 0) swings to (−1, 1, 0) in the last frame.
    let skin = model.skin().unwrap();
    let last = &model.clip_matrices(0)[(clip.frame_count as usize - 1) * joints..];
    let tip = model
        .vertices()
        .iter()
        .zip(skin)
        .map(|(v, s)| (model.position(v.position), s))
        .find(|(p, _)| close(*p, [0.0, 2.0, 0.0]))
        .expect("tip vertex");
    assert_eq!(tip.1.weights, [255, 0, 0, 0]);
    let posed = apply(&last[tip.1.joints[0] as usize], tip.0);
    assert!(close(posed, [-1.0, 1.0, 0.0]), "{posed:?}");
    // Frame 0 is the rest pose.
    let first = &model.clip_matrices(0)[..joints];
    assert!(close(
        apply(&first[tip.1.joints[0] as usize], tip.0),
        [0.0, 2.0, 0.0]
    ));

    // The socket follows the arm.
    assert_eq!(m.sockets.len(), 1);
    assert_eq!(m.sockets[0].name, "tip");
    let socket = model.clip_sockets(0)[clip.frame_count as usize - 1];
    assert!(close([socket[3], socket[7], socket[11]], [-1.0, 1.0, 0.0]));
    // Culling bounds hold every frame.
    assert!(m.bounds.min[0] <= -1.0 + 1e-3);
    std::fs::remove_dir_all(&data).ok();
}

/// A kit: one texture asset and geometry-only pieces that bind its images; one piece
/// carries hand-made levels of detail switched by deviation, another by screen size.
#[test]
fn kits_share_one_texture_set_and_cook_hand_made_levels() {
    let data = fixture::data_folder("kit", |_| {});
    let write = |path: &str, bytes: &[u8]| {
        let file = data.join("base/assets").join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, bytes).unwrap();
    };
    let json = |value: serde_json::Value| serde_json::to_vec_pretty(&value).unwrap();
    write(
        "kit/albedo.png",
        &fixture::png(8, 8, |x, y| [(x * 30) as u8, (y * 30) as u8, 70, 255]),
    );
    write(
        "kit/normal.png",
        &fixture::png(4, 4, |_, _| [128, 128, 255, 255]),
    );
    write(
        "kit/asset.json",
        &json(
            serde_json::json!({"id": "asset.kit", "name": "Kit", "kind": "texture",
            "resources": [{"role": "albedo", "index": 1, "format": "png"},
                          {"role": "normal", "index": 1, "format": "png"}]}),
        ),
    );
    let bind =
        serde_json::json!([{"asset": "asset.kit", "baseColor": "albedo", "normal": "normal"}]);
    let piece = |id: &str, lods: serde_json::Value| {
        serde_json::json!({"id": id, "name": id, "kind": "prop",
            "resources": [{"role": "geometry", "index": 1, "format": "glb"},
                          {"role": "geometry", "index": 2, "format": "glb"},
                          {"role": "geometry", "index": 3, "format": "glb"}],
            "textures": bind, "lods": lods})
    };
    for (folder, id, lods) in [
        (
            "rail-a",
            "asset.rail-a",
            serde_json::json!([{"geometry": 2}, {"geometry": 3}]),
        ),
        (
            "rail-b",
            "asset.rail-b",
            serde_json::json!([{"geometry": 2, "screenSize": 0.4}, {"geometry": 3, "screenSize": 0.1}]),
        ),
    ] {
        write(&format!("{folder}/asset.json"), &json(piece(id, lods)));
        write(
            &format!("{folder}/geometry.glb"),
            &fixture::sheet(16, 0.04, "Rail"),
        );
        write(
            &format!("{folder}/geometry_2.glb"),
            &fixture::sheet(16, 0.01, "Rail"),
        );
        write(
            &format!("{folder}/geometry_3.glb"),
            &fixture::sheet(1, 0.0, "Rail"),
        );
    }
    let report = cook(&options(&data, &data.join("out"))).unwrap();
    assert_eq!(report.errors(), 0, "{:?}", report.diagnostics);
    let pack = Pack::load(&data.join("out").join(PACK_FILE)).unwrap();

    // Levels cook into their model, not as models of their own.
    assert!(pack.entry("asset.rail-a/geometry_2.glb").is_none());
    let a = pack.model("asset.rail-a/geometry.glb").unwrap();
    let m = &a.meta;
    let full = 16 * 16 * 2;
    assert_eq!(m.sections.len(), 1);
    assert_eq!(m.sections[0].index_count / 3, full);
    assert_eq!(m.vertex_count, 17 * 17 * 2 + 2 * 2);
    let triangles: Vec<u32> = m.lods.iter().map(|l| l.sections[0][1] / 3).collect();
    assert_eq!(triangles, [full, 2]);
    // Measured deviations: the gentler ripple strays by the difference of the ripples, the
    // flat quad by the full ripple.
    assert!(m.lods.iter().all(|l| l.screen_size.is_none()));
    assert!((m.lods[0].error - 0.03).abs() < 0.005, "{:?}", m.lods);
    assert!((m.lods[1].error - 0.04).abs() < 0.005, "{:?}", m.lods);
    // Every level's indices stay inside the section's vertices (the full mesh's, then
    // each level's).
    let indices = a.indices();
    let section = m.sections[0];
    for lod in &m.lods {
        let [first, count] = lod.sections[0];
        for i in first..first + count {
            assert!(indices.get(i as usize) < section.vertex_count);
        }
    }
    let b = pack.model("asset.rail-b/geometry.glb").unwrap();
    let sizes: Vec<Option<f32>> = b.meta.lods.iter().map(|l| l.screen_size).collect();
    assert_eq!(sizes, [Some(0.4), Some(0.1)]);

    // Both pieces bind the kit's images: one stored blob each, shared with the kit's own
    // entry.
    let bound = |model: &canopy_assets::Model, normal: bool| {
        let t = &model.meta.materials[0].textures;
        let name = if normal { &t.normal } else { &t.base_color };
        pack.blob_id(name.as_deref().expect("bound")).unwrap()
    };
    assert_eq!(bound(&a, false), bound(&b, false));
    assert_eq!(bound(&a, true), bound(&b, true));
    assert_eq!(
        bound(&a, false),
        pack.blob_id("asset.kit/albedo.png").unwrap()
    );
    assert_ne!(bound(&a, false), bound(&a, true));
    std::fs::remove_dir_all(&data).ok();
}

#[test]
fn recooks_only_what_changed_and_is_deterministic() {
    let data = fixture::data_folder("incremental", |_| {});
    let out = data.join("out");
    let first = cook(&options(&data, &out)).unwrap();
    assert_eq!(first.cooked, first.jobs);
    let bytes = std::fs::read(out.join(PACK_FILE)).unwrap();

    let again = cook(&options(&data, &out)).unwrap();
    assert!(again.up_to_date);
    assert_eq!(again.cooked, 0);

    // A fresh cook elsewhere writes the same bytes.
    cook(&options(&data, &data.join("elsewhere"))).unwrap();
    assert_eq!(
        std::fs::read(data.join("elsewhere").join(PACK_FILE)).unwrap(),
        bytes
    );

    // Changing one image cooks one job.
    std::fs::write(
        data.join(fixture::source(ICON)),
        fixture::png(16, 16, |_, _| [1, 2, 3, 255]),
    )
    .unwrap();
    let changed = cook(&options(&data, &out)).unwrap();
    assert_eq!(changed.cooked, 1);
    assert_ne!(std::fs::read(out.join(PACK_FILE)).unwrap(), bytes);
    std::fs::remove_dir_all(&data).ok();
}

#[test]
fn lfs_pointers_fail_unless_allowed() {
    let data = fixture::data_folder("lfs", |_| {});
    std::fs::write(
        data.join(fixture::source(ICON)),
        "version https://git-lfs.github.com/spec/v1\noid sha256:00\nsize 1\n",
    )
    .unwrap();
    let error = cook(&options(&data, &data.join("out"))).unwrap_err();
    assert!(error.to_string().contains("git lfs pull"), "{error}");
    let report = cook(&Options {
        allow_lfs_pointers: true,
        release: false,
        ..options(&data, &data.join("out"))
    })
    .unwrap();
    assert!(report.diagnostics.iter().any(|d| d.message.contains("LFS")));
    let pack = Pack::load(&data.join("out").join(PACK_FILE)).unwrap();
    assert!(pack.entry(ICON).is_none());
    assert!(pack.entry(BUILDING).is_some());
    std::fs::remove_dir_all(&data).ok();
}

#[test]
fn asset_material_overrides_set_blending_pulse_and_scroll() {
    let data = fixture::data_folder("overrides", |models| {
        models[0]["capabilities"]["materials"] = serde_json::json!([{
            "material": "Leaf",
            "blend": "additive",
            "doubleSided": false,
            "emissivePulse": {"period": 2.0, "min": 0.2, "max": 1.5, "curve": [0.0, 1.0, 0.5]},
            "uvScroll": [0.0, -0.25],
        }]);
    });
    let report = cook(&options(&data, &data.join("out"))).unwrap();
    assert_eq!(report.errors(), 0, "{:?}", report.diagnostics);
    let pack = Pack::load(&data.join("out").join(PACK_FILE)).unwrap();
    let model = pack.model(BUILDING).unwrap();
    let m = &model.meta;
    let leaf = m.materials.iter().find(|m| m.name == "Leaf").unwrap();
    assert_eq!(leaf.alpha, AlphaMode::Additive);
    // Foliage stays double-sided whatever the override says.
    assert!(leaf.double_sided);
    let pulse = leaf.pulse.as_ref().unwrap();
    assert_eq!((pulse.period, pulse.min, pulse.max), (2.0, 0.2, 1.5));
    assert_eq!(pulse.curve, vec![0.0, 1.0, 0.5]);
    assert!(!pulse.sync);
    assert_eq!(leaf.uv_scroll, [0.0, -0.25]);
    // A blended material casts no shadow, alpha-tested or not.
    assert!(m.depth.masked.is_empty());
    let team = m.materials.iter().find(|m| m.name == "Team").unwrap();
    assert_eq!((team.alpha, team.pulse.as_ref()), (AlphaMode::Opaque, None));
    std::fs::remove_dir_all(&data).ok();

    let data = fixture::data_folder("override-missing", |models| {
        models[0]["capabilities"]["materials"] =
            serde_json::json!([{"material": "Nothing", "blend": "modulate"}]);
    });
    let report = cook(&options(&data, &data.join("out"))).unwrap();
    assert!(
        report
            .diagnostics
            .iter()
            .any(|d| d.severity == Severity::Error && d.message.contains("no drawn material")),
        "{:?}",
        report.diagnostics
    );
    std::fs::remove_dir_all(&data).ok();
}

#[test]
fn reports_problems_in_the_art() {
    let data = fixture::data_folder("problems", |models| {
        let caps = &mut models[1]["capabilities"];
        caps["sockets"][0]["node"] = "socket_missing".into();
        caps["animations"][0]["clip"] = "missing".into();
        models[0]["capabilities"]["teamColor"]["slots"] = serde_json::json!(["Nothing"]);
    });
    let report = cook(&options(&data, &data.join("out"))).unwrap();
    let has = |severity: Severity, text: &str| {
        report
            .diagnostics
            .iter()
            .any(|d| d.severity == severity && d.message.contains(text))
    };
    assert!(has(Severity::Warning, "missing node"));
    assert!(has(Severity::Warning, "missing clip"));
    assert!(has(Severity::Error, "no material can take it"));
    assert!(!data.join("out").join(PACK_FILE).exists());
    std::fs::remove_dir_all(&data).ok();
}

#[test]
fn effects_become_runtime_primitives_bound_to_pack_entries() {
    let data = fixture::data_folder("effects", |_| {});
    // Every v1 shape the converter classifies, timed in authored ticks and coloured in sRGB.
    let layer = |id: &str, shape: &str| {
        serde_json::json!({
            "id": id, "shape": shape, "colour": "#ff8000", "accent": "#ffffff",
            "durationTicks": 20, "count": 3, "size": 1.5, "height": 2.0, "startTick": 4,
        })
    };
    let missing = serde_json::json!({"asset": "asset.fixture.absent", "role": "image", "index": 1});
    let mut ground = layer("ground", "billboard");
    ground["texture"] = missing.clone();
    ground["orientation"] = serde_json::json!("ground");
    let mut emitter = layer("emitter", "particles");
    emitter["emitter"] = serde_json::json!({
        "mode": "continuous", "lifetimeTicks": 30, "rate": 5, "speed": 2,
        "speedVariation": 0.5, "direction": {"x": 0, "y": 2, "z": 0}, "coneDegrees": 90,
        "gravity": -1, "drag": 2, "spawnRadius": 0.5, "startSize": 0.2, "endSize": 0,
        "spin": 1, "fadeIn": 0.1, "fadeOut": 0.5
    });
    let mut rain = layer("rain", "rain");
    rain["fallSpeed"] = serde_json::json!(2.0);
    rain["fallAngleDegrees"] = serde_json::json!(45.0);
    rain["texture"] = missing;
    let mut off = layer("off", "ring");
    off["enabled"] = serde_json::json!(false);
    let spark = serde_json::json!({
        "id": "effect.fixture.shapes", "name": "Shapes", "durationTicks": 40, "loop": true,
        "layers": [layer("ring", "ring"), layer("burst", "burst"), ground, emitter, rain, off],
    });
    std::fs::write(
        data.join("base/effects/shapes.json"),
        serde_json::to_vec_pretty(&spark).unwrap(),
    )
    .unwrap();

    let report = cook(&options(&data, &data.join("out"))).unwrap();
    assert_eq!(report.errors(), 0, "{:?}", report.diagnostics);
    let pack = Pack::load(&data.join("out").join(PACK_FILE)).unwrap();
    let table = pack.effects().unwrap();
    let effect = &table.effects[table.find("effect.fixture.sigil").unwrap()];
    assert!((effect.duration - 1.0).abs() < 1e-6);
    let sigil = &effect.layers[0];
    assert_eq!(sigil.primitive, Primitive::Particle);
    assert_eq!(sigil.texture.as_deref(), Some(SPARK));
    // The image it samples is cooked.
    assert!(pack.texture(SPARK).is_ok());
    let hut = effect.layers[1].model.as_ref().unwrap();
    assert_eq!(hut.model, BUILDING);
    assert!((hut.rotation[1] - std::f32::consts::FRAC_PI_2).abs() < 1e-6);

    let shapes = &table.effects[table.find("effect.fixture.shapes").unwrap()];
    assert!(shapes.looping);
    // Disabled layers are left out.
    let kinds: Vec<_> = shapes
        .layers
        .iter()
        .map(|l| (l.id.as_str(), l.primitive, l.motion))
        .collect();
    assert_eq!(kinds.len(), 5);
    assert_eq!(kinds[0].1, Primitive::Decal);
    assert_eq!(kinds[0].2, Motion::Ring);
    // Untextured bursts are soft spheres.
    assert_eq!(kinds[1].1, Primitive::Particle);
    assert_eq!(kinds[2].1, Primitive::Decal);
    assert_eq!(kinds[4].2, Motion::Rain);
    // Ticks become seconds, sRGB colours linear, degrees radians, directions unit.
    let ring = &shapes.layers[0];
    assert!((ring.start - 0.1).abs() < 1e-6 && (ring.duration - 0.5).abs() < 1e-6);
    assert_eq!((ring.color[0], ring.color[2]), (1.0, 0.0));
    assert!(ring.color[1] > 0.0 && ring.color[1] < 128.0 / 255.0);
    let emitter = shapes.layers[3].emitter.as_ref().unwrap();
    assert!(!emitter.burst && (emitter.lifetime - 0.75).abs() < 1e-6);
    assert_eq!(emitter.direction, [0.0, 1.0, 0.0]);
    assert!((emitter.cone - std::f32::consts::FRAC_PI_2).abs() < 1e-6);
    let fall = shapes.layers[4].rain.as_ref().unwrap();
    assert!((fall.back[0] - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-5);
    // A missing image is drawn untextured and reported.
    assert!(shapes.layers[2].texture.is_none());
    let reported = report
        .diagnostics
        .iter()
        .filter(|d| d.message.contains("asset.fixture.absent"))
        .count();
    assert_eq!(reported, 2, "{:?}", report.diagnostics);
    std::fs::remove_dir_all(&data).ok();
}

#[test]
fn a_release_withholds_the_art_only_trimmed_steps_name() {
    let base = std::env::temp_dir().join(format!("canopy-cook-withheld-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let write = |path: &str, value: serde_json::Value| {
        let file = base.join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, value.to_string()).unwrap();
    };
    for id in ["asset.shared", "asset.later", "asset.scripted"] {
        write(
            &format!("assets/{id}/asset.json"),
            serde_json::json!({"id": id, "kind": "interface"}),
        );
    }
    let root = "campaigns/held.utcc";
    write(
        &format!("{root}/package.json"),
        serde_json::json!({"format": 1, "id": "held", "kind": "campaign", "name": "Held", "version": "1.0.0"}),
    );
    write(
        &format!("{root}/campaign.json"),
        serde_json::json!({"race": "red", "steps": [
            {"kind": "chapter", "id": "one", "title": "One", "art": "asset.shared"},
            {"kind": "earlyAccess", "id": "line"},
            {"kind": "chapter", "id": "two", "title": "Two", "art": "asset.shared"},
            {"kind": "story", "id": "tale", "title": "Tale",
             "pages": [{"art": "asset.later", "text": "Later."}, {"art": "asset.scripted", "text": "."}]},
            {"kind": "mission", "id": "far", "map": "far", "title": "Far"}
        ]}),
    );
    write(
        &format!("{root}/missions/far.utcm/package.json"),
        serde_json::json!({"format": 1, "id": "far", "kind": "map", "name": "Far", "version": "1.0.0"}),
    );
    std::fs::create_dir_all(base.join("maps/skirmish/near.utcm")).unwrap();
    std::fs::write(
        base.join("maps/skirmish/near.utcm/mission.lua"),
        "show(\"asset.scripted\")",
    )
    .unwrap();

    let out = base.with_extension("out");
    let withheld = canopy_cook::stage_documents(&base, &out).unwrap();
    // Named only past the line: left out, its staged asset too. Named by a kept step or a
    // shipped script: kept.
    assert_eq!(withheld.assets.iter().collect::<Vec<_>>(), ["asset.later"]);
    assert!(!out.join("assets/asset.later/asset.json").exists());
    assert!(out.join("assets/asset.shared/asset.json").exists());
    assert!(withheld.holds("asset.later/image.webp"));
    assert!(!withheld.holds("asset.shared/image.webp"));
    assert!(withheld.holds("maps/far/preview.webp"));
    assert!(!withheld.holds("maps/near/preview.webp"));
    std::fs::remove_dir_all(&base).ok();
    std::fs::remove_dir_all(&out).ok();
}
