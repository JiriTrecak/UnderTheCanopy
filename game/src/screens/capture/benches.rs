//! Benches built in memory (never saved) and shot from the game's and a straight-down
//! view: the combat lab's scenarios, ramps, a biome's edge kit, and the block editor.

use super::*;
use canopy_editor::Kind;

/// The combat lab (docs/editor.md): prepared scenarios at their start, mid-run with the
/// debug layers, and the unit held up longest inspected.
pub(super) fn lab(rig: &mut Rig, paths: &Paths) -> Result<()> {
    let mut editor = EditorRig::new(rig, paths);
    editor.select(Kind::Lab);
    editor.settle(20);
    /// A scenario, the ticks run, the camera's cell, distance and pitch, the layers on.
    type LabShot<'a> = (&'a str, u32, f32, f32, f32, f32, &'a [&'a str]);
    let shots: [LabShot; 12] = [
        ("look-check", 1, 62.0, 63.0, 106.0, 0.977, &[]),
        // Every ant unit in a roster composition: both colours, then blue and red up close.
        ("ant-roster", 1, 96.0, 64.0, 150.0, 0.977, &[]),
        ("ant-roster", 2, 52.0, 62.0, 72.0, 0.977, &[]),
        ("ant-roster", 3, 140.0, 62.0, 72.0, 0.977, &[]),
        (
            "look-check",
            2,
            62.0,
            63.0,
            106.0,
            std::f32::consts::FRAC_PI_2,
            &["bodies"],
        ),
        ("body-sizes", 1, 88.0, 70.0, 150.0, 1.5, &["bodies"]),
        (
            "ring-still",
            160,
            56.0,
            64.0,
            40.0,
            1.45,
            &["routes", "states", "tried"],
        ),
        ("choke-100", 0, 96.0, 64.0, 150.0, 1.15, &[]),
        (
            "choke-100",
            360,
            96.0,
            64.0,
            70.0,
            1.2,
            &["routes", "vectors", "states"],
        ),
        (
            "crossing",
            300,
            96.0,
            96.0,
            90.0,
            1.2,
            &["routes", "vectors", "states", "tried"],
        ),
        (
            "swarm-base",
            900,
            150.0,
            110.0,
            110.0,
            1.1,
            &["routes", "states", "sectors"],
        ),
        (
            "u-trap",
            120,
            64.0,
            64.0,
            80.0,
            1.25,
            &["routes", "vectors", "detours", "states"],
        ),
    ];
    for (id, ticks, x, z, distance, pitch, layers) in shots {
        let document = format!("@labs/{id}.lab.json");
        editor.open_document(&document);
        editor.settle(40);
        for layer in [
            "routes", "vectors", "tried", "states", "detours", "sectors", "orders", "bodies",
        ] {
            editor.lab_layer(&document, layer, ticks == 0 || layers.contains(&layer));
        }
        if ticks > 0 {
            editor.lab_layer(&document, "orders", true);
        }
        editor.lab_run(&document, ticks);
        editor.lab_look_at(&document, x, z, distance, pitch);
        if ticks > 0 {
            editor.lab_inspect_held_up(&document);
        }
        editor.settle(12);
        editor.shoot(&format!("lab-{id}-{ticks}"))?;
    }
    // A Raider walked by hand through a hundred idle allies.
    let document = "@labs/through-a-hundred.lab.json";
    editor.open_document(document);
    editor.settle(40);
    for layer in ["routes", "vectors", "tried", "states", "detours"] {
        editor.lab_layer(document, layer, true);
    }
    editor.lab_layer(document, "sectors", false);
    editor.lab_hand_move(document, "walker", 112.0, 64.0);
    editor.lab_look_at(document, 64.0, 64.0, 75.0, 1.25);
    let mut ran = 0;
    for ticks in [60, 160] {
        editor.lab_run(document, ticks - ran);
        ran = ticks;
        editor.settle(10);
        editor.shoot(&format!("lab-through-a-hundred-{ticks}"))?;
    }
    Ok(())
}

/// Ramps as objects (D160) on a bench built in memory (never saved): a plateau two levels
/// over the plain, its edge with four ramps laid by the editor's own
/// command, each falling west: glued to the face, cut into the plateau, half and half,
/// and a natural one; then the natural one a block wider through the panel's command.
/// Each in the generated world at the game's pitch and from straight above
/// (`editor-ramp-<case>-game`, `-above`), the four in the blocks and the Ramp tool's
/// preview in Split. With `CANOPY_SHOW_BACKING=1` the terrain's backing is magenta, so
/// any sheer ground with no rock before it shows and can be counted.
pub(super) fn slope(rig: &mut Rig, paths: &Paths) -> Result<()> {
    use serde_json::json;
    let mut editor = EditorRig::new(rig, paths);
    const MAP: &str = "ramp-bench";
    editor.select(Kind::Maps);
    editor.settle(10);
    editor.map = Some(MAP.into());
    editor
        .run_tool(
            "create_map",
            json!({"id": MAP, "name": "Ramp Bench", "size": 256, "folder": "test"}),
        )
        .map_err(|e| anyhow::anyhow!("create_map: {e}"))?;
    editor.open_document(&format!("maps/test/{MAP}.utcm/map.json"));
    editor.settle(30);
    // The plain at level 1, the plateau at level 3 east of x = 128.
    editor.tool(
        "map_blocks",
        json!({"op": "level", "from": [0, 0], "to": [255, 255], "level": 1}),
    )?;
    editor.tool(
        "map_blocks",
        json!({"op": "level", "from": [128, 0], "to": [255, 255], "level": 3}),
    )?;
    // The four ramps: case, where along the edge, width, length, cut, edges.
    type Case<'a> = (&'a str, f32, u8, u8, u8, &'a str);
    let cases: [Case; 4] = [
        ("glued", 42.0, 3, 4, 0, "straight"),
        ("cut", 90.0, 3, 4, 4, "straight"),
        ("half", 138.0, 3, 4, 2, "straight"),
        ("natural", 194.0, 3, 4, 2, "natural"),
    ];
    for (case, z, width, length, cut, edges) in cases {
        editor
            .tool(
                "map_ramps",
                json!({"op": "place", "at": [126, z], "width": width, "length": length,
                "cut": cut, "edges": edges}),
            )
            .map_err(|e| anyhow::anyhow!("{case}: {e}"))?;
    }
    editor.settle(10);
    let game = canopy_render::camera::GAME_PITCH_DEGREES.to_radians();
    let above = 89.0f32.to_radians();
    // From the plain, looking east at the plateau's face (the eye west of the focus).
    let west = -std::f32::consts::FRAC_PI_2;
    let views = |editor: &mut EditorRig, case: &str, z: f32| -> Result<()> {
        editor.set_block_view("generated");
        for (name, pitch, distance) in [("game", game, 70.0), ("above", above, 80.0)] {
            editor.set_map_camera([124.0, z], distance, west, pitch);
            editor.settle(60);
            editor.shoot(&format!("editor-ramp-{case}-{name}"))?;
        }
        Ok(())
    };
    for (case, z, ..) in cases {
        views(&mut editor, case, z)?;
    }
    // The natural one a block wider, through the panel's command.
    let widened = editor.tool("map_ramps", json!({"op": "change", "index": 3, "width": 4}))?;
    println!("  widened: {}", widened["done"]);
    editor.settle(10);
    views(&mut editor, "natural-wide", 196.0)?;
    // The four in the blocks.
    editor.set_block_view("blocks");
    editor.set_map_camera([118.0, 118.0], 190.0, west, 0.95);
    editor.settle(20);
    editor.shoot("editor-ramp-blocks")?;
    // The Ramp tool's preview over the edge between two ramps, in Split.
    editor.set_block_view("split");
    editor.set_block_tool("ramp");
    editor.set_map_camera([124.0, 66.0], 70.0, west, 0.9);
    editor.settle(60);
    if let Some(p) = editor.map_screen_point([127.0, 9.0, 66.0]) {
        editor.frame(vec![egui::Event::PointerMoved(p)]);
        editor.settle(6);
    }
    editor.shoot("editor-ramp-tool")?;
    editor.set_block_tool("select");
    editor.set_block_view("blocks");
    Ok(())
}

/// A biome's edge kit and loose rocks (D161, D193) on a bench built in memory (never
/// saved): in the biome `CANOPY_KIT_BIOME` (else the content's default) at noon, a plateau
/// one level over the plain with a long straight run along its south edge, an arm reaching
/// south (its outer corners and the inner corner where it meets the run), a ramp down the
/// run, and its east face standing in deep water; on the plain, every rock of the biome's
/// `scenery/<biome>/rocks` in a row. Each view at the game's pitch and from straight above
/// (`<biome>-kit-<view>-game`, `-above`). With `CANOPY_SHOW_BACKING=1` the terrain's
/// backing is magenta, so any of it that shows can be counted.
pub(super) fn biome_kit(rig: &mut Rig, paths: &Paths) -> Result<()> {
    use serde_json::json;
    let biome = match std::env::var("CANOPY_KIT_BIOME") {
        Ok(biome) => biome,
        Err(_) => (rig.game.data.as_ref())
            .context("game data")?
            .content
            .rules
            .default_biome
            .clone(),
    };
    let mut editor = EditorRig::new(rig, paths);
    const MAP: &str = "kit-bench";
    let document = format!("maps/test/{MAP}.utcm/map.json");
    editor.select(Kind::Maps);
    editor.settle(10);
    editor.map = Some(MAP.into());
    editor
        .run_tool(
            "create_map",
            json!({"id": MAP, "name": "Kit Bench", "size": 128, "biome": biome,
                "folder": "test"}),
        )
        .map_err(|e| anyhow::anyhow!("create_map: {e}"))?;
    editor.open_document(&document);
    editor.settle(30);
    editor.tool(
        "edit",
        json!({"label": "No players; noon", "commands": [
            {"op": "set", "document": document, "pointer": "/playerStarts", "value": []},
            {"op": "set", "document": document, "pointer": "/bases", "value": []},
            {"op": "set", "document": document, "pointer": "/entities", "value": []},
            {"op": "set", "document": document, "pointer": "/camps", "value": []},
            {"op": "set", "document": document, "pointer": "/landscape",
                "value": {"environment": {"hour": 12.0, "playing": false}}}]}),
    )?;
    // Every loose rock in a row on the plain, a few metres apart.
    let rocks = biome_rocks(paths, &biome);
    let objects: Vec<serde_json::Value> = rocks
        .iter()
        .enumerate()
        .map(|(i, rock)| {
            let (row, col) = (i / 11, i % 11);
            json!({"id": format!("rock-{i}"), "asset": rock,
                "x": 12.0 + col as f32 * 5.5, "z": 98.0 + row as f32 * 10.0, "yaw": 0.4 * i as f32,
                "scale": 1.0})
        })
        .collect();
    editor.tool(
        "edit",
        json!({"label": "Rocks", "commands": [{"op": "set",
            "document": format!("maps/test/{MAP}.utcm/scenery.json"),
            "pointer": "/objects", "value": objects}]}),
    )?;
    editor.settle(10);
    // The plain at level 1; the plateau (level 2): a run 16…96 along z = 56 and an arm
    // reaching south to z = 80 at its west end; deep water east of it.
    editor.tool(
        "map_blocks",
        json!({"op": "level", "from": [0, 0], "to": [127, 127], "level": 1}),
    )?;
    editor.tool(
        "map_blocks",
        json!({"op": "level", "from": [16, 16], "to": [95.9, 55.9], "level": 2}),
    )?;
    editor.tool(
        "map_blocks",
        json!({"op": "level", "from": [16, 56], "to": [39.9, 79.9], "level": 2}),
    )?;
    editor.tool(
        "map_blocks",
        json!({"op": "paint", "from": [96, 8], "to": [119.9, 71.9], "kind": "deep"}),
    )?;
    editor.tool(
        "map_ramps",
        json!({"op": "place", "at": [76, 57], "width": 3, "length": 4, "cut": 0,
            "edges": "straight"}),
    )?;
    editor.settle(10);
    let placed = editor.tool(
        "read_document",
        json!({"document": format!("maps/test/{MAP}.utcm/scenery.json")}),
    )?;
    println!(
        "  rocks placed: {}",
        placed["value"]["objects"].as_array().map_or(0, Vec::len)
    );
    editor.set_block_view("generated");
    let game = canopy_render::camera::GAME_PITCH_DEGREES.to_radians();
    let above = 89.0f32.to_radians();
    // name, focus, distance at the game's pitch
    let views: [(&str, [f32; 2], f32); 6] = [
        ("run", [62.0, 58.0], 50.0),
        ("inner-corner", [40.0, 60.0], 40.0),
        ("outer-corners", [28.0, 80.0], 40.0),
        ("ramp", [76.0, 62.0], 40.0),
        ("water-bank", [94.0, 44.0], 45.0),
        ("rocks", [40.0, 102.0], 45.0),
    ];
    for (name, focus, distance) in views {
        for (pose, pitch) in [("game", game), ("above", above)] {
            editor.set_map_camera(focus, distance, 0.0, pitch);
            editor.settle(60);
            editor.shoot(&format!("{biome}-kit-{name}-{pose}"))?;
        }
    }
    Ok(())
}

/// The block editor on the test map Test Match: edits, its tools and pickers, symmetry,
/// a lasso, pathing, the generated world and the split view.
pub(super) fn blocks(rig: &mut Rig, paths: &Paths) -> Result<()> {
    require(paths, &[("maps/test/test-match.utcm", "the map it edits")])?;
    let mut editor = EditorRig::new(rig, paths);
    blocks_edited(&mut editor)?;
    blocks_tools(&mut editor)?;
    blocks_symmetry_and_split(&mut editor)
}

/// The block view with its problems, then a raise, a ramp and a cut.
fn blocks_edited(editor: &mut EditorRig) -> Result<()> {
    editor.select(Kind::Maps);
    editor.open_document("maps/test/test-match.utcm/map.json");
    editor.settle(60);
    // Frame time in the block view (the editor draws every frame it is shown).
    let started = Instant::now();
    editor.settle(30);
    let frame_ms = (started.elapsed().as_secs_f32() * 1000.0 - 30.0 * 25.0) / 30.0;
    tracing::info!(frame_ms, "block view frame");
    editor.shoot("editor-blocks")?;
    editor.show_problems(true);
    editor.settle(4);
    editor.shoot("editor-blocks-problems")?;
    editor.show_problems(false);
    editor.set_block_tool("raise");
    editor.drag((900.0, 560.0), (1040.0, 640.0));
    editor.set_block_tool("ramp");
    editor.click((1050.0, 600.0));
    editor.set_block_tool("cut");
    editor.click((895.0, 555.0));
    editor.settle(30);
    editor.shoot("editor-blocks-edited")?;
    editor.undo_all();
    Ok(())
}

/// The blocks with a ramp being dragged, the cell brush, the strip's pickers, Place,
/// a selection dragged, and the world generated from the blocks and edited.
fn blocks_tools(editor: &mut EditorRig) -> Result<()> {
    // The blocks, a ramp being dragged, the cell brush, and the world generated from them.
    editor.open_document("maps/test/test-match.utcm/map.json");
    editor.settle(60);
    editor.set_block_view("blocks");
    editor.settle(30);
    editor.shoot("editor-blocks-frost")?;
    editor.set_block_tool("ramp");
    let (a, b) = (editor.point(880.0, 420.0), editor.point(1040.0, 560.0));
    editor.hold_drag(a, b, 10);
    editor.shoot("editor-blocks-ramp-drag")?;
    editor.frame(vec![press(b, false)]);
    editor.settle(10);
    editor.set_block_tool("cells");
    editor.frame(vec![egui::Event::PointerMoved(editor.point(1300.0, 700.0))]);
    editor.settle(4);
    editor.shoot("editor-blocks-cells")?;
    // The strip's pickers open: kinds, faces, what Place puts down.
    for (tool, name) in [
        ("paint", "editor-blocks-picker-kinds"),
        ("face", "editor-blocks-picker-faces"),
        ("place", "editor-blocks-picker-place"),
    ] {
        editor.set_block_tool(tool);
        editor.open_block_picker();
        editor.settle(4);
        editor.shoot(name)?;
        editor.escape();
    }
    // Place shows where it lands: a start's hall footprint on the building lattice.
    editor.set_block_tool("place");
    editor.frame(vec![egui::Event::PointerMoved(editor.point(1180.0, 640.0))]);
    editor.settle(4);
    editor.shoot("editor-blocks-place-hover")?;
    // A rectangle drawn round several things selects them all.
    editor.set_block_tool("select");
    let (a, b) = (editor.point(800.0, 560.0), editor.point(1060.0, 800.0));
    editor.hold_drag(a, b, 10);
    editor.shoot("editor-blocks-select-drag")?;
    editor.frame(vec![press(b, false)]);
    editor.settle(6);
    editor.shoot("editor-blocks-select-many")?;
    // Dragging the selection: it follows the pointer, block by block, red where it
    // may not stand.
    let (a, b) = (editor.point(1050.0, 590.0), editor.point(1250.0, 700.0));
    editor.hold_drag(a, b, 10);
    editor.settle(4);
    editor.shoot("editor-blocks-move-drag")?;
    editor.frame(vec![key(egui::Key::Escape, true)]);
    editor.frame(vec![press(a, false)]);
    editor.settle(6);
    editor.undo_all();
    editor.set_block_tool("cells");
    editor.set_block_view("generated");
    let started = Instant::now();
    editor.settle(1);
    let build_ms = started.elapsed().as_secs_f32() * 1000.0;
    editor.settle(40);
    tracing::info!(build_ms, "generated view build");
    editor.shoot("editor-blocks-generated")?;
    // An edit in the generated view, and how long the world takes to follow it.
    editor.set_block_tool("raise");
    let started = Instant::now();
    editor.click((700.0, 800.0));
    editor.settle(1);
    tracing::info!(
        edit_ms = started.elapsed().as_secs_f32() * 1000.0,
        "generated view edit"
    );
    editor.settle(20);
    editor.shoot("editor-blocks-generated-edited")?;
    editor.undo_all();
    Ok(())
}

/// Point symmetry, a lasso, pathing, and the blocks beside the generated world.
fn blocks_symmetry_and_split(editor: &mut EditorRig) -> Result<()> {
    // Frozen Dream with point symmetry: a brush stroke and its mirrored twin.
    editor.open_document("maps/test/test-match.utcm/map.json");
    editor.settle(60);
    editor.set_block_view("blocks");
    editor.set_block_tool("raise");
    editor.set_block_symmetry("point", true);
    editor.settle(30);
    let (a, b) = (editor.point(900.0, 500.0), editor.point(1100.0, 640.0));
    editor.hold_drag(a, b, 10);
    editor.shoot("editor-blocks-symmetry")?;
    editor.frame(vec![press(b, false)]);
    editor.settle(20);
    editor.shoot("editor-blocks-symmetry-done")?;
    editor.set_block_symmetry("off", false);
    editor.undo_all();
    // A lasso: a loop drawn with Level, the blocks inside it taking the level.
    editor.set_block_tool("level");
    editor.set_block_lasso(true);
    editor.settle(4);
    let centre = editor.point(1050.0, 640.0);
    editor.frame(vec![egui::Event::PointerMoved(
        centre + egui::vec2(120.0, 0.0),
    )]);
    editor.frame(vec![press(centre + egui::vec2(120.0, 0.0), true)]);
    for i in 1..=24 {
        let a = i as f32 / 24.0 * std::f32::consts::TAU;
        let p = centre + egui::vec2(a.cos() * 120.0, a.sin() * 80.0);
        editor.frame(vec![egui::Event::PointerMoved(p)]);
    }
    editor.shoot("editor-blocks-lasso")?;
    editor.frame(vec![press(centre + egui::vec2(120.0, 0.0), false)]);
    editor.settle(10);
    editor.set_block_lasso(false);
    editor.undo_all();
    editor.set_block_view("generated");
    editor.settle(40);
    editor.shoot("editor-blocks-dream-generated")?;
    // Where ground units walk, cell by cell.
    editor.set_block_view("pathing");
    editor.settle(40);
    editor.shoot("editor-blocks-dream-pathing")?;
    // The blocks and the generated world side by side, then with the panels hidden.
    editor.set_block_view("split");
    editor.settle(60);
    editor.shoot("editor-blocks-dream-split")?;
    // An edit in the blocks: the world follows two seconds after it.
    editor.set_block_tool("raise");
    let (a, b) = (editor.point(560.0, 560.0), editor.point(700.0, 640.0));
    editor.frame(vec![egui::Event::PointerMoved(a)]);
    editor.frame(vec![press(a, true)]);
    editor.frame(vec![egui::Event::PointerMoved(b)]);
    editor.frame(vec![press(b, false)]);
    editor.settle(10);
    editor.shoot("editor-blocks-dream-split-edited")?;
    let started = Instant::now();
    while started.elapsed() < Duration::from_millis(2600) {
        editor.settle(5);
    }
    editor.settle(10);
    editor.shoot("editor-blocks-dream-split-followed")?;
    editor.undo_all();
    editor.set_block_tool("level");
    editor.set_map_panels(false, false);
    editor.settle(40);
    editor.shoot("editor-blocks-dream-split-wide")?;
    editor.set_map_panels(false, true);
    editor.set_block_view("blocks");
    Ok(())
}

/// The scenery ids of a biome's loose rocks: the base package's `scenery/<biome>/rocks`.
fn biome_rocks(paths: &Paths, biome: &str) -> Vec<String> {
    let dir = paths.base().join("scenery").join(biome).join("rocks");
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .filter_map(|e| Some(e.ok()?.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .collect();
    files.sort();
    files
        .iter()
        .filter_map(|f| {
            let text = std::fs::read_to_string(f).ok()?;
            let json: serde_json::Value = serde_json::from_str(&text).ok()?;
            Some(json["id"].as_str()?.to_string())
        })
        .collect()
}
