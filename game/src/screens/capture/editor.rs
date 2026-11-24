//! The editor captured in its workbenches: the shell, the map editor's Layout mode,
//! atmospheres, effect graphs and campaigns.

use super::*;

/// The map editor's Layout mode (D191) on maps of the data's base package: each map whole
/// (`layout-<map>`), near its middle (`-near`) and with its readouts (`-readouts`).
/// `CANOPY_LAYOUT_MAPS` names the maps (`<group>/<id>`, comma-separated; Test Match when
/// unset), so `--data` can point at another checkout or the local lab.
pub(super) fn editor_layout(rig: &mut Rig, paths: &Paths) -> Result<()> {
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
    let maps = std::env::var("CANOPY_LAYOUT_MAPS").unwrap_or_else(|_| "test/test-match".into());
    editor.select(Kind::Maps);
    for map in maps.split(',').map(str::trim).filter(|m| !m.is_empty()) {
        let name = map.rsplit('/').next().unwrap_or(map);
        editor.open_document(&format!("maps/{map}.utcm/map.json"));
        settle(&mut editor, rig, 40);
        editor.set_block_tool("layout");
        editor.set_block_tool("select");
        settle(&mut editor, rig, 10);
        shoot(&mut editor, rig, &format!("layout-{name}"))?;
        editor.set_layout_readouts(true);
        settle(&mut editor, rig, 10);
        shoot(&mut editor, rig, &format!("layout-{name}-readouts"))?;
        editor.set_layout_readouts(false);
        if let Some(size) = editor.map_size() {
            let middle = size as f32 / 2.0;
            editor.set_layout_view([middle, middle], 9.0);
            settle(&mut editor, rig, 6);
            shoot(&mut editor, rig, &format!("layout-{name}-near"))?;
        }
        editor.set_block_tool("terrain");
        settle(&mut editor, rig, 4);
    }
    Ok(())
}

/// The atmosphere workbench (D124): an atmosphere on a map alone and against its saved
/// self. `CANOPY_CAPTURE_ATMOSPHERE` names the atmosphere document and
/// `CANOPY_CAPTURE_STAGE` the map package folder (defaults: the first of each).
pub(super) fn atmospheres(rig: &mut Rig, paths: &Paths) -> Result<()> {
    use canopy_editor::{Editor, Kind};
    let format = CAPTURE_FORMAT.remove_srgb_suffix();
    let mut editor = Editor::headless(&rig.gpu, format, crate::app::editor_setup(paths));
    let settle = |editor: &mut Editor, rig: &mut Rig, n: usize| {
        let start = Instant::now();
        let mut i = 0;
        while i < n || (editor.checking() && start.elapsed() < Duration::from_secs(20)) {
            editor.run_headless(rig.size, rig.scale, &rig.gpu);
            std::thread::sleep(Duration::from_millis(25));
            i += 1;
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
    editor.select(Kind::Atmospheres);
    let stage = std::env::var("CANOPY_CAPTURE_STAGE").ok();
    match std::env::var("CANOPY_CAPTURE_ATMOSPHERE") {
        Ok(document) => editor.open_document(&document),
        Err(_) => editor.open_first(1),
    }
    settle(&mut editor, rig, 10);
    editor.set_atmosphere_view("one", stage.as_deref());
    settle(&mut editor, rig, 90);
    shoot(&mut editor, rig, "editor-atmosphere")?;
    editor.set_atmosphere_view("compare", stage.as_deref());
    settle(&mut editor, rig, 40);
    shoot(&mut editor, rig, "editor-atmosphere-compare")?;
    Ok(())
}

/// An effect's graph view (D113): its canvas, and its stage casting it at moments of the
/// take. `CANOPY_CAPTURE_EFFECT` names the effect document (default: the first effect
/// with graph layers).
pub(super) fn effect_graph(rig: &mut Rig, paths: &Paths) -> Result<()> {
    use canopy_editor::Editor;
    let format = CAPTURE_FORMAT.remove_srgb_suffix();
    let mut editor = Editor::headless(&rig.gpu, format, crate::app::editor_setup(paths));
    let shoot = |editor: &mut Editor, rig: &mut Rig, name: &str, frames: u32| -> Result<()> {
        let start = Instant::now();
        let mut n = 0;
        while n < frames || (editor.checking() && start.elapsed() < Duration::from_secs(20)) {
            editor.run_headless(rig.size, rig.scale, &rig.gpu);
            std::thread::sleep(Duration::from_millis(10));
            n += 1;
        }
        let mut encoder = rig
            .gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        editor.paint(&mut encoder, &rig.target.ui_view);
        rig.gpu.queue.submit([encoder.finish()]);
        rig.save(name)
    };
    // `CANOPY_CAPTURE_TICKS` (comma-separated) picks the moments.
    let ticks: Vec<u32> = std::env::var("CANOPY_CAPTURE_TICKS")
        .ok()
        .map(|t| t.split(',').filter_map(|n| n.trim().parse().ok()).collect())
        .unwrap_or_else(|| vec![8, 14, 20]);
    // `CANOPY_CAPTURE_ABILITY` shoots that ability's stage instead, at those ticks.
    if let Ok(id) = std::env::var("CANOPY_CAPTURE_ABILITY") {
        editor.select(canopy_editor::Kind::Abilities);
        // The library knows the ability once the first check is in.
        shoot(&mut editor, rig, "ability-library", 4)?;
        editor.open_stage(&id);
        shoot(&mut editor, rig, "ability-stage-open", 30)?;
        editor.stage_cast();
        for tick in ticks {
            editor.stage_seek(tick);
            shoot(&mut editor, rig, &format!("ability-stage-{tick}"), 8)?;
        }
        return Ok(());
    }
    // The effect lab's hand-built reference when the data has it, else the package's
    // first effect with graph layers.
    let base = paths.base();
    let (document, id) = match std::env::var("CANOPY_CAPTURE_EFFECT") {
        Ok(document) => (document, None),
        Err(_) if base.join("effects/wc3lab/holy-light.json").is_file() => (
            "effects/wc3lab/holy-light.json".to_string(),
            Some("effect.wc3lab.holy-light".to_string()),
        ),
        Err(_) => {
            // The libraries are read with the first frames.
            for _ in 0..4 {
                editor.run_headless(rig.size, rig.scale, &rig.gpu);
            }
            let list = editor
                .run_tool("list_elements", serde_json::json!({ "editor": "effects" }))
                .unwrap_or_default();
            let elements = list
                .as_array()
                .or_else(|| {
                    list.as_object()
                        .and_then(|o| o.values().find_map(|v| v.as_array()))
                })
                .cloned()
                .unwrap_or_default();
            let field = |e: &serde_json::Value, name: &str| {
                e.get(name)
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string()
            };
            let graph = elements.iter().find(|e| {
                std::fs::read_to_string(base.join(field(e, "document")))
                    .is_ok_and(|text| text.contains("\"graph\""))
            });
            let graph = graph.context("no effect with graph layers")?;
            (field(graph, "document"), Some(field(graph, "id")))
        }
    };
    editor.open_document(&document);
    editor.show_graph();
    // The previews loop: a few moments of them.
    for (i, frames) in [40u32, 12, 12].into_iter().enumerate() {
        shoot(&mut editor, rig, &format!("effect-graph-{i}"), frames)?;
    }
    let id = std::env::var("CANOPY_CAPTURE_EFFECT_ID")
        .ok()
        .or(id)
        .context("CANOPY_CAPTURE_EFFECT_ID names the effect's id")?;
    editor.open_stage(&id);
    shoot(&mut editor, rig, "effect-stage-open", 30)?;
    editor.stage_cast();
    for tick in ticks {
        editor.stage_seek(tick);
        shoot(&mut editor, rig, &format!("effect-stage-{tick}"), 8)?;
    }
    Ok(())
}

pub(super) fn editor(rig: &mut Rig, paths: &Paths) -> Result<()> {
    use canopy_editor::{Editor, Kind};
    let format = CAPTURE_FORMAT.remove_srgb_suffix();
    let mut editor = Editor::headless(&rig.gpu, format, crate::app::editor_setup(paths));
    let shoot = |editor: &mut Editor, rig: &mut Rig, name: &str| -> Result<()> {
        // A few frames (egui sizes panels and text from the previous frame), and until the
        // check of the latest edits is in.
        let start = Instant::now();
        let mut frames = 0;
        while frames < 4 || (editor.checking() && start.elapsed() < Duration::from_secs(20)) {
            editor.run_headless(rig.size, rig.scale, &rig.gpu);
            std::thread::sleep(Duration::from_millis(10));
            frames += 1;
        }
        let mut encoder = rig
            .gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        editor.paint(&mut encoder, &rig.target.ui_view);
        rig.gpu.queue.submit([encoder.finish()]);
        rig.save(name)
    };
    editor.select(Kind::Abilities);
    shoot(&mut editor, rig, "editor-empty")?;
    editor.open_first(3);
    shoot(&mut editor, rig, "editor-abilities")?;
    // An unsaved edit: marks in the tab, the library and the header (nothing is saved).
    if let Some(document) = editor.active_document() {
        // Its name is in the text library (D96), under its id.
        let id = std::fs::read_to_string(paths.base().join(&document))
            .ok()
            .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
            .and_then(|v| v["id"].as_str().map(str::to_string))
            .context("the ability's id")?;
        editor
            .run_step(
                "Rename for the capture",
                vec![canopy_editor::Command::Set {
                    document: "text/en/abilities.json".into(),
                    pointer: format!("/{id}.name"),
                    value: "Renamed in the editor".into(),
                    at: None,
                }],
            )
            .map_err(anyhow::Error::msg)?;
        shoot(&mut editor, rig, "editor-unsaved")?;
        // A broken edit: the check lists it.
        let document = editor.active_document().unwrap_or_default();
        editor
            .run_step(
                "Break for the capture",
                vec![canopy_editor::Command::Set {
                    document,
                    pointer: "/activation".into(),
                    value: "sometimes".into(),
                    at: None,
                }],
            )
            .map_err(anyhow::Error::msg)?;
        editor.show_problems(true);
        shoot(&mut editor, rig, "editor-problems")?;
        editor.show_problems(false);
    }
    editor.set_assistant(true);
    shoot(&mut editor, rig, "editor-assistant")?;
    // A finished conversation: what the user asked, Claude's notes and text, its tool
    // calls (open, with their answers), as a thread holds them.
    let thread = serde_json::json!([
        {"role": "user", "content": [
            {"type": "text", "text": "<editor-context>\nEditor: Units and heroes\n</editor-context>"},
            {"type": "text", "text": "Make the Warrior a little tougher, about 10%."}
        ]},
        {"role": "assistant", "content": [
            {"type": "thinking", "thinking": "Reading the Warrior and the units skill first.", "signature": "s"},
            {"type": "tool_use", "id": "t1", "name": "read_skill", "input": {"name": "canopy-definitions"}},
            {"type": "tool_use", "id": "t2", "name": "read_document", "input": {"document": "units/ants/warrior.json"}}
        ]},
        {"role": "user", "content": [
            {"type": "tool_result", "tool_use_id": "t1", "content": "{ \"skill\": \"canopy-definitions\" }"},
            {"type": "tool_result", "tool_use_id": "t2", "content": "{ \"body\": { \"maxHp\": 185, \"armor\": 1 } }"}
        ]},
        {"role": "assistant", "content": [
            {"type": "tool_use", "id": "t3", "name": "edit", "input": {"label": "Warrior health 185 → 204", "commands": [
                {"op": "set", "document": "units/ants/warrior.json", "pointer": "/body/maxHp", "value": 204}
            ]}},
            {"type": "tool_use", "id": "t4", "name": "problems", "input": {}}
        ]},
        {"role": "user", "content": [
            {"type": "tool_result", "tool_use_id": "t3", "content": "{ \"done\": \"Warrior health 185 → 204\" }"},
            {"type": "tool_result", "tool_use_id": "t4", "content": "{ \"problems\": [] }"}
        ]},
        {"role": "assistant", "content": [
            {"type": "text", "text": "Done: the Warrior's health goes from **185** to **204** (+10%), in one undo step, *Warrior health 185 → 204*.\n\n- Armour stays at `1`; with it, a Warrior now survives one more hit from a Raider.\n- The check finds no problems. Nothing is saved yet."}
        ]}
    ]);
    editor.assistant_thread(
        "Make the Warrior a little tougher",
        thread.as_array().cloned().unwrap_or_default(),
        false,
    );
    shoot(&mut editor, rig, "editor-assistant-thread")?;
    editor.assistant_thread("Settings", Vec::new(), true);
    shoot(&mut editor, rig, "editor-assistant-settings")?;
    editor.assistant_provider("openai");
    shoot(&mut editor, rig, "editor-assistant-settings-openai")?;
    editor.assistant_provider("anthropic");
    editor.set_assistant(false);
    editor.select(Kind::Races);
    editor.open_first(1);
    shoot(&mut editor, rig, "editor-races")?;
    editor.select(Kind::Units);
    editor.open_first(1);
    shoot(&mut editor, rig, "editor-units")?;
    editor.show_sheet("form");
    shoot(&mut editor, rig, "editor-units-form")?;
    editor.show_sheet("json");
    shoot(&mut editor, rig, "editor-units-json")?;
    editor.show_sheet("");
    // The ability stage: a unit's projectile spell cast at an enemy in the editor's own
    // viewport, caught in flight; then a hero's area spell on a few enemies.
    {
        use canopy_content::abilities::{Delivery, TargetingKind};
        let content = editor.checked_content().context("a check passed")?;
        let bound: Vec<_> = content
            .abilities
            .abilities
            .iter()
            .filter(|a| !canopy_sim::encounter::binders(&content, a.id.as_str()).is_empty())
            .filter(|a| a.targeting.condition.is_none() && a.targeting.filter.is_none())
            .collect();
        let projectile = bound
            .iter()
            .find(|a| {
                a.targeting.kind == TargetingKind::Unit
                    && matches!(a.delivery, Some(Delivery::Projectile { .. }))
                    && !a.presentation.effects.is_empty()
            })
            .or(bound.first())
            .context("an ability a unit binds")?;
        let area = bound
            .iter()
            .filter(|a| a.targeting.kind == TargetingKind::Point)
            .max_by_key(|a| a.presentation.effects.len());
        let takes = [
            Some((projectile, 8, "editor-ability-stage")),
            area.map(|a| (a, 12, "editor-ability-stage-area")),
        ];
        editor.select(Kind::Abilities);
        for (ability, after, name) in takes.into_iter().flatten() {
            editor.open_stage(ability.id.as_str());
            for _ in 0..6 {
                editor.run_headless(rig.size, rig.scale, &rig.gpu);
            }
            editor.stage_cast();
            editor.run_headless(rig.size, rig.scale, &rig.gpu);
            editor.stage_seek(ability.cast.prepare_ticks + after);
            shoot(&mut editor, rig, name)?;
        }
    }
    // An asset: its overview, its clip playing in the preview.
    editor.select(Kind::Assets);
    editor.open("asset.models.units.neutral-violet-sporeling");
    for _ in 0..4 {
        editor.run_headless(rig.size, rig.scale, &rig.gpu);
    }
    editor.play_clip(3);
    for _ in 0..8 {
        editor.run_headless(rig.size, rig.scale, &rig.gpu);
        std::thread::sleep(Duration::from_millis(25));
    }
    shoot(&mut editor, rig, "editor-asset")?;
    editor.select(Kind::Maps);
    editor.open_first(1);
    // The map view builds its scene once the content check has passed.
    for _ in 0..40 {
        editor.run_headless(rig.size, rig.scale, &rig.gpu);
        std::thread::sleep(Duration::from_millis(25));
    }
    shoot(&mut editor, rig, "editor-maps")?;
    // Editing the map through its view, in blocks: a raised stroke, a start.
    let frame = |editor: &mut Editor, rig: &mut Rig, events: Vec<egui::Event>| {
        editor.run_headless_with(rig.size, rig.scale, &rig.gpu, events);
        std::thread::sleep(Duration::from_millis(20));
    };
    let ui_scale = rig.scale;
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
        for i in 1..=20 {
            let t = i as f32 / 20.0;
            let p = point(from.0 + (to.0 - from.0) * t, from.1 + (to.1 - from.1) * t);
            frame(editor, rig, vec![egui::Event::PointerMoved(p)]);
        }
        let b = point(to.0, to.1);
        frame(editor, rig, vec![press(b, false)]);
        frame(editor, rig, vec![]);
    };
    let click = |editor: &mut Editor, rig: &mut Rig, at: (f32, f32)| {
        let p = point(at.0, at.1);
        frame(editor, rig, vec![egui::Event::PointerMoved(p)]);
        frame(editor, rig, vec![press(p, true)]);
        frame(editor, rig, vec![press(p, false)]);
        frame(editor, rig, vec![]);
    };
    editor.undo_all();
    editor.set_block_tool("raise");
    editor.set_block_symmetry("off", true);
    drag(&mut editor, rig, (760.0, 640.0), (1000.0, 700.0));
    // The start moves where its room (turned to the middle) is clear: the first spot
    // that takes it.
    editor.set_block_tool("place");
    for at in [
        (1150.0, 450.0),
        (1300.0, 450.0),
        (1150.0, 600.0),
        (1300.0, 800.0),
        (1150.0, 850.0),
    ] {
        click(&mut editor, rig, at);
        for _ in 0..20 {
            frame(&mut editor, rig, vec![]);
        }
        if editor.unsaved().iter().any(|d| d.ends_with("map.json")) {
            break;
        }
    }
    let unsaved = editor.unsaved();
    anyhow::ensure!(
        unsaved.iter().any(|d| d.ends_with("terrain/blocks.grid"))
            && unsaved.iter().any(|d| d.ends_with("terrain/heights.grid"))
            && unsaved.iter().any(|d| d.ends_with("map.json")),
        "the blocks, the stroke and the start are unsaved edits: {unsaved:?}"
    );
    shoot(&mut editor, rig, "editor-map-edited")?;
    editor.undo_all();
    for _ in 0..5 {
        frame(&mut editor, rig, vec![]);
    }
    anyhow::ensure!(
        editor.unsaved().is_empty(),
        "undo takes every map edit back"
    );
    // The light layer (M7) on the depth bench lit with a grid of lanterns (placed here: the
    // base package's maps carry no lights), in the generated world: every light with its
    // reach, a box of them selected, made blue as one step (as map_lights does it), the
    // budget overlay, the sun picked.
    editor.open_document("maps/test/test-editor.utcm/map.json");
    for _ in 0..60 {
        frame(&mut editor, rig, vec![]);
    }
    let lanterns: Vec<serde_json::Value> = (0..16)
        .map(|k| {
            let (x, z) = (84 + 8 * (k / 4), 36 + 8 * (k % 4));
            serde_json::json!({
                "op": "insert",
                "document": "maps/test/test-editor.utcm/scenery.json",
                "pointer": "/objects",
                "index": k,
                "value": {"id": format!("lantern.{k}"), "asset": "scenery.glass-road-lantern",
                          "x": x, "z": z},
            })
        })
        .collect();
    editor
        .run_tool(
            "edit",
            serde_json::json!({"label": "Lanterns", "commands": lanterns}),
        )
        .map_err(anyhow::Error::msg)?;
    editor.set_block_view("generated");
    editor.set_block_tool("lights:none");
    editor.set_map_camera([96.0, 48.0], 70.0, 0.0, 0.95);
    for _ in 0..30 {
        frame(&mut editor, rig, vec![]);
    }
    shoot(&mut editor, rig, "editor-lights")?;
    let (w, h) = (rig.size[0] as f32, rig.size[1] as f32);
    drag(&mut editor, rig, (w * 0.30, h * 0.36), (w * 0.62, h * 0.62));
    shoot(&mut editor, rig, "editor-lights-selected")?;
    let path: Vec<String> = (0..16).map(|k| format!("lantern.{k}")).collect();
    editor
        .run_tool(
            "map_lights",
            serde_json::json!({
                "map": "test-editor",
                "ids": path,
                "set": { "color": "#58a6ff", "intensity": 1.8 },
            }),
        )
        .map_err(anyhow::Error::msg)?;
    for _ in 0..30 {
        frame(&mut editor, rig, vec![]);
    }
    shoot(&mut editor, rig, "editor-lights-edited")?;
    editor.set_block_tool("lights:budget");
    editor.set_map_camera([96.0, 96.0], 200.0, 0.0, 1.1);
    for _ in 0..20 {
        frame(&mut editor, rig, vec![]);
    }
    let hover = point(w * 0.45, h * 0.5);
    frame(&mut editor, rig, vec![egui::Event::PointerMoved(hover)]);
    frame(&mut editor, rig, vec![]);
    shoot(&mut editor, rig, "editor-lights-budget")?;
    editor.set_block_tool("select");
    editor.undo_all();
    for _ in 0..5 {
        frame(&mut editor, rig, vec![]);
    }
    anyhow::ensure!(
        editor.unsaved().is_empty(),
        "undo takes the lights' edit back"
    );

    // Test in game: the editor's checked data (a renamed race: its name is in the text
    // library, D96) plays a skirmish, and the game's own data is back once the match is
    // left.
    editor.undo_all();
    editor
        .run_step(
            "Rename for the test",
            vec![canopy_editor::Command::Set {
                document: "text/en/races.json".into(),
                pointer: "/race.ants.name".into(),
                value: "Ants (editor test)".into(),
                at: None,
            }],
        )
        .map_err(anyhow::Error::msg)?;
    shoot(&mut editor, rig, "editor-before-test")?;
    let content = editor.checked_content().context("a check passed")?;
    anyhow::ensure!(
        content
            .rules
            .races
            .get("ants")
            .is_some_and(|r| r.name == "Ants (editor test)"),
        "the checked data has the unsaved edit"
    );
    rig.game
        .test_in_game(content.clone(), None, None, None, false)
        .map_err(anyhow::Error::msg)?;
    rig.until("the test match", Duration::from_secs(180), |g| {
        g.flow.in_match()
    })?;
    // The world itself plays the editor's data (not the files on disk).
    let played = rig
        .game
        .playing
        .as_ref()
        .context("a match")?
        .game
        .play
        .knowledge()
        .content
        .clone();
    anyhow::ensure!(
        played
            .rules
            .races
            .get("ants")
            .is_some_and(|r| r.name == "Ants (editor test)"),
        "the match plays the editor's data"
    );
    rig.settle(2.0);
    rig.shoot("editor-test-match")?;
    rig.game.apply(Intent::LeaveMatch);
    rig.until("the main menu", Duration::from_secs(30), |g| {
        matches!(g.flow.screen(), Screen::MainMenu)
    })?;
    anyhow::ensure!(rig.game.test_finished(), "the test ends at the main menu");
    // An ability's encounter: a hero near the player's start, allies and creeps around.
    let hero = content
        .definitions
        .iter()
        .find(|d| d.behaviors.progression.is_some() && d.behaviors.abilities.is_some())
        .map(|d| d.id.to_string())
        .context("a hero with abilities")?;
    rig.game
        .test_in_game(content.clone(), None, None, Some(hero.clone()), false)
        .map_err(anyhow::Error::msg)?;
    rig.until("the encounter", Duration::from_secs(180), |g| {
        g.flow.in_match()
    })?;
    rig.settle(2.0);
    let knowledge = rig
        .game
        .playing
        .as_ref()
        .context("a match")?
        .game
        .play
        .knowledge();
    anyhow::ensure!(
        knowledge
            .view
            .entities
            .iter()
            .any(|e| knowledge.catalog.id(e.definition()).as_str() == hero),
        "the encounter's hero is in the match"
    );
    rig.shoot("editor-encounter")?;
    rig.game.apply(Intent::LeaveMatch);
    rig.until("the main menu", Duration::from_secs(30), |g| {
        matches!(g.flow.screen(), Screen::MainMenu)
    })?;
    anyhow::ensure!(
        rig.game.test_finished(),
        "the encounter ends at the main menu"
    );
    let own = rig.game.data.as_ref().context("data")?;
    anyhow::ensure!(
        own.content
            .rules
            .races
            .get("ants")
            .is_some_and(|r| r.name != "Ants (editor test)"),
        "the game's own data is back"
    );
    editor_campaigns(rig, paths)
}

/// The editor's campaign tools (docs/editor.md "Campaigns") on the package's first
/// campaign, filled in memory through the campaign tools agents use (nothing is saved):
/// its steps with art, a mission selected, a story selected, a mission's Tech view (all of
/// it, a contradiction in red, and only its changes), its Players, and the warnings.
pub(super) fn editor_campaigns(rig: &mut Rig, paths: &Paths) -> Result<()> {
    use canopy_editor::{Editor, Kind};
    use serde_json::{Value, json};
    let format = CAPTURE_FORMAT.remove_srgb_suffix();
    let mut editor = Editor::headless(&rig.gpu, format, crate::app::editor_setup(paths));
    let shoot = |editor: &mut Editor, rig: &mut Rig, name: &str| -> Result<()> {
        // Frames until the check is in, and time for the art to decode.
        let start = Instant::now();
        let mut frames = 0;
        while frames < 24 || (editor.checking() && start.elapsed() < Duration::from_secs(30)) {
            editor.run_headless(rig.size, rig.scale, &rig.gpu);
            std::thread::sleep(Duration::from_millis(15));
            frames += 1;
        }
        let mut encoder = rig
            .gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        editor.paint(&mut encoder, &rig.target.ui_view);
        rig.gpu.queue.submit([encoder.finish()]);
        rig.save(name)
    };
    let tool = |editor: &mut Editor, name: &str, args: Value| {
        editor
            .campaign_tool(name, args)
            .map_err(|e| anyhow::anyhow!("{name}: {e}"))
    };
    editor.select(Kind::Campaigns);
    editor.open_first(1);
    // The first check passes before missions can make their maps.
    for _ in 0..4 {
        editor.run_headless(rig.size, rig.scale, &rig.gpu);
    }
    let start = Instant::now();
    while editor.checking() && start.elapsed() < Duration::from_secs(30) {
        editor.run_headless(rig.size, rig.scale, &rig.gpu);
        std::thread::sleep(Duration::from_millis(15));
    }
    let document = editor.active_document().context("a campaign")?;
    let root = document
        .strip_suffix("/campaign.json")
        .context("a campaign's document")?
        .to_string();
    let id = root
        .rsplit('/')
        .next()
        .and_then(|n| n.strip_suffix(".utcc"))
        .context("a campaign id")?
        .to_string();
    // Its art, whatever the campaign's interface images are.
    let art = editor.interface_images(&format!("campaign.{id}"));
    let pick = |words: &[&str], n: usize| -> Value {
        art.iter()
            .filter(|a| words.iter().any(|w| a.contains(w)))
            .nth(n)
            .or_else(|| art.get(n))
            .map_or(Value::Null, |a| json!(a))
    };
    // More steps after the campaign's own: a story, two missions with new maps, a chapter
    // between them and a cinematic.
    let added = [
        (
            "story",
            "What the Hollow Sang",
            json!({"pages": [
                {"art": pick(&["story"], 2), "text": "Ashes, and a vow."},
                {"art": pick(&["story"], 3), "text": "No ant will change again."},
            ]}),
        ),
        (
            "mission",
            "Founding",
            json!({"art": pick(&["founding"], 0), "chapterLine": "Prologue · Mission Two",
                   "story": "A quiet glade, and the first walls of a new colony."}),
        ),
        (
            "chapter",
            "Act I: The Glass",
            json!({"art": pick(&["chapter"], 1)}),
        ),
        (
            "mission",
            "The Glass Road",
            json!({"art": pick(&["glass"], 0), "chapterLine": "Act I · Mission Three"}),
        ),
        (
            "cinematic",
            "The Condenser Hums",
            json!({"note": "The condenser wakes; for a moment, something answers."}),
        ),
    ];
    for (kind, title, fields) in added {
        let step = tool(
            &mut editor,
            "add_campaign_step",
            json!({"campaign": id, "kind": kind, "title": title}),
        )?["index"]
            .clone();
        let fields: serde_json::Map<String, Value> = fields
            .as_object()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .filter(|(_, v)| !v.is_null())
            .collect();
        tool(
            &mut editor,
            "set_campaign_step",
            json!({"campaign": id, "step": step, "fields": fields}),
        )?;
    }
    let listed = tool(&mut editor, "campaign_steps", json!({"campaign": id}))?;
    let missions: Vec<(usize, String)> = listed["steps"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|s| s["kind"] == "mission")
        .filter_map(|s| {
            Some((
                s["index"].as_u64()? as usize,
                format!("{root}/missions/{}.utcm", s["map"].as_str()?),
            ))
        })
        .collect();
    anyhow::ensure!(missions.len() >= 3, "three missions: {missions:?}");
    // Tech, from the race's own tree: the first hall, what it trains and two buildings
    // with their units in the first mission; the next hall and its research in the
    // second; in the third, a building blocked though a unit it trains stays new (a
    // contradiction, in red).
    let (first, second, third) = (missions[0].0, missions[1].0, missions[2].0);
    let tree = tool(
        &mut editor,
        "mission_tech_tree",
        json!({"campaign": id, "step": first}),
    )?;
    let nodes = tree["nodes"].as_array().cloned().unwrap_or_default();
    let halls: Vec<String> = tree["halls"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|h| h.as_str().map(str::to_string))
        .collect();
    let under = |card: &str| -> Vec<String> {
        nodes
            .iter()
            .filter(|n| n["under"] == card && n["id"] != card)
            .filter_map(|n| n["id"].as_str().map(str::to_string))
            .collect()
    };
    let buildings: Vec<String> = nodes
        .iter()
        .filter(|n| {
            n["kind"] == "building"
                && n["tier"] == 1
                && !under(n["id"].as_str().unwrap_or("")).is_empty()
        })
        .filter_map(|n| n["id"].as_str().map(str::to_string))
        .collect();
    let set = |editor: &mut Editor, step: usize, ids: Vec<(String, &str)>| -> Result<()> {
        let set: serde_json::Map<String, Value> =
            ids.into_iter().map(|(id, s)| (id, json!(s))).collect();
        tool(
            editor,
            "set_mission_tech",
            json!({"campaign": id, "step": step, "set": set}),
        )?;
        Ok(())
    };
    let mut one = Vec::new();
    if let Some(hall) = halls.first() {
        one.push((hall.clone(), "new"));
        one.extend(under(hall).into_iter().map(|u| (u, "new")));
    }
    for b in buildings.iter().take(2) {
        one.push((b.clone(), "new"));
        one.extend(under(b).into_iter().take(2).map(|u| (u, "new")));
    }
    set(&mut editor, first, one)?;
    let mut two = Vec::new();
    if let Some(hall) = halls.get(1) {
        two.push((hall.clone(), "new"));
        two.extend(under(hall).into_iter().map(|u| (u, "new")));
    }
    set(&mut editor, second, two)?;
    if let Some(b) = buildings.get(2).or(buildings.first()) {
        let mut three = vec![(b.clone(), "blocked")];
        three.extend(under(b).into_iter().rev().take(1).map(|u| (u, "new")));
        set(&mut editor, third, three)?;
    }
    // The first mission's computer players: an enemy sending waves of the race's
    // fighters, an ally holding its base.
    let fighters: Vec<String> = nodes
        .iter()
        .filter(|n| n["kind"] == "unit")
        .filter_map(|n| n["id"].as_str().map(str::to_string))
        .skip(1)
        .take(3)
        .collect();
    let race = tool(&mut editor, "campaign_steps", json!({"campaign": id}))?["race"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let wave = |after: u32, every: u32, counts: &[u32]| {
        json!({"after": after, "every": every,
               "units": fighters.iter().zip(counts).map(|(u, c)| json!({"unit": u, "count": c})).collect::<Vec<_>>(),
               "from": "trained", "target": "base"})
    };
    let mut first_wave = wave(120, 90, &[2, 1]);
    if let Some(unit) = fighters.first() {
        first_wave["grow"] = json!({"every": 3, "unit": unit, "count": 1});
    }
    first_wave["hero"] = json!(true);
    let mut late = wave(600, 120, &[3, 2, 2]);
    late["target"] = json!("nearest");
    tool(
        &mut editor,
        "set_mission_players",
        json!({"map": missions[0].1.clone(), "players": [
            {"player": 2, "race": race, "team": "enemy",
             "ai": {"behaviour": "waves", "waves": [first_wave, late]}},
            {"player": 3, "race": race, "team": "ally", "vision": true,
             "ai": {"behaviour": "base", "rebuild": false}},
        ]}),
    )?;

    editor.select(Kind::Campaigns);
    editor.open_document(&document);
    editor.select_campaign_step(&document, None);
    shoot(&mut editor, rig, "editor-campaign")?;
    editor.select_campaign_step(&document, Some(first));
    shoot(&mut editor, rig, "editor-campaign-mission")?;
    editor.select_campaign_step(&document, Some(1));
    shoot(&mut editor, rig, "editor-campaign-story")?;
    editor.show_problems(true);
    shoot(&mut editor, rig, "editor-campaign-problems")?;
    editor.show_problems(false);
    // Draft mode (D110): drafts after the early access line, a mission outlined with its
    // tabletop and beats, a cinematic's shots, the story's outline and the read-through.
    // The line and drafts the campaign holds, else made here.
    let ids = |editor: &mut Editor| -> Result<Vec<String>> {
        Ok(
            tool(editor, "campaign_steps", json!({"campaign": id}))?["steps"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|s| s["id"].as_str().map(str::to_string))
                .collect(),
        )
    };
    let have = ids(&mut editor)?;
    if !have.iter().any(|s| s == "early-access") {
        tool(
            &mut editor,
            "add_campaign_step",
            json!({"campaign": id, "kind": "earlyAccess", "id": "early-access"}),
        )?;
    }
    for (step, title) in [
        ("engine-yards", "The Engine Yards"),
        ("pressure-vaults", "The Pressure Vaults"),
    ] {
        if !have.iter().any(|s| s == step) {
            tool(
                &mut editor,
                "add_campaign_step",
                json!({"campaign": id, "kind": "mission", "title": title, "id": step, "draft": true}),
            )?;
        }
    }
    let at = ids(&mut editor)?
        .iter()
        .position(|s| s == "engine-yards")
        .map_or(0, |i| i + 1);
    tool(
        &mut editor,
        "add_campaign_step",
        json!({"campaign": id, "kind": "cinematic", "title": "A Night at the Glass", "id": "night-at-the-glass", "draft": true, "at": at}),
    )?;
    let heroes: Vec<String> = nodes
        .iter()
        .filter(|n| n["kind"] == "unit")
        .filter_map(|n| n["id"].as_str().map(str::to_string))
        .take(3)
        .collect();
    let hero = |n: usize| json!(heroes.get(n).cloned().unwrap_or_default());
    tool(
        &mut editor,
        "set_campaign_outline",
        json!({"campaign": id, "step": "engine-yards", "fields": {
            "kinds": ["defend", "timed"],
            "pitch": "The beetles come back for their condenser. Hold the yard until it runs.",
            "purpose": "The first defence: hold a wall while the story turns on the glass.",
            "pillars": {"play": "Hold a wall under pressure", "character": "Korrath starts to doubt", "story": "The condenser answers"},
            "objectives": [
                {"kind": "main", "text": "Hold the yard for 20 minutes"},
                {"kind": "main", "text": "The condenser must stand"},
                {"kind": "optional", "text": "Free the drone crews in the scrap pens"},
                {"kind": "secret", "text": "A crack in the north wall"}
            ],
            "minutes": 25, "tension": 4,
            "cast": [{"who": hero(0), "presence": "on"}, {"who": hero(1), "presence": "joins"}],
            "threads": [{"mark": "carries", "text": "The glass wants her"}],
            "beats": [
                {"phase": "before", "speaker": hero(0), "trigger": "Start", "mode": "scene", "text": "They will want it back."},
                {"phase": "during", "speaker": hero(1), "trigger": "Wave 3", "mode": "line", "text": "A lamp on the ridge is calling them in."},
                {"phase": "after", "trigger": "Win", "mode": "scene", "text": "Next time they bring more than lamps."}
            ],
            "sketch": {"size": 256, "shapes": [
                {"brush": "water", "points": [[10, 0], [40, 0], [44, 120], [36, 256], [8, 256], [14, 120]]},
                {"brush": "high", "points": [[80, 70], [180, 66], [186, 170], [86, 176]]},
                {"brush": "forest", "points": [[190, 10], [246, 10], [246, 60], [200, 54]]},
                {"brush": "road", "points": [[132, 236], [136, 200], [130, 150], [132, 122]]},
                {"brush": "path", "points": [[186, 120], [214, 160], [210, 206]]},
                {"brush": "attack", "points": [[132, 4], [132, 40], [132, 64]]},
                {"brush": "attack", "points": [[252, 118], [220, 120], [190, 120]]}
            ], "stamps": [
                {"mark": "start", "x": 132, "z": 236},
                {"mark": "hero", "x": 110, "z": 230, "who": heroes.first().cloned().unwrap_or_default()},
                {"mark": "objective", "x": 132, "z": 118, "label": "1"},
                {"mark": "optional", "x": 210, "z": 210, "label": "A"},
                {"mark": "camp", "x": 60, "z": 210, "count": 2},
                {"mark": "amber", "x": 108, "z": 100},
                {"mark": "amber", "x": 160, "z": 150},
                {"mark": "secret", "x": 120, "z": 60},
                {"mark": "beat", "x": 146, "z": 226, "label": "1"},
                {"mark": "text", "x": 132, "z": 186, "label": "the yard"}
            ]}
        }}),
    )?;
    tool(
        &mut editor,
        "set_campaign_outline",
        json!({"campaign": id, "step": "night-at-the-glass", "fields": {
            "purpose": "The first sign the substance wants her.", "location": "The camp at night", "madeAs": "scene", "tension": 2,
            "shots": [
                {"framing": "wide", "action": "The camp at night, the condenser among the lanterns.", "seconds": 6},
                {"framing": "close", "action": "The light in the glass stirs.", "seconds": 5},
                {"framing": "two-shot", "action": "She steps up to the glass.", "speaker": hero(0), "line": "It knows me.", "seconds": 8}
            ]
        }}),
    )?;
    tool(
        &mut editor,
        "set_campaign_outline",
        json!({"campaign": id, "step": "pressure-vaults", "fields": {
            "kinds": ["dungeon"], "pitch": "Into the beetle works.", "tension": 3, "cast": [{"who": hero(0)}]
        }}),
    )?;
    let order = ids(&mut editor)?;
    let index = |step: &str| order.iter().position(|s| s == step);
    editor.select_campaign_step(&document, index("engine-yards"));
    shoot(&mut editor, rig, "editor-campaign-drafts")?;
    editor.set_campaign_mode(&document, "outline");
    shoot(&mut editor, rig, "editor-campaign-outline-mission")?;
    editor.select_campaign_step(&document, index("night-at-the-glass"));
    shoot(&mut editor, rig, "editor-campaign-outline-cinematic")?;
    editor.select_campaign_step(&document, Some(1));
    shoot(&mut editor, rig, "editor-campaign-outline-story")?;
    editor.set_campaign_mode(&document, "read-through");
    shoot(&mut editor, rig, "editor-campaign-read-through")?;
    editor.set_campaign_mode(&document, "steps");
    // The Tech view of the first mission's map, then the third mission's (its blocked
    // building and the contradiction), then only what the third changes.
    editor.open_mission(&missions[0].1, true);
    for _ in 0..40 {
        editor.run_headless(rig.size, rig.scale, &rig.gpu);
        std::thread::sleep(Duration::from_millis(25));
    }
    shoot(&mut editor, rig, "editor-campaign-tech")?;
    editor.set_tech_view(Some(third), false);
    shoot(&mut editor, rig, "editor-campaign-tech-contradiction")?;
    editor.set_tech_view(Some(third), true);
    shoot(&mut editor, rig, "editor-campaign-tech-changes")?;
    editor.set_tech_view(None, false);
    // The map itself with its Players in the panel.
    editor.set_block_view("blocks");
    for _ in 0..20 {
        editor.run_headless(rig.size, rig.scale, &rig.gpu);
        std::thread::sleep(Duration::from_millis(25));
    }
    // The panel scrolled down to the players and their waves.
    let over = egui::pos2(
        (rig.size[0] as f32 - 150.0) / rig.scale,
        (rig.size[1] as f32 * 0.6) / rig.scale,
    );
    for _ in 0..6 {
        editor.run_headless_with(
            rig.size,
            rig.scale,
            &rig.gpu,
            vec![
                egui::Event::PointerMoved(over),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: egui::vec2(0.0, -120.0),
                    phase: egui::TouchPhase::Move,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
    }
    shoot(&mut editor, rig, "editor-campaign-players")?;
    let unsaved = editor.unsaved();
    anyhow::ensure!(
        unsaved.iter().any(|d| d.ends_with("campaign.json"))
            && unsaved
                .iter()
                .any(|d| d.contains("/missions/") && d.ends_with("terrain/blocks.grid")),
        "the steps and the missions' maps are unsaved edits: {unsaved:?}"
    );
    editor.undo_all();
    for _ in 0..4 {
        editor.run_headless(rig.size, rig.scale, &rig.gpu);
    }
    anyhow::ensure!(
        editor.unsaved().is_empty(),
        "undo takes every campaign edit back"
    );
    Ok(())
}
