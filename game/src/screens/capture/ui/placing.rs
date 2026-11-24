//! Placing and choosing in the map editor by hand: references, selection and its rules,
//! lights, locks and decals.

use super::*;

/// The reference overlay on Test Match: its panel, a picture from a path, I hiding and
/// showing it, the opacity, the blends, a pasted view preset and the editor's lens back,
/// and the overlay remembered in the user folder.
pub(super) fn reference_flows(ui: &mut Ui, scratch: &Path) {
    use egui::{Key, Modifiers, PointerButton, pos2};
    ui.flow("reference: open Test Match");
    load_map(ui, "Test Match", "Test Match");
    ui.frames(10);
    let view = pos2(690.0, 560.0);

    ui.flow("reference: the panel");
    ui.click("Debug");
    ui.frames(2);
    ui.check(
        ui.shows("Picture file"),
        "Debug's panel holds the reference picture",
    );
    let picture = scratch.join("maps/test/test-match.utcm/preview.webp");
    ui.type_into("Picture file", &picture.display().to_string());
    ui.key(Key::Enter, Modifiers::NONE);
    ui.frames(4);
    let shown = |ui: &Ui| ui.find("Show over the view").is_some_and(|w| w.on);
    ui.check(shown(ui), "a picture's path loads it and shows it");
    ui.check(ui.shows("512 × 512"), "the panel gives the picture's size");
    ui.click("Detail");
    ui.click("Debug");
    ui.frames(20);
    let _ = ui.shoot("editor-ui-reference-normal");

    ui.flow("reference: the key");
    ui.send(vec![egui::Event::PointerMoved(view)]);
    ui.key(Key::I, Modifiers::NONE);
    ui.check(!shown(ui), "I hides the picture");
    ui.send(vec![egui::Event::PointerMoved(view)]);
    ui.key(Key::I, Modifiers::NONE);
    ui.check(shown(ui), "I shows it again");

    ui.flow("reference: opacity and blends");
    match ui.field(|w| w.role == "SpinButton" && w.value.starts_with("50")) {
        Some(field) => {
            ui.click_at(field.rect.center(), PointerButton::Primary);
            ui.select_all();
            ui.type_text("25");
            ui.key(Key::Enter, Modifiers::NONE);
            let typed = ui
                .field(|w| w.role == "SpinButton" && w.value.starts_with("25"))
                .is_some();
            ui.check(typed, "a typed opacity takes");
        }
        None => {
            ui.check(false, "the opacity shows 50% at first");
        }
    }
    for blend in ["Difference", "Outlines", "Normal"] {
        ui.click(blend);
        ui.frames(4);
        ui.check(
            ui.find(blend).is_some_and(|w| w.on),
            &format!("{blend} blends the picture"),
        );
        if blend != "Normal" {
            let _ = ui.shoot(&format!("editor-ui-reference-{}", blend.to_lowercase()));
        }
    }

    ui.flow("reference: view presets");
    ui.type_into(
        "Paste a view",
        "--map x --camera 100,120,0.3,15 --pitch 60 --fov 30",
    );
    ui.click("Go");
    ui.frames(6);
    ui.check(
        ui.shows("--camera 100.00,120.00,0.3000,15.00 --pitch 60.00 --fov 30.00"),
        "a pasted view moves the camera there, closer than a player's zoom too",
    );
    // The same view as `canopy shot --map test-match --camera 100,120,0.3,15 --pitch 60
    // --fov 30 --size 512x512`, under the picture's outlines.
    ui.click("Outlines");
    ui.frames(10);
    let _ = ui.shoot("editor-ui-reference-preset");
    ui.click("Normal");
    ui.click("Editor lens");
    ui.frames(4);
    ui.check(
        !ui.shows("--fov 30.00"),
        "Editor lens leaves the preset's lens",
    );
    let remembered = scratch
        .parent()
        .map(|user| user.join("editor/references.json"))
        .and_then(|file| std::fs::read_to_string(file).ok())
        .unwrap_or_default();
    ui.check(
        remembered.contains("preview.webp") && remembered.contains("0.25"),
        "the overlay is remembered in the user folder",
    );

    ui.flow("reference: off again");
    ui.send(vec![egui::Event::PointerMoved(view)]);
    ui.key(Key::I, Modifiers::NONE);
    ui.click("Select");
    ui.frames(2);
    ui.check(!ui.shows("Picture file"), "Select's panel replaces Debug's");
    ui.click("Terrain");
    ui.frames(6);
}

/// Select on Test Match's generated world: a rock mass raised far over the ground,
/// picked by a click on it (the ground the click's ray reaches lies far behind it), then
/// nudged by the arrows (4 cells) and Shift and an arrow (a cell) with the camera
/// kept still, the presses one undo step; then turned and scaled by the panel's numbers.
pub(super) fn select_flows(ui: &mut Ui) {
    use egui::{Key, Modifiers, PointerButton};
    use serde_json::json;
    const SCENERY: &str = "maps/test/test-match.utcm/scenery.json";
    ui.flow("select: a raised mass");
    let placed = ui.editor.run_tool(
        "edit",
        json!({"label": "A raised mass", "commands": [{
            "op": "insert", "document": SCENERY, "pointer": "/objects", "index": 0,
            "value": {"id": "ui-mass", "asset": "scenery.charred-mass-shelf", "x": 130.0,
                      "z": 126.0, "elevation": 30.0, "heightMode": "absolute"}
        }]}),
    );
    ui.check(placed.is_ok(), "a mass is placed through the tools");
    ui.click("Detail");
    ui.click("Select");
    ui.settle();
    ui.editor.set_map_camera([130.0, 120.0], 70.0, 0.0, 0.6);
    ui.frames(20);
    let mass = |ui: &mut Ui| -> Option<(f64, f64)> {
        let doc = ui
            .editor
            .run_tool("read_document", json!({"document": SCENERY}))
            .ok()?;
        let o = doc["value"]["objects"]
            .as_array()?
            .iter()
            .find(|o| o["id"] == "ui-mass")?
            .clone();
        Some((o["x"].as_f64()?, o["z"].as_f64()?))
    };
    // Just over its foot, 30 m up: the ray through there meets the ground far behind.
    match ui.editor.map_screen_point([130.0, 31.0, 126.0]) {
        Some(at) => {
            ui.escape();
            ui.click_at(at, PointerButton::Primary);
            ui.frames(4);
            let picked = ui.editor.map_selection() == ["ui-mass"];
            ui.check(picked, "a click on a raised mass picks it");
            let _ = ui.shoot("editor-ui-select-raised");
        }
        None => {
            ui.check(false, "the mass is in view");
        }
    }

    ui.flow("select: nudge");
    let still = [100.0, 0.0, 100.0];
    let before = ui.editor.map_screen_point(still);
    ui.key(Key::ArrowRight, Modifiers::NONE);
    ui.settle();
    let at = mass(ui);
    ui.check(
        at == Some((134.0, 126.0)),
        "an arrow nudges the selection 4 cells across the view",
    );
    ui.key(Key::ArrowUp, Modifiers::SHIFT);
    ui.settle();
    let at = mass(ui);
    ui.check(
        at == Some((134.0, 125.0)),
        "Shift and an arrow nudge it a cell away from the viewer",
    );
    ui.frames(4);
    let after = ui.editor.map_screen_point(still);
    ui.check(
        after == before,
        "the arrows leave the camera while something is selected",
    );
    ui.key(Key::Z, Modifiers::COMMAND);
    ui.settle();
    let at = mass(ui);
    ui.check(
        at == Some((130.0, 126.0)),
        "one undo takes the nudges in a row back",
    );

    ui.flow("select: Q and E");
    let yaw = |ui: &mut Ui| -> Option<f64> {
        let doc = ui
            .editor
            .run_tool("read_document", json!({"document": SCENERY}))
            .ok()?;
        doc["value"]["objects"]
            .as_array()?
            .iter()
            .find(|o| o["id"] == "ui-mass")?["yaw"]
            .as_f64()
    };
    ui.key(Key::E, Modifiers::NONE);
    ui.settle();
    let turned = yaw(ui);
    ui.check(
        turned.is_some_and(|y| (y - 15f64.to_radians()).abs() < 1e-9),
        "E turns a piece of scenery 15°",
    );
    ui.key(Key::Q, Modifiers::SHIFT);
    ui.settle();
    let turned = yaw(ui);
    ui.check(
        turned.is_some_and(|y| (y - 285f64.to_radians()).abs() < 1e-9),
        "Shift Q turns it a quarter back",
    );
    let _ = ui.shoot("editor-ui-select-turned-keys");
    ui.key(Key::Z, Modifiers::COMMAND);
    ui.settle();
    let turned = yaw(ui);
    ui.check(turned.is_none(), "one undo takes the turns in a row back");

    ui.flow("select: turn and scale");
    let stored = |ui: &mut Ui, field: &str| -> Option<f64> {
        let doc = ui
            .editor
            .run_tool("read_document", json!({"document": SCENERY}))
            .ok()?;
        let objects = doc["value"]["objects"].as_array()?;
        objects.iter().find(|o| o["id"] == "ui-mass")?[field].as_f64()
    };
    let typed = |ui: &mut Ui, label: &str, text: &str| match ui
        .field(|w| w.role == "SpinButton" && w.label == label)
    {
        Some(field) => {
            ui.click_at(field.rect.center(), PointerButton::Primary);
            ui.select_all();
            ui.type_text(text);
            ui.key(Key::Enter, Modifiers::NONE);
            ui.settle();
        }
        None => {
            ui.check(false, &format!("the panel has the piece's {label}"));
        }
    };
    typed(ui, "Turn", "90");
    let yaw = stored(ui, "yaw");
    ui.check(
        yaw.is_some_and(|y| (y - std::f64::consts::FRAC_PI_2).abs() < 1e-9),
        "a turn typed in degrees is stored in radians",
    );
    typed(ui, "Scale", "1.5");
    let scale = stored(ui, "scale");
    ui.check(scale == Some(1.5), "a typed scale takes");
    ui.frames(20);
    let _ = ui.shoot("editor-ui-select-turned");
    ui.key(Key::Z, Modifiers::COMMAND);
    ui.settle();
    let (scale, yaw) = (stored(ui, "scale"), stored(ui, "yaw"));
    ui.check(
        scale.is_none() && yaw.is_some(),
        "one undo takes the scale back and leaves the turn",
    );
    typed(ui, "Scale", "0");
    let scale = stored(ui, "scale");
    ui.check(
        scale == Some(0.05),
        "a scale stays within what a map allows",
    );
    undo_all(ui, 6);
    ui.check(unsaved(ui) == 0, "undo takes the mass away");
    ui.escape();
    ui.click("Terrain");
    ui.frames(6);
}

/// The selection rules (editor performance and control pass): where things overlap, a
/// unit before the scenery under it; a click again on the same spot takes the next; the
/// hover shows what a click takes and how many lie there; Escape lets go. The curve tools:
/// a press on any outline's point takes it without a click first, the hover showing it;
/// a click on a curve's line holds that curve before the area round it.
pub(super) fn selection_rules_flows(ui: &mut Ui) {
    use egui::PointerButton;
    use serde_json::json;
    const MAP: &str = "test-match";
    const SCENERY: &str = "maps/test/test-match.utcm/scenery.json";
    const STAG: &str = "camp.0/1";
    ui.flow("selection: what overlaps");
    let placed = ui.editor.run_tool(
        "edit",
        json!({"label": "Scenery under a unit", "commands": [{
            "op": "insert", "document": SCENERY, "pointer": "/objects", "index": 0,
            "value": {"id": "ui-under", "asset": "scenery.charred-mass-shelf",
                      "x": 134.0, "z": 128.5}
        }]}),
    );
    ui.check(
        placed.is_ok(),
        "scenery is placed under the stag through the tools",
    );
    ui.click("Layout");
    ui.click("Select");
    ui.settle();
    ui.editor.set_layout_view([134.0, 128.0], 6.0);
    ui.frames(6);
    let Some(at) = ui.editor.map_screen_point([134.0, 0.0, 128.0]) else {
        ui.check(false, "the stag is in view");
        return;
    };
    ui.escape();
    ui.send(vec![egui::Event::PointerMoved(at)]);
    ui.frames(3);
    let (hovered, count) = ui.editor.map_hovered();
    ui.check(
        hovered.as_deref() == Some(STAG) && count >= 2,
        "the hover shows the unit, not the scenery under it, and that more lies there",
    );
    let _ = ui.shoot("editor-ui-select-hover-stack");
    ui.click_at(at, PointerButton::Primary);
    ui.frames(3);
    let ok = ui.editor.map_selection() == [STAG];
    ui.check(ok, "a click picks the unit over the scenery it stands on");
    ui.click_at(at, PointerButton::Primary);
    ui.frames(3);
    let second = ui.editor.map_selection();
    ui.check(
        second.len() == 1 && second[0] != STAG,
        "a click again on the same spot takes the next thing there",
    );
    let mut seen = vec![
        STAG.to_string(),
        second.first().cloned().unwrap_or_default(),
    ];
    for _ in 0..count.saturating_sub(2) {
        ui.click_at(at, PointerButton::Primary);
        ui.frames(3);
        seen.extend(ui.editor.map_selection());
    }
    ui.check(
        seen.iter().any(|s| s == "ui-under"),
        "clicking on cycles through to the scenery under the unit",
    );
    ui.frames(2);
    let (next, _) = ui.editor.map_hovered();
    ui.click_at(at, PointerButton::Primary);
    ui.frames(3);
    let ok = next.is_some() && ui.editor.map_selection() == [next.clone().unwrap_or_default()];
    ui.check(ok, "the hover shows what the next click takes");
    let ok = ui.editor.map_selection() == [STAG];
    ui.check(ok, "after the last, the cycle comes round to the first");
    ui.escape();
    ui.frames(2);
    let ok = ui.editor.map_selection().is_empty();
    ui.check(ok, "Escape lets the selection go");
    // Far out, a unit is a few points across: a click beside it still takes it.
    ui.editor.set_layout_view([134.0, 128.0], 1.5);
    ui.frames(6);
    if let Some(at) = ui.editor.map_screen_point([134.0, 0.0, 128.0]) {
        ui.click_at(at + egui::vec2(5.0, 4.0), PointerButton::Primary);
        ui.frames(3);
        let ok = ui.editor.map_selection() == [STAG];
        ui.check(ok, "far out, a click a few points beside a unit takes it");
        ui.escape();
    }

    ui.flow("selection: curves");
    let ring = |centre: [f32; 2], radius: f32, n: usize| -> Vec<[f32; 2]> {
        (0..n)
            .map(|i| {
                let a = i as f32 / n as f32 * std::f32::consts::TAU;
                [centre[0] + radius * a.cos(), centre[1] + radius * a.sin()]
            })
            .collect()
    };
    let centre = [60.0, 110.0];
    let made: Vec<Option<String>> = [(20.0, 2), (6.0, 3)]
        .iter()
        .map(|(radius, level)| {
            ui.editor
                .run_tool(
                    "map_outlines",
                    json!({"map": MAP, "op": "create", "points": ring(centre, *radius, 8),
                           "level": level}),
                )
                .ok()
                .and_then(|r| r["id"].as_str().map(str::to_string))
        })
        .collect();
    let (Some(outer), Some(inner)) = (made[0].clone(), made[1].clone()) else {
        ui.check(
            false,
            "two outlines, one inside the other, are made through the tools",
        );
        return;
    };
    let points = |ui: &mut Ui, id: &str| -> Vec<serde_json::Value> {
        ui.editor
            .run_tool("map_outlines", json!({"map": MAP, "op": "list"}))
            .ok()
            .and_then(|r| r["outlines"].as_array().cloned())
            .and_then(|list| list.into_iter().find(|o| o["id"] == id))
            .and_then(|o| o["points"].as_array().cloned())
            .unwrap_or_default()
    };
    ui.click("Outlines");
    ui.settle();
    ui.editor.set_layout_view(centre, 6.0);
    ui.frames(6);
    ui.escape();
    let first = ring(centre, 6.0, 8)[0];
    let screen = |ui: &mut Ui, p: [f32; 2]| ui.editor.map_screen_point([p[0], 0.0, p[1]]);
    let Some(handle) = screen(ui, first) else {
        ui.check(false, "the inner outline is in view");
        return;
    };
    ui.send(vec![egui::Event::PointerMoved(
        handle + egui::vec2(6.0, 0.0),
    )]);
    ui.frames(3);
    let ok = ui.editor.curve_hover("outline") == Some((inner.clone(), Some(0)));
    ui.check(
        ok,
        "the hover shows the point a press takes, on an outline not held",
    );
    let _ = ui.shoot("editor-ui-outline-hover-point");
    let before = points(ui, &inner);
    ui.drag(
        handle,
        handle + egui::vec2(24.0, 0.0),
        PointerButton::Primary,
    );
    ui.settle();
    let after = points(ui, &inner);
    ui.check(
        before != after && after.len() == before.len(),
        "a press on any outline's point drags it, without a click first",
    );
    let ok = ui.editor.curve_held("outline") == Some((inner.clone(), Some(0)));
    ui.check(ok, "the outline dragged is held at that point");
    ui.key(egui::Key::Z, egui::Modifiers::COMMAND);
    ui.settle();
    ui.escape();
    ui.frames(2);
    // Just outside the inner outline's line, inside the outer's area.
    let beside = [centre[0] + 6.6 * 0.38, centre[1] + 6.6 * 0.92];
    if let Some(q) = screen(ui, beside) {
        ui.click_at(q, PointerButton::Primary);
        ui.frames(3);
        let ok = ui.editor.curve_held("outline").map(|h| h.0) == Some(inner.clone());
        ui.check(
            ok,
            "a click on an outline's line holds it before the area round it",
        );
    }
    ui.escape();
    ui.frames(2);
    if let Some(q) = screen(ui, [centre[0] + 13.0, centre[1]]) {
        ui.click_at(q, PointerButton::Primary);
        ui.frames(3);
        let ok = ui.editor.curve_held("outline").map(|h| h.0) == Some(outer.clone());
        ui.check(
            ok,
            "a click in an outline's area away from any line holds it",
        );
    }
    ui.escape();
    undo_all(ui, 3);
    ui.check(
        unsaved(ui) == 0,
        "undo takes the outlines and the scenery away",
    );
    ui.click("Select");
    ui.click("Terrain");
    ui.frames(6);
}

/// The light layer (M7) on the depth bench, lit first with a grid of lanterns (the base
/// package's maps carry no lights; saved to the scratch copy): the Lights tool by key, a
/// box round the lanterns, Put out and Relight, a typed intensity and a falloff as one step
/// each, a click; the sun dragged in Map's panel; the budget overlay; Shift L.
pub(super) fn light_flows(ui: &mut Ui) {
    use egui::{Key, Modifiers, PointerButton, pos2};
    use serde_json::json;
    const SCENERY: &str = "maps/test/test-editor.utcm/scenery.json";
    ui.flow("lights: the depth bench, lit");
    load_map(ui, "Test Editor", "Test Editor");
    ui.frames(30);
    ui.check(ui.shows("Test Editor"), "the depth bench opens");
    let spots: Vec<[f64; 2]> = (0..4)
        .flat_map(|i| (0..4).map(move |j| [84.0 + 8.0 * f64::from(i), 36.0 + 8.0 * f64::from(j)]))
        .collect();
    let commands: Vec<serde_json::Value> = spots
        .iter()
        .enumerate()
        .map(|(k, [x, z])| {
            json!({"op": "insert", "document": SCENERY, "pointer": "/objects", "index": k,
                   "value": {"id": format!("lantern.{k}"), "asset": "scenery.glass-road-lantern",
                             "x": x, "z": z}})
        })
        .collect();
    let placed = ui
        .editor
        .run_tool("edit", json!({"label": "Lanterns", "commands": commands}));
    ui.check(placed.is_ok(), "lanterns are placed through the tools");
    ui.settle();
    ui.key(Key::S, Modifiers::COMMAND);
    ui.settle();
    ui.check(unsaved(ui) == 0, "the lanterns are saved");
    ui.editor.set_map_camera([96.0, 48.0], 70.0, 0.0, 0.95);
    ui.frames(10);
    let view = pos2(690.0, 560.0);
    // The box round every lantern, as the view shows them.
    let shown: Vec<egui::Pos2> = spots
        .iter()
        .filter_map(|[x, z]| ui.editor.map_screen_point([*x as f32, 3.0, *z as f32]))
        .collect();
    let (lo, hi) = shown.iter().fold(
        (pos2(f32::MAX, f32::MAX), pos2(f32::MIN, f32::MIN)),
        |(lo, hi), p| (lo.min(*p), hi.max(*p)),
    );
    ui.check(shown.len() == spots.len(), "the lanterns are in view");

    ui.flow("lights: the tool");
    ui.send(vec![egui::Event::PointerMoved(view)]);
    ui.key(Key::L, Modifiers::NONE);
    ui.check(
        ui.find("Lights").is_some_and(|w| w.on),
        "L picks the Lights tool",
    );
    ui.settle();
    ui.check(
        ui.shows("Placed lights"),
        "the panel counts the map's lights",
    );

    ui.flow("lights: many at once");
    ui.drag(
        lo - egui::vec2(60.0, 60.0),
        hi + egui::vec2(60.0, 60.0),
        PointerButton::Primary,
    );
    ui.settle();
    ui.check(
        ui.find("Put out").is_some() && ui.shows(" lights"),
        "a box selects the lights in it",
    );
    ui.click("Put out");
    ui.settle();
    ui.check(unsaved(ui) > 0, "Put out edits the lights");
    ui.check(
        ui.find("Relight").is_some(),
        "the lights show out and offer Relight",
    );
    ui.key(Key::Z, Modifiers::COMMAND);
    ui.settle();
    ui.check(
        unsaved(ui) == 0,
        "one undo takes back the change to every light",
    );
    let panel = |w: &canopy_editor::Widget| w.rect.left() > 1500.0;
    if let Some(field) = ui.field(|w| panel(w) && w.role == "SpinButton") {
        ui.click_at(field.rect.center(), PointerButton::Primary);
        ui.select_all();
        ui.type_text("2.5");
        ui.key(Key::Enter, Modifiers::NONE);
        ui.settle();
        ui.check(
            unsaved(ui) > 0,
            "a typed intensity edits every selected light",
        );
        undo_all(ui, 3);
    } else {
        ui.check(false, "the panel has the lights' numbers");
    }
    ui.check(unsaved(ui) == 0, "undo takes the intensity back");
    ui.click("Linear");
    ui.settle();
    ui.check(unsaved(ui) > 0, "a falloff edits the lights");
    undo_all(ui, 3);

    ui.flow("lights: one");
    ui.send(vec![egui::Event::PointerMoved(view)]);
    ui.click_at(pos2(1550.0, 1010.0), PointerButton::Primary);
    ui.settle();
    ui.check(
        ui.shows("Placed lights") || ui.find("Put out").is_some(),
        "a click picks a light or clears the selection",
    );

    ui.flow("lights: the budget");
    ui.click("Budget");
    ui.frames(4);
    ui.check(
        ui.shows("Densest game view"),
        "the budget overlay counts the view",
    );
    ui.click("Budget");
    ui.frames(2);
    ui.click("Select");
    ui.send(vec![egui::Event::PointerMoved(view)]);
    ui.key(Key::L, Modifiers::SHIFT);
    ui.check(on(ui, "Select"), "Shift L keeps the tool");
    ui.click("Debug");
    ui.check(
        on(ui, "Lights with every tool"),
        "Shift L shows the lights with every tool",
    );
    ui.click("Lights with every tool");
    ui.click("Select");
    undo_all(ui, 3);
}

/// Lock (D175) on the depth bench's generated world: a piece of scenery right-clicked and
/// locked from its menu (one undo step), then passed over by a left click and a box, a
/// right drag that pans without opening the menu, Unlock from the menu, and undo.
pub(super) fn lock_flows(ui: &mut Ui) {
    use egui::{Key, Modifiers, PointerButton};
    use serde_json::json;
    const SCENERY: &str = "maps/test/test-editor.utcm/scenery.json";
    ui.flow("lock: a piece of scenery");
    let placed = ui.editor.run_tool(
        "edit",
        json!({"label": "A rock to lock", "commands": [{
            "op": "insert", "document": SCENERY, "pointer": "/objects", "index": 0,
            "value": {"id": "ui-lock", "asset": "scenery.charred-mass-shelf", "x": 100.0,
                      "z": 76.0}
        }]}),
    );
    ui.check(placed.is_ok(), "a rock is placed through the tools");
    ui.editor.set_block_view("generated");
    ui.editor.set_block_tool("select");
    ui.editor.set_map_camera([100.0, 70.0], 60.0, 0.0, 0.8);
    ui.settle();
    ui.frames(20);
    let locked = |ui: &mut Ui| -> Option<bool> {
        let doc = ui
            .editor
            .run_tool("read_document", json!({"document": SCENERY}))
            .ok()?;
        let o = doc["value"]["objects"]
            .as_array()?
            .iter()
            .find(|o| o["id"] == "ui-lock")?
            .clone();
        Some(o["locked"].as_bool().unwrap_or(false))
    };
    let Some(at) = ui.editor.map_screen_point([100.0, 4.0, 76.0]) else {
        ui.check(false, "the rock is in view");
        return;
    };
    ui.escape();
    ui.click_at(at, PointerButton::Primary);
    ui.frames(4);
    let ok = ui.editor.map_selection() == ["ui-lock"];
    ui.check(ok, "a click picks the rock while it is unlocked");
    ui.click_at(at, PointerButton::Secondary);
    ui.settle();
    let ok = ui.find("Lock").is_some_and(|w| w.enabled);
    ui.check(ok, "a right click on it opens its menu with Lock");
    let _ = ui.shoot("editor-ui-lock-menu");
    let before = unsaved(ui);
    ui.click("Lock");
    ui.settle();
    let ok = locked(ui) == Some(true);
    ui.check(ok, "Lock stores locked: true");
    let ok = unsaved(ui) > 0 || before > 0;
    ui.check(ok, "locking is an edit");
    let ok = ui.find("Lock").is_none();
    ui.check(ok, "the menu closes once it is used");
    let ok = ui.editor.map_selection().is_empty();
    ui.check(ok, "a locked piece leaves the selection");

    ui.flow("lock: passed over");
    ui.click_at(at, PointerButton::Primary);
    ui.frames(4);
    let ok = !ui.editor.map_selection().contains(&"ui-lock".to_string());
    ui.check(ok, "a left click passes over the locked rock");
    ui.send(vec![egui::Event::PointerMoved(at)]);
    ui.frames(2);
    let _ = ui.shoot("editor-ui-lock-hover");
    let corner = |dx: f32, dy: f32| at + egui::vec2(dx, dy);
    ui.drag(
        corner(-160.0, -120.0),
        corner(160.0, 120.0),
        PointerButton::Primary,
    );
    ui.frames(4);
    let ok = !ui.editor.map_selection().contains(&"ui-lock".to_string());
    ui.check(ok, "a box passes over the locked rock");

    ui.flow("lock: a right drag pans");
    let still = [96.0, 3.0, 60.0];
    let before = ui.editor.map_screen_point(still);
    ui.drag(at, at + egui::vec2(120.0, 40.0), PointerButton::Secondary);
    ui.frames(4);
    let after = ui.editor.map_screen_point(still);
    ui.check(before != after, "a right drag still moves the view");
    let ok = ui.find("Lock").is_none() && ui.find("Unlock").is_none();
    ui.check(ok, "a right drag opens no menu");
    ui.editor.set_map_camera([100.0, 70.0], 60.0, 0.0, 0.8);
    ui.frames(6);

    ui.flow("lock: unlock");
    let at = ui.editor.map_screen_point([100.0, 4.0, 76.0]).unwrap_or(at);
    ui.click_at(at, PointerButton::Secondary);
    ui.settle();
    let ok = ui.find("Unlock").is_some();
    ui.check(ok, "a right click still finds the locked rock: Unlock");
    ui.click("Unlock");
    ui.settle();
    let ok = locked(ui) == Some(false);
    ui.check(ok, "Unlock stores locked: false");
    ui.click_at(at, PointerButton::Primary);
    ui.frames(4);
    let ok = ui.editor.map_selection() == ["ui-lock"];
    ui.check(ok, "an unlocked rock is picked again");
    ui.key(Key::Z, Modifiers::COMMAND);
    ui.settle();
    let ok = locked(ui) == Some(true);
    ui.check(ok, "undo takes the unlock back");
    ui.key(Key::Z, Modifiers::COMMAND);
    ui.settle();
    let ok = locked(ui) == Some(false);
    ui.check(ok, "and the lock");
    undo_all(ui, 6);
    let ok = unsaved(ui) == 0;
    ui.check(ok, "undo takes the rock away");
    ui.escape();
    ui.editor.set_block_view("blocks");
    ui.frames(6);
}

/// A base's decal (D167) on the depth bench's generated world: the view's ground details
/// are those the map lays now after a click picks the base, an arrow moves it and E turns
/// it, and after undo.
pub(super) fn decal_flows(ui: &mut Ui) {
    use egui::{Key, Modifiers, PointerButton};
    use serde_json::json;
    const MAP: &str = "maps/test/test-editor.utcm/map.json";
    ui.flow("decal: the base's pad follows it");
    ui.editor.set_block_view("generated");
    ui.editor.set_block_tool("select");
    ui.editor.set_map_camera([61.5, 153.5], 80.0, 0.0, 0.9);
    ui.settle();
    ui.frames(30);
    ui.settle();
    let ok = ui.editor.map_details_current() == Some(true);
    ui.check(ok, "the view lays the bases' decals where they stand");
    let base = |ui: &mut Ui| -> Option<(f64, f64, String)> {
        let doc = ui
            .editor
            .run_tool("read_document", json!({"document": MAP}))
            .ok()?;
        let b = doc["value"]["bases"]
            .as_array()?
            .iter()
            .find(|b| b["id"] == "base.2")?
            .clone();
        Some((
            b["x"].as_f64()?,
            b["z"].as_f64()?,
            b["turn"].as_str()?.into(),
        ))
    };
    let Some(at) = ui.editor.map_screen_point([61.5, 6.0, 153.5]) else {
        ui.check(false, "the base is in view");
        return;
    };
    // Where it stands on the building lattice before it moves.
    let start = base(ui);
    ui.escape();
    ui.click_at(at, PointerButton::Primary);
    ui.frames(4);
    let ok = ui.editor.map_selection() == ["base.2"];
    ui.check(ok, "a click picks the base");
    ui.key(Key::ArrowRight, Modifiers::NONE);
    ui.settle();
    ui.frames(6);
    let ok = start
        .as_ref()
        .is_some_and(|s| base(ui).is_some_and(|b| b.0 > s.0));
    ui.check(ok, "an arrow moves the base");
    let ok = ui.editor.map_details_current() == Some(true);
    ui.check(ok, "its decal moves with it at once");
    let _ = ui.shoot("editor-ui-decal-moved");
    ui.key(Key::E, Modifiers::NONE);
    ui.settle();
    ui.frames(6);
    let ok = base(ui).is_some_and(|b| b.2 != "ne");
    ui.check(ok, "E turns the base");
    let ok = ui.editor.map_details_current() == Some(true);
    ui.check(ok, "its decal turns with it");
    undo_all(ui, 4);
    ui.frames(6);
    let ok = start.is_some() && base(ui) == start;
    ui.check(ok, "undo puts the base back");
    let ok = ui.editor.map_details_current() == Some(true);
    ui.check(ok, "and its decal");
    ui.escape();
}
