//! Benches built in memory (never saved) and shot from the game's and a straight-down
//! view: the combat lab's scenarios, ramps, a biome's edge kit, and the block editor.

use super::*;

/// The combat lab (docs/editor.md): prepared scenarios at their start, mid-run with the
/// debug layers, and the unit held up longest inspected.
pub(super) fn lab(rig: &mut Rig, paths: &Paths) -> Result<()> {
    use canopy_editor::{Editor, Kind};
    let format = CAPTURE_FORMAT.remove_srgb_suffix();
    let mut editor = Editor::headless(&rig.gpu, format, crate::app::editor_setup(paths));
    let settle = |editor: &mut Editor, rig: &mut Rig, n: usize| {
        for _ in 0..n {
            editor.run_headless(rig.size, rig.scale, &rig.gpu);
            std::thread::sleep(Duration::from_millis(25));
        }
    };
    let shoot = |editor: &mut Editor, rig: &mut Rig, name: &str| -> Result<()> {
        let mut encoder = rig
            .gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        editor.paint(&mut encoder, &rig.target.ui_view);
        rig.gpu.queue.submit([encoder.finish()]);
        rig.save(name)
    };
    editor.select(Kind::Lab);
    settle(&mut editor, rig, 20);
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
        settle(&mut editor, rig, 40);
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
        settle(&mut editor, rig, 12);
        shoot(&mut editor, rig, &format!("lab-{id}-{ticks}"))?;
    }
    // A Raider walked by hand through a hundred idle allies.
    let document = "@labs/through-a-hundred.lab.json";
    editor.open_document(document);
    settle(&mut editor, rig, 40);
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
        settle(&mut editor, rig, 10);
        shoot(&mut editor, rig, &format!("lab-through-a-hundred-{ticks}"))?;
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
    use canopy_editor::{Editor, Kind};
    use serde_json::json;
    let format = CAPTURE_FORMAT.remove_srgb_suffix();
    let mut editor = Editor::headless(&rig.gpu, format, crate::app::editor_setup(paths));
    let frame = |editor: &mut Editor, rig: &mut Rig, events: Vec<egui::Event>| {
        editor.run_headless_with(rig.size, rig.scale, &rig.gpu, events);
        std::thread::sleep(Duration::from_millis(20));
    };
    let settle = |editor: &mut Editor, rig: &mut Rig, n: usize| {
        for _ in 0..n {
            editor.run_headless(rig.size, rig.scale, &rig.gpu);
            std::thread::sleep(Duration::from_millis(25));
        }
    };
    let shoot = |editor: &mut Editor, rig: &mut Rig, name: &str| -> Result<()> {
        let mut encoder = rig
            .gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        editor.paint(&mut encoder, &rig.target.ui_view);
        rig.gpu.queue.submit([encoder.finish()]);
        rig.save(name)
    };
    const MAP: &str = "ramp-bench";
    editor.select(Kind::Maps);
    settle(&mut editor, rig, 10);
    let tool = |editor: &mut Editor, name: &str, mut args: serde_json::Value| {
        args["map"] = json!(MAP);
        editor
            .run_tool(name, args)
            .map_err(|e| anyhow::anyhow!("{name}: {e}"))
    };
    editor
        .run_tool(
            "create_map",
            json!({"id": MAP, "name": "Ramp Bench", "size": 256, "folder": "test"}),
        )
        .map_err(|e| anyhow::anyhow!("create_map: {e}"))?;
    editor.open_document(&format!("maps/test/{MAP}.utcm/map.json"));
    settle(&mut editor, rig, 30);
    // The plain at level 1, the plateau at level 3 east of x = 128.
    tool(
        &mut editor,
        "map_blocks",
        json!({"op": "level", "from": [0, 0], "to": [255, 255], "level": 1}),
    )?;
    tool(
        &mut editor,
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
        tool(
            &mut editor,
            "map_ramps",
            json!({"op": "place", "at": [126, z], "width": width, "length": length,
                "cut": cut, "edges": edges}),
        )
        .map_err(|e| anyhow::anyhow!("{case}: {e}"))?;
    }
    settle(&mut editor, rig, 10);
    let game = canopy_render::camera::GAME_PITCH_DEGREES.to_radians();
    let above = 89.0f32.to_radians();
    // From the plain, looking east at the plateau's face (the eye west of the focus).
    let west = -std::f32::consts::FRAC_PI_2;
    let views = |editor: &mut Editor, rig: &mut Rig, case: &str, z: f32| -> Result<()> {
        editor.set_block_view("generated");
        for (name, pitch, distance) in [("game", game, 70.0), ("above", above, 80.0)] {
            editor.set_map_camera([124.0, z], distance, west, pitch);
            settle(editor, rig, 60);
            shoot(editor, rig, &format!("editor-ramp-{case}-{name}"))?;
        }
        Ok(())
    };
    for (case, z, ..) in cases {
        views(&mut editor, rig, case, z)?;
    }
    // The natural one a block wider, through the panel's command.
    let widened = tool(
        &mut editor,
        "map_ramps",
        json!({"op": "change", "index": 3, "width": 4}),
    )?;
    println!("  widened: {}", widened["done"]);
    settle(&mut editor, rig, 10);
    views(&mut editor, rig, "natural-wide", 196.0)?;
    // The four in the blocks.
    editor.set_block_view("blocks");
    editor.set_map_camera([118.0, 118.0], 190.0, west, 0.95);
    settle(&mut editor, rig, 20);
    shoot(&mut editor, rig, "editor-ramp-blocks")?;
    // The Ramp tool's preview over the edge between two ramps, in Split.
    editor.set_block_view("split");
    editor.set_block_tool("ramp");
    editor.set_map_camera([124.0, 66.0], 70.0, west, 0.9);
    settle(&mut editor, rig, 60);
    if let Some(p) = editor.map_screen_point([127.0, 9.0, 66.0]) {
        frame(&mut editor, rig, vec![egui::Event::PointerMoved(p)]);
        settle(&mut editor, rig, 6);
    }
    shoot(&mut editor, rig, "editor-ramp-tool")?;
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
    use canopy_editor::{Editor, Kind};
    use serde_json::json;
    let format = CAPTURE_FORMAT.remove_srgb_suffix();
    let mut editor = Editor::headless(&rig.gpu, format, crate::app::editor_setup(paths));
    let settle = |editor: &mut Editor, rig: &mut Rig, n: usize| {
        for _ in 0..n {
            editor.run_headless(rig.size, rig.scale, &rig.gpu);
            std::thread::sleep(Duration::from_millis(25));
        }
    };
    let shoot = |editor: &mut Editor, rig: &mut Rig, name: &str| -> Result<()> {
        let mut encoder = rig
            .gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        editor.paint(&mut encoder, &rig.target.ui_view);
        rig.gpu.queue.submit([encoder.finish()]);
        rig.save(name)
    };
    let biome = match std::env::var("CANOPY_KIT_BIOME") {
        Ok(biome) => biome,
        Err(_) => (rig.game.data.as_ref())
            .context("game data")?
            .content
            .rules
            .default_biome
            .clone(),
    };
    const MAP: &str = "kit-bench";
    let document = format!("maps/test/{MAP}.utcm/map.json");
    editor.select(Kind::Maps);
    settle(&mut editor, rig, 10);
    let tool = |editor: &mut Editor, name: &str, mut args: serde_json::Value| {
        if args.get("map").is_none() && name != "edit" {
            args["map"] = json!(MAP);
        }
        editor
            .run_tool(name, args)
            .map_err(|e| anyhow::anyhow!("{name}: {e}"))
    };
    editor
        .run_tool(
            "create_map",
            json!({"id": MAP, "name": "Kit Bench", "size": 128, "biome": biome,
                "folder": "test"}),
        )
        .map_err(|e| anyhow::anyhow!("create_map: {e}"))?;
    editor.open_document(&document);
    settle(&mut editor, rig, 30);
    tool(
        &mut editor,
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
    tool(
        &mut editor,
        "edit",
        json!({"label": "Rocks", "commands": [{"op": "set",
            "document": format!("maps/test/{MAP}.utcm/scenery.json"),
            "pointer": "/objects", "value": objects}]}),
    )?;
    settle(&mut editor, rig, 10);
    // The plain at level 1; the plateau (level 2): a run 16…96 along z = 56 and an arm
    // reaching south to z = 80 at its west end; deep water east of it.
    let blocks = |editor: &mut Editor, args: serde_json::Value| tool(editor, "map_blocks", args);
    blocks(
        &mut editor,
        json!({"op": "level", "from": [0, 0], "to": [127, 127], "level": 1}),
    )?;
    blocks(
        &mut editor,
        json!({"op": "level", "from": [16, 16], "to": [95.9, 55.9], "level": 2}),
    )?;
    blocks(
        &mut editor,
        json!({"op": "level", "from": [16, 56], "to": [39.9, 79.9], "level": 2}),
    )?;
    blocks(
        &mut editor,
        json!({"op": "paint", "from": [96, 8], "to": [119.9, 71.9], "kind": "deep"}),
    )?;
    tool(
        &mut editor,
        "map_ramps",
        json!({"op": "place", "at": [76, 57], "width": 3, "length": 4, "cut": 0,
            "edges": "straight"}),
    )?;
    settle(&mut editor, rig, 10);
    let placed = tool(
        &mut editor,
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
            settle(&mut editor, rig, 60);
            shoot(&mut editor, rig, &format!("{biome}-kit-{name}-{pose}"))?;
        }
    }
    Ok(())
}

pub(super) fn blocks(rig: &mut Rig, paths: &Paths) -> Result<()> {
    use canopy_editor::{Editor, Kind};
    let format = CAPTURE_FORMAT.remove_srgb_suffix();
    let mut editor = Editor::headless(&rig.gpu, format, crate::app::editor_setup(paths));
    let ui_scale = rig.scale;
    let frame = |editor: &mut Editor, rig: &mut Rig, events: Vec<egui::Event>| {
        editor.run_headless_with(rig.size, rig.scale, &rig.gpu, events);
        std::thread::sleep(Duration::from_millis(20));
    };
    let settle = |editor: &mut Editor, rig: &mut Rig, n: usize| {
        for _ in 0..n {
            editor.run_headless(rig.size, rig.scale, &rig.gpu);
            std::thread::sleep(Duration::from_millis(25));
        }
    };
    let shoot = |editor: &mut Editor, rig: &mut Rig, name: &str| -> Result<()> {
        let mut encoder = rig
            .gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        editor.paint(&mut encoder, &rig.target.ui_view);
        rig.gpu.queue.submit([encoder.finish()]);
        rig.save(name)
    };
    let point = move |x: f32, y: f32| egui::pos2(x / ui_scale, y / ui_scale);
    let press = |p: egui::Pos2, pressed: bool| egui::Event::PointerButton {
        pos: p,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    let drag = |editor: &mut Editor, rig: &mut Rig, from: (f32, f32), to: (f32, f32)| {
        let a = point(from.0, from.1);
        frame(editor, rig, vec![egui::Event::PointerMoved(a)]);
        frame(editor, rig, vec![press(a, true)]);
        for i in 1..=12 {
            let t = i as f32 / 12.0;
            let p = point(from.0 + (to.0 - from.0) * t, from.1 + (to.1 - from.1) * t);
            frame(editor, rig, vec![egui::Event::PointerMoved(p)]);
        }
        frame(editor, rig, vec![press(point(to.0, to.1), false)]);
        frame(editor, rig, vec![]);
    };
    let click = |editor: &mut Editor, rig: &mut Rig, at: (f32, f32)| {
        let p = point(at.0, at.1);
        frame(editor, rig, vec![egui::Event::PointerMoved(p)]);
        frame(editor, rig, vec![press(p, true)]);
        frame(editor, rig, vec![press(p, false)]);
        frame(editor, rig, vec![]);
    };
    editor.select(Kind::Maps);
    editor.open_document("maps/test/test-match.utcm/map.json");
    settle(&mut editor, rig, 60);
    // Frame time in the block view (the editor draws every frame it is shown).
    let started = Instant::now();
    settle(&mut editor, rig, 30);
    let frame_ms = (started.elapsed().as_secs_f32() * 1000.0 - 30.0 * 25.0) / 30.0;
    tracing::info!(frame_ms, "block view frame");
    shoot(&mut editor, rig, "editor-blocks")?;
    editor.show_problems(true);
    settle(&mut editor, rig, 4);
    shoot(&mut editor, rig, "editor-blocks-problems")?;
    editor.show_problems(false);
    editor.set_block_tool("raise");
    drag(&mut editor, rig, (900.0, 560.0), (1040.0, 640.0));
    editor.set_block_tool("ramp");
    click(&mut editor, rig, (1050.0, 600.0));
    editor.set_block_tool("cut");
    click(&mut editor, rig, (895.0, 555.0));
    settle(&mut editor, rig, 30);
    shoot(&mut editor, rig, "editor-blocks-edited")?;
    editor.undo_all();

    // The blocks, a ramp being dragged, the cell brush, and the world generated from them.
    editor.open_document("maps/test/test-match.utcm/map.json");
    settle(&mut editor, rig, 60);
    editor.set_block_view("blocks");
    settle(&mut editor, rig, 30);
    shoot(&mut editor, rig, "editor-blocks-frost")?;
    editor.set_block_tool("ramp");
    let (a, b) = (point(880.0, 420.0), point(1040.0, 560.0));
    frame(&mut editor, rig, vec![egui::Event::PointerMoved(a)]);
    frame(&mut editor, rig, vec![press(a, true)]);
    for i in 1..=10 {
        let t = i as f32 / 10.0;
        frame(
            &mut editor,
            rig,
            vec![egui::Event::PointerMoved(a + (b - a) * t)],
        );
    }
    shoot(&mut editor, rig, "editor-blocks-ramp-drag")?;
    frame(&mut editor, rig, vec![press(b, false)]);
    settle(&mut editor, rig, 10);
    editor.set_block_tool("cells");
    frame(
        &mut editor,
        rig,
        vec![egui::Event::PointerMoved(point(1300.0, 700.0))],
    );
    settle(&mut editor, rig, 4);
    shoot(&mut editor, rig, "editor-blocks-cells")?;
    // The strip's pickers open: kinds, faces, what Place puts down.
    for (tool, name) in [
        ("paint", "editor-blocks-picker-kinds"),
        ("face", "editor-blocks-picker-faces"),
        ("place", "editor-blocks-picker-place"),
    ] {
        editor.set_block_tool(tool);
        editor.open_block_picker();
        settle(&mut editor, rig, 4);
        shoot(&mut editor, rig, name)?;
        let escape = |pressed| egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        frame(&mut editor, rig, vec![escape(true), escape(false)]);
    }
    // Place shows where it lands: a start's hall footprint on the building lattice.
    editor.set_block_tool("place");
    frame(
        &mut editor,
        rig,
        vec![egui::Event::PointerMoved(point(1180.0, 640.0))],
    );
    settle(&mut editor, rig, 4);
    shoot(&mut editor, rig, "editor-blocks-place-hover")?;
    // A rectangle drawn round several things selects them all.
    editor.set_block_tool("select");
    let (a, b) = (point(800.0, 560.0), point(1060.0, 800.0));
    frame(&mut editor, rig, vec![egui::Event::PointerMoved(a)]);
    frame(&mut editor, rig, vec![press(a, true)]);
    for i in 1..=10 {
        let t = i as f32 / 10.0;
        frame(
            &mut editor,
            rig,
            vec![egui::Event::PointerMoved(a + (b - a) * t)],
        );
    }
    shoot(&mut editor, rig, "editor-blocks-select-drag")?;
    frame(&mut editor, rig, vec![press(b, false)]);
    settle(&mut editor, rig, 6);
    shoot(&mut editor, rig, "editor-blocks-select-many")?;
    // Dragging the selection: it follows the pointer, block by block, red where it
    // may not stand.
    let (a, b) = (point(1050.0, 590.0), point(1250.0, 700.0));
    frame(&mut editor, rig, vec![egui::Event::PointerMoved(a)]);
    frame(&mut editor, rig, vec![press(a, true)]);
    for i in 1..=10 {
        let t = i as f32 / 10.0;
        frame(
            &mut editor,
            rig,
            vec![egui::Event::PointerMoved(a + (b - a) * t)],
        );
    }
    settle(&mut editor, rig, 4);
    shoot(&mut editor, rig, "editor-blocks-move-drag")?;
    frame(
        &mut editor,
        rig,
        vec![egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    frame(&mut editor, rig, vec![press(a, false)]);
    settle(&mut editor, rig, 6);
    editor.undo_all();
    editor.set_block_tool("cells");
    editor.set_block_view("generated");
    let started = Instant::now();
    settle(&mut editor, rig, 1);
    let build_ms = started.elapsed().as_secs_f32() * 1000.0;
    settle(&mut editor, rig, 40);
    tracing::info!(build_ms, "generated view build");
    shoot(&mut editor, rig, "editor-blocks-generated")?;
    // An edit in the generated view, and how long the world takes to follow it.
    editor.set_block_tool("raise");
    let started = Instant::now();
    click(&mut editor, rig, (700.0, 800.0));
    settle(&mut editor, rig, 1);
    tracing::info!(
        edit_ms = started.elapsed().as_secs_f32() * 1000.0,
        "generated view edit"
    );
    settle(&mut editor, rig, 20);
    shoot(&mut editor, rig, "editor-blocks-generated-edited")?;
    editor.undo_all();

    // Frozen Dream with point symmetry: a brush stroke and its mirrored twin.
    editor.open_document("maps/test/test-match.utcm/map.json");
    settle(&mut editor, rig, 60);
    editor.set_block_view("blocks");
    editor.set_block_tool("raise");
    editor.set_block_symmetry("point", true);
    settle(&mut editor, rig, 30);
    let (a, b) = (point(900.0, 500.0), point(1100.0, 640.0));
    frame(&mut editor, rig, vec![egui::Event::PointerMoved(a)]);
    frame(&mut editor, rig, vec![press(a, true)]);
    for i in 1..=10 {
        let t = i as f32 / 10.0;
        frame(
            &mut editor,
            rig,
            vec![egui::Event::PointerMoved(a + (b - a) * t)],
        );
    }
    shoot(&mut editor, rig, "editor-blocks-symmetry")?;
    frame(&mut editor, rig, vec![press(b, false)]);
    settle(&mut editor, rig, 20);
    shoot(&mut editor, rig, "editor-blocks-symmetry-done")?;
    editor.set_block_symmetry("off", false);
    editor.undo_all();
    // A lasso: a loop drawn with Level, the blocks inside it taking the level.
    editor.set_block_tool("level");
    editor.set_block_lasso(true);
    settle(&mut editor, rig, 4);
    let centre = point(1050.0, 640.0);
    frame(
        &mut editor,
        rig,
        vec![egui::Event::PointerMoved(centre + egui::vec2(120.0, 0.0))],
    );
    frame(
        &mut editor,
        rig,
        vec![press(centre + egui::vec2(120.0, 0.0), true)],
    );
    for i in 1..=24 {
        let a = i as f32 / 24.0 * std::f32::consts::TAU;
        let p = centre + egui::vec2(a.cos() * 120.0, a.sin() * 80.0);
        frame(&mut editor, rig, vec![egui::Event::PointerMoved(p)]);
    }
    shoot(&mut editor, rig, "editor-blocks-lasso")?;
    frame(
        &mut editor,
        rig,
        vec![press(centre + egui::vec2(120.0, 0.0), false)],
    );
    settle(&mut editor, rig, 10);
    editor.set_block_lasso(false);
    editor.undo_all();
    editor.set_block_view("generated");
    settle(&mut editor, rig, 40);
    shoot(&mut editor, rig, "editor-blocks-dream-generated")?;
    // Where ground units walk, cell by cell.
    editor.set_block_view("pathing");
    settle(&mut editor, rig, 40);
    shoot(&mut editor, rig, "editor-blocks-dream-pathing")?;
    // The blocks and the generated world side by side, then with the panels hidden.
    editor.set_block_view("split");
    settle(&mut editor, rig, 60);
    shoot(&mut editor, rig, "editor-blocks-dream-split")?;
    // An edit in the blocks: the world follows two seconds after it.
    editor.set_block_tool("raise");
    let (a, b) = (point(560.0, 560.0), point(700.0, 640.0));
    frame(&mut editor, rig, vec![egui::Event::PointerMoved(a)]);
    frame(&mut editor, rig, vec![press(a, true)]);
    frame(&mut editor, rig, vec![egui::Event::PointerMoved(b)]);
    frame(&mut editor, rig, vec![press(b, false)]);
    settle(&mut editor, rig, 10);
    shoot(&mut editor, rig, "editor-blocks-dream-split-edited")?;
    let started = Instant::now();
    while started.elapsed() < Duration::from_millis(2600) {
        settle(&mut editor, rig, 5);
    }
    settle(&mut editor, rig, 10);
    shoot(&mut editor, rig, "editor-blocks-dream-split-followed")?;
    editor.undo_all();
    editor.set_block_tool("level");
    editor.set_map_panels(false, false);
    settle(&mut editor, rig, 40);
    shoot(&mut editor, rig, "editor-blocks-dream-split-wide")?;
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
