//! The map editor's curves by hand: outlines, the Layout mode and its measures, and the
//! curve tool.

use super::*;

/// The Outline tool (D191) on Test Match: a closed outline drawn by clicks on the plain
/// (the first point clicked again closes it), its level picked from the level dropdown,
/// each one undo step.
pub(super) fn curve_outline_flows(ui: &mut Ui) {
    use egui::{Key, Modifiers, PointerButton};
    use serde_json::json;
    const MAP: &str = "test-match";
    ui.flow("outline: open ground to draw on");
    let made = ui.editor.run_tool(
        "map_blocks",
        json!({"map": MAP, "op": "level", "from": [140, 40], "to": [215, 110], "level": 1}),
    );
    ui.check(made.is_ok(), "the plain is made through the tools");
    let outlines = |ui: &mut Ui| -> Vec<serde_json::Value> {
        ui.editor
            .run_tool("map_outlines", json!({"map": MAP, "op": "list"}))
            .ok()
            .and_then(|r| r["outlines"].as_array().cloned())
            .unwrap_or_default()
    };

    ui.flow("outline: the tool");
    ui.click("Layout");
    ui.click("Outlines");
    ui.settle();
    ui.check(
        level_shown(ui).as_deref() == Some("Level 2 · 6 m"),
        "the level is a dropdown named with its height, a new outline at level 2",
    );
    if open_dropdown(ui, "Level") {
        ui.check(
            ui.find("Level 0 · 0 m").is_some() && ui.find("Level 15 · 45 m").is_some(),
            "the level dropdown offers every level",
        );
        let _ = ui.shoot("editor-ui-level-dropdown");
        ui.escape();
        ui.settle();
    }
    ui.check(
        ui.find("Rock").is_some_and(|w| !w.on) && ui.find("Void").is_some_and(|w| !w.on),
        "a new outline is ground, not rock or void",
    );

    ui.flow("outline: drawn by clicks");
    let centre = [178.0f32, 75.0f32];
    ui.editor.set_layout_view(centre, 8.0);
    ui.frames(10);
    let points: Vec<[f32; 2]> = (0..5)
        .map(|i| {
            let a = i as f32 / 5.0 * std::f32::consts::TAU;
            [centre[0] + 12.0 * a.cos(), centre[1] + 9.0 * a.sin()]
        })
        .collect();
    let screen: Vec<Option<egui::Pos2>> = points
        .iter()
        .map(|p| ui.editor.map_screen_point([p[0], 3.0, p[1]]))
        .collect();
    let inside = |p: &Option<egui::Pos2>| {
        p.is_some_and(|p| (300.0..1600.0).contains(&p.x) && (150.0..700.0).contains(&p.y))
    };
    if screen.iter().all(inside) {
        for p in screen.iter().flatten() {
            ui.click_at(*p, PointerButton::Primary);
            ui.settle();
        }
        let open = outlines(ui).is_empty() && ui.shows("the first point or Enter closes");
        ui.check(open, "clicks add points to an outline being drawn");
        let _ = ui.shoot("editor-ui-outline-drawing");
        if let Some(first) = screen[0] {
            ui.click_at(first, PointerButton::Primary);
            ui.settle();
        }
        let drawn = outlines(ui);
        ui.check(
            drawn.len() == 1
                && drawn[0]["points"].as_array().map(Vec::len) == Some(5)
                && drawn[0]["level"] == 2
                && drawn[0]["kind"] == "ground"
                && drawn[0].get("sharp").is_none(),
            "clicking the first point closes a smooth outline at level 2",
        );

        ui.flow("outline: its level from the dropdown");
        choose(ui, "Level", "Level 3 · 9 m");
        let raised = outlines(ui);
        ui.check(
            raised.first().is_some_and(|o| o["level"] == 3),
            "the held outline takes the level picked",
        );
        ui.send(vec![egui::Event::PointerMoved(egui::pos2(900.0, 160.0))]);
        ui.frames(4);
        let _ = ui.shoot("editor-ui-outline");

        ui.flow("outline: one undo a step");
        ui.key(Key::Z, Modifiers::COMMAND);
        ui.settle();
        let back = outlines(ui);
        ui.check(
            back.len() == 1 && back[0]["level"] == 2,
            "one undo takes the level back",
        );
        ui.key(Key::Z, Modifiers::COMMAND);
        ui.settle();
        let gone = outlines(ui).is_empty();
        ui.check(gone, "and the next the outline");
    } else {
        ui.check(false, "the plain is in view");
    }
    undo_all(ui, 6);
    ui.check(
        unsaved(ui) == 0,
        "undo takes the outline and the plain back",
    );
    ui.click("Select");
    ui.click("Terrain");
    ui.settle();
    // The view where the flows after it expect it, as Ramp's left it: over the plain.
    ui.editor.set_map_camera([180.0, 70.0], 60.0, 0.0, 0.8);
    ui.frames(10);
    if let Some(p) = ui.editor.map_screen_point([180.0, 3.0, 70.0]) {
        ui.send(vec![egui::Event::PointerMoved(p)]);
        ui.frames(4);
    }
}

/// The map editor's modes and Layout (D191) on Test Match: Layout's own toolbar and map
/// sheet fitted, an outline drawn from above by clicks, a start (a main base) placed with
/// Place, the readouts, and undo taking it all back; then Terrain again, as it was.
pub(super) fn layout_flows(ui: &mut Ui) {
    use egui::{Key, Modifiers, PointerButton};
    use serde_json::json;
    const MAP: &str = "test-match";
    let outlines = |ui: &mut Ui| -> Vec<serde_json::Value> {
        ui.editor
            .run_tool("map_outlines", json!({"map": MAP, "op": "list"}))
            .ok()
            .and_then(|r| r["outlines"].as_array().cloned())
            .unwrap_or_default()
    };
    let base_at = |ui: &mut Ui| -> Option<(f64, f64)> {
        let info = ui.editor.run_tool("map_info", json!({"map": MAP})).ok()?;
        let bases = info["bases"].as_array()?.clone();
        let p1 = bases.iter().find(|b| b["player"] == 1)?;
        Some((p1["x"].as_f64()?, p1["z"].as_f64()?))
    };

    ui.flow("layout: the mode");
    ui.click("Layout");
    ui.settle();
    ui.check(
        on(ui, "Layout")
            && ui.find("Outlines").is_some()
            && ui.find("Ramps").is_some()
            && ui.find("Place").is_some()
            && ui.find("Levels").is_none()
            && ui.find("Doodads").is_none(),
        "Layout's toolbar holds outlines, ramps and placements",
    );
    ui.check(
        ui.find("Narrow gaps").is_some()
            && ui.find("Keep detail").is_some_and(|w| w.role == "CheckBox")
            && ui.find("Walks").is_none()
            && ui.find("Fit").is_some(),
        "Layout's bar holds the narrow gaps, Keep detail and Fit",
    );
    let below = |ui: &Ui, a: &str, b: &str| match (ui.find(a), ui.find(b)) {
        (Some(a), Some(b)) => b.rect.top() > a.rect.top() && b.rect.top() < a.rect.bottom() + 20.0,
        _ => false,
    };
    ui.check(
        below(ui, "Select", "Measure") && below(ui, "Measure", "Outlines"),
        "Measure sits right under Select",
    );
    ui.click("Select");
    ui.click("Fit");
    ui.settle();
    let _ = ui.shoot("editor-ui-layout");

    ui.flow("layout: an outline drawn from above");
    ui.click("Outlines");
    ui.settle();
    let centre = [178.0f32, 75.0f32];
    ui.editor.set_layout_view(centre, 7.0);
    ui.frames(6);
    let points: Vec<[f32; 2]> = (0..6)
        .map(|i| {
            let a = i as f32 / 6.0 * std::f32::consts::TAU;
            [centre[0] + 16.0 * a.cos(), centre[1] + 11.0 * a.sin()]
        })
        .collect();
    let screen: Vec<Option<egui::Pos2>> = points
        .iter()
        .map(|p| ui.editor.map_screen_point([p[0], 0.0, p[1]]))
        .collect();
    if screen.iter().all(Option::is_some) {
        for p in screen.iter().flatten() {
            ui.click_at(*p, PointerButton::Primary);
            ui.settle();
        }
        let _ = ui.shoot("editor-ui-layout-drawing");
        if let Some(first) = screen[0] {
            ui.click_at(first, PointerButton::Primary);
            ui.settle();
        }
    }
    let drawn = outlines(ui);
    ui.check(
        drawn.len() == 1 && drawn[0]["points"].as_array().map(Vec::len) == Some(6),
        "clicks in Layout draw an outline, the first point closing it",
    );
    choose(ui, "Level", "Level 3 · 9 m");
    ui.send(vec![egui::Event::PointerMoved(egui::pos2(900.0, 160.0))]);
    ui.frames(4);
    let _ = ui.shoot("editor-ui-layout-outline");

    ui.flow("layout: a start placed");
    ui.click("Place");
    ui.settle();
    ui.check(
        on(ui, "Place") && ui.find("Main base P1").is_some(),
        "Place offers the starts",
    );
    ui.click("Main base P1");
    ui.settle();
    let before = base_at(ui);
    ui.editor.set_layout_view([128.0, 128.0], 3.0);
    ui.frames(4);
    let spot = [150.0f32, 180.0f32];
    if let Some(p) = ui.editor.map_screen_point([spot[0], 0.0, spot[1]]) {
        ui.send(vec![egui::Event::PointerMoved(p)]);
        ui.frames(4);
        let _ = ui.shoot("editor-ui-layout-place");
        ui.click_at(p, PointerButton::Primary);
        ui.settle();
    }
    let after = base_at(ui);
    ui.check(
        after.is_some() && after != before,
        "a click in Layout moves the first player's start there",
    );

    ui.flow("layout: readouts");
    ui.click("Fit");
    ui.click("Narrow gaps");
    ui.settle();
    ui.check(on(ui, "Narrow gaps"), "the narrow gaps switch on");
    let _ = ui.shoot("editor-ui-layout-readouts");
    ui.click("Narrow gaps");

    layout_measure_flows(ui);

    ui.flow("layout: undo");
    ui.send(vec![egui::Event::PointerMoved(egui::pos2(900.0, 500.0))]);
    ui.key(Key::Z, Modifiers::COMMAND);
    ui.settle();
    let back = base_at(ui) == before;
    ui.check(back, "one undo takes the start back");
    ui.key(Key::Z, Modifiers::COMMAND);
    ui.settle();
    ui.key(Key::Z, Modifiers::COMMAND);
    ui.settle();
    let gone = outlines(ui).is_empty();
    ui.check(gone, "and the next the outline");
    undo_all(ui, 4);
    ui.check(unsaved(ui) == 0, "undo takes everything back");
    ui.click("Select");
    ui.click("Terrain");
    ui.settle();
    let terrain =
        on(ui, "Terrain") && ui.editor.map_view() == Some("blocks") && ui.find("Levels").is_some();
    ui.check(terrain, "Terrain again, as it was");
    ui.editor.set_map_camera([180.0, 70.0], 60.0, 0.0, 0.8);
    ui.frames(10);
    if let Some(p) = ui.editor.map_screen_point([180.0, 3.0, 70.0]) {
        ui.send(vec![egui::Event::PointerMoved(p)]);
        ui.frames(4);
    }
}

/// Layout's Measure on Test Match (its first base moved by the flow before): Select with
/// walks, two bases selected by a click and a Shift-click joined by their walk and its time;
/// one alone measured to the other start, its panel giving the hall spot's distance to the
/// two nearest edges; then Split, the sheet beside the generated world, the selection in
/// both and a click in the world's pane selecting there.
pub(super) fn layout_measure_flows(ui: &mut Ui) {
    use egui::{Modifiers, PointerButton};
    use serde_json::json;
    const MAP: &str = "test-match";
    let bases = |ui: &mut Ui| -> Vec<(u64, f64, f64)> {
        let Ok(info) = ui.editor.run_tool("map_info", json!({"map": MAP})) else {
            return Vec::new();
        };
        let mut out: Vec<(u64, f64, f64)> = info["bases"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .filter_map(|b| Some((b["player"].as_u64()?, b["x"].as_f64()?, b["z"].as_f64()?)))
            .collect();
        out.sort_by_key(|b| b.0);
        out
    };
    // A world point on the screen as the pane under `pointer` sees it.
    let seen = |ui: &mut Ui, pointer: egui::Pos2, at: [f32; 3]| -> Option<egui::Pos2> {
        ui.send(vec![egui::Event::PointerMoved(pointer)]);
        ui.frames(3);
        ui.editor.map_screen_point(at)
    };

    ui.flow("layout: measure");
    ui.click("Measure");
    ui.settle();
    ui.check(
        on(ui, "Measure") && ui.shows("Walk times at a hero's speed"),
        "Measure says the hero's speed its walk times take",
    );
    let found = bases(ui);
    let (Some(&(_, x1, z1)), Some(&(_, x2, z2))) = (found.first(), found.get(1)) else {
        ui.check(false, "Test Match has two main bases");
        return;
    };
    let middle = egui::pos2(900.0, 450.0);
    let first = seen(ui, middle, [x1 as f32, 3.0, z1 as f32]);
    let second = seen(ui, middle, [x2 as f32, 3.0, z2 as f32]);
    let (Some(first), Some(second)) = (first, second) else {
        ui.check(false, "both bases are in view");
        return;
    };
    ui.click_at(first, PointerButton::Primary);
    ui.click_with(second, Modifiers::SHIFT);
    ui.settle();
    let two = ui.editor.map_selection().len() == 2 && on(ui, "Measure");
    ui.check(
        two,
        "a click and a Shift-click select both bases, Measure kept",
    );
    ui.frames(4);
    ui.check(
        ui.shows("Base P1 → Base P2") && ui.shows("Walk time"),
        "Measure gives the walk between the two bases with its walk time",
    );
    ui.send(vec![egui::Event::PointerMoved(egui::pos2(900.0, 160.0))]);
    ui.frames(4);
    let _ = ui.shoot("editor-ui-layout-measure");

    ui.flow("layout: one base measured, its hall spot's edges");
    ui.click_at(first, PointerButton::Primary);
    ui.settle();
    ui.frames(4);
    let alone = ui.editor.map_selection().len() == 1 && ui.shows("Base P1 → Start 2");
    ui.check(alone, "one base alone is measured to the other start");
    let edges = ui.widgets().iter().any(|w| {
        [&w.label, &w.value].iter().any(|t| {
            (t.starts_with("Top ") || t.starts_with("Bottom "))
                && (t.contains(" · Left ") || t.contains(" · Right "))
                && t.ends_with(" m")
        })
    });
    ui.check(
        ui.shows("Hall spot") && edges,
        "the hall spot gives its distance to the two nearest edges",
    );
    ui.send(vec![egui::Event::PointerMoved(egui::pos2(900.0, 160.0))]);
    ui.frames(4);
    let _ = ui.shoot("editor-ui-layout-hall-spot");
    ui.click_with(second, Modifiers::SHIFT);
    ui.settle();

    ui.flow("layout: keep detail");
    ui.click("Keep detail");
    ui.settle();
    ui.frames(10);
    ui.settle();
    let kept = on(ui, "Keep detail")
        && on(ui, "Layout")
        && ui.editor.map_view() == Some("split")
        && ui.editor.map_selection().len() == 2;
    ui.check(
        kept,
        "Keep detail: the sheet beside the detailed world, the selection kept",
    );
    ui.editor
        .set_map_camera([x1 as f32, z1 as f32], 90.0, 0.0, 0.8);
    ui.send(vec![egui::Event::PointerMoved(egui::pos2(500.0, 160.0))]);
    ui.frames(6);
    ui.settle();
    let _ = ui.shoot("editor-ui-layout-split");
    // The world's pane is worked in where the pointer is: a click there selects there.
    let right = egui::pos2(1300.0, 450.0);
    if let Some(p) = seen(ui, right, [x1 as f32, 3.0, z1 as f32]) {
        ui.click_at(p, PointerButton::Primary);
        ui.settle();
    }
    let there = ui.editor.map_selection().len() == 1;
    ui.check(there, "a click in the generated world's pane selects there");
    ui.click("Keep detail");
    ui.settle();
    ui.check(!on(ui, "Keep detail"), "Keep detail off again");
    ui.escape();
    ui.click("Select");
    ui.settle();
}

/// Layout's curve tools (D191) on Test Match, on a plain made through the tools: a lake
/// drawn with the Outlines tool as water, a plateau with a ramp laid on its curve, a
/// river drawn with the River tool and given a waterfall by its points' surfaces, a hill
/// drawn with the Hill tool; the Layout view and Terrain shot with them, and undo taking
/// everything back.
pub(super) fn curve_tool_flows(ui: &mut Ui) {
    use egui::{Key, Modifiers, PointerButton};
    use serde_json::json;
    const MAP: &str = "test-match";
    let list = |ui: &mut Ui, tool: &str, key: &str| -> Vec<serde_json::Value> {
        ui.editor
            .run_tool(tool, json!({"map": MAP, "op": "list"}))
            .ok()
            .and_then(|r| r[key].as_array().cloned())
            .unwrap_or_default()
    };
    let outlines = |ui: &mut Ui| list(ui, "map_outlines", "outlines");
    // Clicks at world points `points` in the Layout view, then on `end` (or Enter).
    let draw = |ui: &mut Ui, points: &[[f32; 2]], end: Option<[f32; 2]>| -> bool {
        let screen: Vec<Option<egui::Pos2>> = points
            .iter()
            .map(|p| ui.editor.map_screen_point([p[0], 0.0, p[1]]))
            .collect();
        if !screen.iter().all(Option::is_some) {
            return false;
        }
        for p in screen.iter().flatten() {
            ui.click_at(*p, PointerButton::Primary);
            ui.settle();
        }
        match end.and_then(|e| ui.editor.map_screen_point([e[0], 0.0, e[1]])) {
            Some(e) => ui.click_at(e, PointerButton::Primary),
            None => ui.key(Key::Enter, Modifiers::NONE),
        }
        ui.settle();
        true
    };
    let ring = |centre: [f32; 2], radius: [f32; 2], n: usize| -> Vec<[f32; 2]> {
        (0..n)
            .map(|i| {
                let a = i as f32 / n as f32 * std::f32::consts::TAU;
                [
                    centre[0] + radius[0] * a.cos(),
                    centre[1] + radius[1] * a.sin(),
                ]
            })
            .collect()
    };
    // Over the view, away from what is drawn: keys go to the view.
    let rest = |ui: &mut Ui| {
        if let Some(p) = ui.editor.map_screen_point([212.0, 0.0, 44.0]) {
            ui.send(vec![egui::Event::PointerMoved(p)]);
            ui.frames(3);
        }
    };
    // Types `value` into the number of the panel's slider `name`.
    let set_slider = |ui: &mut Ui, name: &str, value: &str| -> bool {
        let Some(slider) = ui.field(|w| w.role == "Slider" && w.label == name) else {
            return false;
        };
        let y = slider.rect.center().y;
        let Some(number) = ui.field(|w| {
            w.role == "SpinButton"
                && (w.rect.center().y - y).abs() < 6.0
                && w.rect.left() >= slider.rect.left()
        }) else {
            return false;
        };
        ui.click_at(number.rect.center(), PointerButton::Primary);
        ui.select_all();
        ui.type_text(value);
        ui.key(Key::Enter, Modifiers::NONE);
        ui.settle();
        true
    };

    ui.flow("curves: a plain to draw on");
    let made = ui.editor.run_tool(
        "map_blocks",
        json!({"map": MAP, "op": "level", "from": [140, 40], "to": [215, 110], "level": 1}),
    );
    ui.check(made.is_ok(), "the plain is made through the tools");
    ui.click("Layout");
    ui.click("Outlines");
    ui.settle();
    ui.editor.set_layout_view([178.0, 76.0], 7.0);
    ui.frames(6);

    ui.flow("curves: a lake");
    ui.click("Water");
    ui.settle();
    let lake_fields = ui.find("Water").is_some_and(|w| w.on)
        && ui
            .field(|w| w.role == "Slider" && w.label == "Surface")
            .is_some()
        && ui
            .field(|w| w.role == "Slider" && w.label == "Depth")
            .is_some()
        && level_shown(ui).is_none();
    ui.check(
        lake_fields,
        "a water outline takes a surface and a depth instead of a level",
    );
    let lake = ring([153.0, 54.0], [7.0, 5.0], 5);
    let drawn = draw(ui, &lake, Some(lake[0]));
    let lakes = outlines(ui);
    ui.check(
        drawn
            && lakes.len() == 1
            && lakes[0]["kind"] == "water"
            && lakes[0]["surface"].as_f64() == Some(2.25)
            && lakes[0]["depth"].as_f64() == Some(2.0),
        "clicks draw a lake at level 1's water, 2 m deep",
    );
    if set_slider(ui, "Depth", "0.4") {
        let shallow = outlines(ui)
            .first()
            .and_then(|o| o["depth"].as_f64())
            .is_some_and(|d| (d - 0.4).abs() < 1e-3);
        ui.check(shallow, "a typed depth makes the held lake shallow");
    } else {
        ui.check(false, "the held lake shows its depth");
    }
    rest(ui);
    let _ = ui.shoot("editor-ui-layout-lake");
    ui.escape();
    ui.settle();

    ui.flow("curves: a ramp on an outline");
    ui.click("Ground");
    ui.settle();
    choose(ui, "Level", "Level 2 · 6 m");
    let plateau = ring([196.0, 62.0], [13.0, 10.0], 6);
    let drawn = draw(ui, &plateau, Some(plateau[0]));
    let two = outlines(ui).len() == 2;
    ui.check(drawn && two, "a plateau is drawn beside the lake");
    ui.check(
        ui.find("Add ramp").is_some() && ui.shows("No ramps"),
        "a held outline offers a ramp",
    );
    ui.click("Add ramp");
    ui.settle();
    // The plateau's west point: plain below it.
    if let Some(p) = ui.editor.map_screen_point([183.0, 0.0, 62.0]) {
        ui.send(vec![egui::Event::PointerMoved(p)]);
        ui.frames(4);
        let _ = ui.shoot("editor-ui-layout-ramp-placing");
        ui.click_at(p, PointerButton::Primary);
        ui.settle();
    }
    let ramps = outlines(ui)
        .iter()
        .find_map(|o| o["ramps"].as_array().cloned())
        .unwrap_or_default();
    ui.check(
        ramps.len() == 1 && ramps[0]["levels"] == json!([2, 1]),
        "a click on the curve lays a ramp from the plateau down to the plain",
    );
    ui.check(
        ui.find("Remove ramp").is_some() && ui.shows("Falls from level 2 to 1"),
        "the new ramp is held, with where it falls",
    );
    rest(ui);
    let _ = ui.shoot("editor-ui-layout-ramp");
    ui.escape();
    ui.escape();
    ui.settle();

    ui.flow("curves: ramps picked again");
    // A ramp object on a block plateau's straight east edge, and where to click each
    // ramp: a few metres down its fall from its opening.
    let raised = ui.editor.run_tool(
        "map_blocks",
        json!({"map": MAP, "op": "level", "from": [145, 75], "to": [160, 100], "level": 2}),
    );
    let placed = ui.editor.run_tool(
        "map_ramps",
        json!({"map": MAP, "op": "place", "at": [163.0, 88.0]}),
    );
    if let Err(why) = &placed {
        println!("   map_ramps place: {why}");
    }
    let objects = |ui: &mut Ui| list(ui, "map_ramps", "ramps");
    let object = objects(ui).first().cloned();
    ui.check(
        raised.is_ok() && placed.is_ok() && object.is_some(),
        "a ramp object is placed on a plateau's edge",
    );
    let down = |at: [f64; 2], fall: [f64; 2]| -> [f32; 2] {
        let n = (fall[0] * fall[0] + fall[1] * fall[1]).sqrt().max(1e-6);
        [
            (at[0] + fall[0] / n * 4.0) as f32,
            (at[1] + fall[1] / n * 4.0) as f32,
        ]
    };
    let object_at = object.as_ref().and_then(|r| {
        let (dx, dz) = match r["fall"].as_str()? {
            "n" => (0.0, -1.0),
            "ne" => (1.0, -1.0),
            "e" => (1.0, 0.0),
            "se" => (1.0, 1.0),
            "s" => (0.0, 1.0),
            "sw" => (-1.0, 1.0),
            "w" => (-1.0, 0.0),
            _ => (-1.0, -1.0),
        };
        Some(down([r["x"].as_f64()?, r["z"].as_f64()?], [dx, dz]))
    });
    let edge_ramp = outlines(ui)
        .iter()
        .find_map(|o| o["ramps"].as_array().and_then(|r| r.first().cloned()));
    let edge_at = edge_ramp.as_ref().and_then(|r| {
        let at = [r["at"][0].as_f64()?, r["at"][1].as_f64()?];
        let fall = [r["falls"][0].as_f64()?, r["falls"][1].as_f64()?];
        Some(down(at, fall))
    });
    let click_world = |ui: &mut Ui, p: [f32; 2]| -> bool {
        rest(ui);
        match ui.editor.map_screen_point([p[0], 0.0, p[1]]) {
            Some(q) => {
                ui.click_at(q, PointerButton::Primary);
                ui.settle();
                true
            }
            None => false,
        }
    };
    ui.click("Ramps");
    ui.settle();
    if let Some(p) = object_at
        && click_world(ui, p)
    {
        let held = objects(ui).len() == 1 && on(ui, "Ramps") && ui.shows("climbs 1 level");
        ui.check(
            held,
            "the Ramps tool holds a ramp clicked on (its panel) instead of laying another",
        );
        rest(ui);
        let _ = ui.shoot("editor-ui-layout-ramp-held");
        ui.escape();
        ui.settle();
    } else {
        ui.check(false, "the ramp object is in view");
    }
    if let Some(p) = edge_at
        && click_world(ui, p)
    {
        let held = on(ui, "Outlines")
            && ui.find("Remove ramp").is_some()
            && objects(ui).len() == 1
            && outlines(ui)
                .iter()
                .filter_map(|o| o["ramps"].as_array().map(Vec::len))
                .sum::<usize>()
                == 1;
        ui.check(
            held,
            "a ramp on an outline clicked with Ramps is held by the Outlines tool",
        );
        ui.escape();
        ui.escape();
        ui.settle();
    } else {
        ui.check(false, "the ramp on the outline is in view");
    }
    ui.click("Select");
    ui.settle();
    if let Some(p) = object_at
        && click_world(ui, p)
    {
        let held = on(ui, "Select") && ui.shows("climbs 1 level");
        ui.check(held, "Select picks the ramp too");
        ui.escape();
        ui.settle();
    }
    if let Some(p) = edge_at
        && click_world(ui, p)
    {
        let held = on(ui, "Outlines") && ui.find("Remove ramp").is_some();
        ui.check(held, "and in Layout a ramp on an outline");
        ui.escape();
        ui.escape();
        ui.settle();
    }
    rest(ui);
    ui.key(Key::Z, Modifiers::COMMAND);
    ui.settle();
    let gone = objects(ui).is_empty();
    ui.check(gone, "undo takes the ramp object away");
    ui.key(Key::Z, Modifiers::COMMAND);
    ui.settle();

    ui.flow("curves: a river with a waterfall");
    ui.click("Rivers");
    ui.settle();
    ui.check(
        on(ui, "Rivers") && ui.find("New river").is_some(),
        "Layout has the River tool",
    );
    let course = [
        [145.0, 96.0],
        [161.0, 100.0],
        [174.0, 97.0],
        [176.5, 97.0],
        [200.0, 100.0],
    ];
    let drawn = draw(ui, &course, None);
    let rivers = list(ui, "map_rivers", "rivers");
    ui.check(
        drawn && rivers.len() == 1 && rivers[0]["points"].as_array().map(Vec::len) == Some(5),
        "clicks draw a river, Enter ends it",
    );
    for i in [3usize, 4] {
        let p = course[i];
        if let Some(q) = ui.editor.map_screen_point([p[0], 0.0, p[1]]) {
            ui.click_at(q, PointerButton::Primary);
            ui.settle();
        }
        ui.check(
            ui.shows(&format!("Point {}", i + 1)),
            &format!("a click on point {} holds it", i + 1),
        );
        let typed = set_slider(ui, "Surface", "-0.75");
        ui.check(typed, "the held point's surface is typed");
    }
    let rivers = list(ui, "map_rivers", "rivers");
    let falls = rivers
        .first()
        .and_then(|r| r["waterfalls"].as_array().map(Vec::len))
        .unwrap_or(0);
    ui.check(
        falls == 1 && ui.shows("1 waterfall"),
        "a surface dropping a level between close points makes a waterfall",
    );
    rest(ui);
    let _ = ui.shoot("editor-ui-layout-river");
    ui.escape();
    ui.settle();

    ui.flow("curves: a hill");
    ui.click("Hills");
    ui.settle();
    let hill = ring([172.0, 80.0], [9.0, 6.0], 6);
    let drawn = draw(ui, &hill, Some(hill[0]));
    let hills = list(ui, "map_hills", "hills");
    ui.check(
        drawn
            && hills.len() == 1
            && hills[0]["height"].as_f64() == Some(2.0)
            && hills[0]["falloff"].as_f64() == Some(8.0),
        "clicks draw a hill 2 m high",
    );
    rest(ui);
    let _ = ui.shoot("editor-ui-layout-hill");
    ui.escape();
    ui.settle();
    ui.click("Select");
    ui.settle();
    let _ = ui.shoot("editor-ui-layout-curves");

    ui.flow("curves: Terrain shows them");
    ui.click("Terrain");
    ui.settle();
    ui.editor.set_map_camera([178.0, 76.0], 70.0, 0.0, 0.9);
    ui.frames(20);
    let _ = ui.shoot("editor-ui-curves-terrain");

    ui.flow("curves: undo");
    rest(ui);
    ui.key(Key::Z, Modifiers::COMMAND);
    ui.settle();
    let hill_gone = list(ui, "map_hills", "hills").is_empty();
    let river_kept = list(ui, "map_rivers", "rivers").len() == 1;
    ui.check(hill_gone && river_kept, "one undo takes the hill back");
    undo_all(ui, 14);
    let none = outlines(ui).is_empty();
    ui.check(
        unsaved(ui) == 0 && none,
        "undo takes the curves and the plain back",
    );
    ui.click("Select");
    ui.settle();
    ui.editor.set_map_camera([180.0, 70.0], 60.0, 0.0, 0.8);
    ui.frames(10);
    if let Some(p) = ui.editor.map_screen_point([180.0, 3.0, 70.0]) {
        ui.send(vec![egui::Event::PointerMoved(p)]);
        ui.frames(4);
    }
}
