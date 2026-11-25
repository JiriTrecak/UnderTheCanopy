//! Painting in the map editor by hand: detail, scatter, the brush, patches and the ground.

use super::*;

/// The Detail brush (D133) on Test Details: the tool by key and the dressed world it
/// turns to, a stroke that lays details, the Eraser taking them away, undo, and the same
/// brush through its tool, where the same call lays the same details.
pub(super) fn detail_flows(ui: &mut Ui) {
    use egui::{Key, Modifiers, PointerButton, pos2};
    use serde_json::json;
    const DETAILS: &str = "maps/test/test-details.utcm/details.json";
    ui.flow("details: open Test Details");
    load_map(ui, "Test Details", "Test Details");
    ui.frames(30);
    ui.check(ui.shows("Test Details"), "Test Details opens");
    let laid = |ui: &mut Ui| -> Vec<serde_json::Value> {
        ui.editor
            .run_tool("read_document", json!({"document": DETAILS}))
            .ok()
            .and_then(|d| d["value"]["details"].as_array().cloned())
            .unwrap_or_default()
    };
    let original = laid(ui).len();
    let view = pos2(900.0, 520.0);

    ui.flow("details: the brush");
    ui.send(vec![egui::Event::PointerMoved(view)]);
    ui.key(Key::N, Modifiers::NONE);
    ui.frames(30);
    ui.check(on(ui, "Details"), "N picks Details");
    let shown = on(ui, "Detail") && ui.editor.map_view() == Some("generated");
    ui.check(shown, "the Detail brush shows its mode's dressed world");
    // The numbers under the presets, behind Custom.
    ui.click("Custom");
    ui.frames(4);
    ui.check(
        ["Size", "Density", "Piece size", "Vary", "Turn"]
            .iter()
            .all(|label| ui.find(label).is_some()),
        "the brush's five sliders are labelled",
    );
    ui.editor.set_map_camera([52.0, 32.0], 26.0, 0.0, 0.9);
    ui.frames(20);
    // The bench's own details (D133) cover the ground there: cleared first through the
    // tool (an undo step of its own), so the stroke has room to lay.
    let cleared = ui.editor.run_tool(
        "map_details",
        json!({"map": "test-details", "op": "erase", "points": [[28.0, 20.0], [76.0, 44.0]], "radius": 16.0}),
    );
    ui.settle();
    ui.check(
        cleared.is_ok(),
        "the tool erases the ground under the stroke",
    );
    let had = laid(ui).len();
    ui.drag(view, view + egui::vec2(160.0, 30.0), PointerButton::Primary);
    ui.frames(4);
    let stroke = laid(ui).len();
    ui.check(stroke > had, "a stroke lays details");
    ui.check(unsaved(ui) > 0, "the stroke is an edit");
    ui.frames(10);
    let _ = ui.shoot("editor-ui-details");
    let listed = ui
        .editor
        .run_tool("map_details", json!({"map": "test-details", "op": "list"}));
    let groups: Vec<String> = listed
        .as_ref()
        .ok()
        .and_then(|l| l["sets"][0]["groups"].as_array().cloned())
        .unwrap_or_default()
        .iter()
        .filter_map(|g| g["group"].as_str().map(str::to_string))
        .collect();
    ui.check(!groups.is_empty(), "the tool lists the biome's kinds");
    // The kind's picker is named for what it holds.
    let picker = groups.iter().find_map(|g| ui.find(g));
    match picker {
        Some(picker) => {
            ui.click_at(picker.rect.center(), PointerButton::Primary);
            ui.settle();
            ui.check(
                groups.iter().all(|g| ui.find(g).is_some()),
                "the picker offers every kind",
            );
            ui.click("Eraser");
            ui.settle();
            ui.check(
                ui.shows("takes away what lies under it"),
                "the Eraser is picked",
            );
            ui.drag(view, view + egui::vec2(160.0, 30.0), PointerButton::Primary);
            ui.frames(4);
            let left = laid(ui).len();
            ui.check(left < stroke, "the Eraser takes details away");
        }
        None => {
            ui.check(false, "the strip shows the kind the brush lays");
        }
    }
    undo_all(ui, 4);
    let back = laid(ui).len() == original && unsaved(ui) == 0;
    ui.check(
        back,
        "undo takes the strokes and the clearing back, one each",
    );

    ui.flow("details: by tool");
    let scatter = json!({
        "map": "test-details", "op": "scatter", "pick": groups.first(),
        "points": [[76.0, 94.0], [82.0, 96.0]], "radius": 3.0, "density": 0.3, "seed": 7,
    });
    let first = ui.editor.run_tool("map_details", scatter.clone());
    ui.settle();
    let once = laid(ui);
    ui.check(
        first.is_ok() && once.len() > original,
        "map_details scatters along its points",
    );
    undo_all(ui, 2);
    let _ = ui.editor.run_tool("map_details", scatter);
    ui.settle();
    let again = laid(ui);
    ui.check(again == once, "the same call lays the same details");
    undo_all(ui, 2);
    let clean = unsaved(ui) == 0;
    ui.check(clean, "undo takes the tool's details back");
    ui.click("Terrain");
    ui.frames(6);
}

/// The Scatter brush (D164) on Mushroom Grove: the tool by key and the dressed world it turns
/// to, its labelled controls, a stroke of clover along a rim that lays ordinary scenery,
/// a pond's bank dressed (never its water), the same call twice alike, erasing, and undo
/// back to the map as it was.
pub(super) fn scatter_flows(ui: &mut Ui) {
    use egui::{Key, Modifiers, PointerButton, pos2, vec2};
    use serde_json::{Value, json};
    const SCENERY: &str = "maps/test/test-movement.utcm/scenery.json";
    // The south-west start plateau.s rim (level 3 over level 2), and a pond in the middle.
    const RIM: [f32; 2] = [304.0, 634.0];
    const POND: [f32; 2] = [434.0, 502.0];
    ui.flow("scatter: open mushroom grove");
    ui.editor.select(canopy_editor::Kind::Maps);
    ui.settle();
    load_map(ui, "Test Movement", "Test Movement");
    ui.frames(30);
    ui.check(ui.shows("Test Movement"), "mushroom grove opens");
    let objects = |ui: &mut Ui| -> Vec<Value> {
        ui.editor
            .run_tool("read_document", json!({"document": SCENERY}))
            .ok()
            .and_then(|d| d["value"]["objects"].as_array().cloned())
            .unwrap_or_default()
    };
    let original = objects(ui);
    let view = pos2(900.0, 520.0);

    ui.flow("scatter: the brush");
    ui.send(vec![egui::Event::PointerMoved(view)]);
    ui.key(Key::U, Modifiers::NONE);
    ui.frames(30);
    ui.check(on(ui, "Scatter"), "U picks Scatter");
    let shown = on(ui, "Detail") && ui.editor.map_view() == Some("generated");
    ui.check(shown, "the Scatter brush shows its mode's dressed world");
    ui.click("Custom");
    ui.frames(4);
    ui.check(
        ["Size", "Density", "Smallest", "Largest"]
            .iter()
            .all(|label| ui.find(label).is_some()),
        "the brush's sliders are labelled",
    );
    if open_dropdown(ui, "Scatter set") {
        ui.check(
            ["Clover", "Bank"].iter().all(|s| ui.find(s).is_some()),
            "the set's dropdown offers the sets as pictures",
        );
        let _ = ui.shoot("editor-ui-scatter-sets");
        ui.click("Clover");
        ui.settle();
    }
    let set = ui.field(|w| w.role == "ComboBox" && w.label == "Scatter set");
    ui.check(
        set.is_some_and(|w| w.value == "Clover"),
        "Clover is the set",
    );
    ui.click("Rim");
    ui.settle();
    ui.check(
        on(ui, "Rim") && ui.find("From the edge").is_some(),
        "Rim keeps to an edge, its reach labelled",
    );
    ui.editor.set_map_camera(RIM, 46.0, 0.0, 0.9);
    ui.settle();
    let from = ui.editor.map_screen_point([311.0, 9.0, 620.0]);
    let to = ui.editor.map_screen_point([296.0, 9.0, 646.0]);
    let (from, to) = (
        from.unwrap_or(view - vec2(140.0, 0.0)),
        to.unwrap_or(view + vec2(140.0, 0.0)),
    );
    ui.drag(from, to, PointerButton::Primary);
    ui.settle();
    let laid = objects(ui);
    let added: Vec<&Value> = laid.iter().skip(original.len()).collect();
    ui.check(!added.is_empty(), "a stroke along the rim lays scenery");
    ui.check(
        laid[..original.len().min(laid.len())] == original[..],
        "the map's other scenery is untouched",
    );
    // The set's own pieces, as its file lists them.
    let clover: Vec<String> = ui
        .editor
        .run_tool(
            "read_document",
            json!({"document": "landscape/scatter/clover.json"}),
        )
        .ok()
        .and_then(|d| d["value"]["pieces"].as_array().cloned())
        .unwrap_or_default()
        .iter()
        .filter_map(|p| p["scenery"].as_str().map(str::to_owned))
        .collect();
    ui.check(
        !clover.is_empty()
            && added.iter().all(|o| {
                clover
                    .iter()
                    .any(|c| c == o["asset"].as_str().unwrap_or_default())
            }),
        "it lays the set's pieces",
    );
    ui.check(unsaved(ui) > 0, "the stroke is an edit");
    // The world is made again with the new scenery (on another thread).
    ui.frames(10);
    ui.settle();
    ui.frames(10);
    let _ = ui.shoot("editor-ui-scatter-rim");

    ui.flow("scatter: a pond's bank");
    let bank = json!({
        "map": "test-movement", "op": "scatter", "set": "scatter.clover", "mode": "bank",
        "points": [POND, [POND[0] + 4.0, POND[1] + 2.0]], "radius": 24.0, "density": 0.55, "seed": 3,
    });
    let first = ui.editor.run_tool("map_scatter", bank.clone());
    ui.settle();
    let with_bank = objects(ui);
    ui.check(
        first
            .as_ref()
            .is_ok_and(|r| r["laid"].as_u64().unwrap_or(0) > 0),
        "map_scatter dresses the pond's bank",
    );
    ui.editor.set_map_camera(POND, 34.0, 0.0, 0.9);
    ui.settle();
    ui.frames(20);
    let _ = ui.shoot("editor-ui-scatter-bank");
    ui.key(Key::Z, Modifiers::COMMAND);
    ui.settle();
    let _ = ui.editor.run_tool("map_scatter", bank);
    ui.settle();
    let again = objects(ui);
    ui.check(again == with_bank, "the same call lays the same pieces");
    let on_water = ui.editor.run_tool(
        "map_scatter",
        json!({"map": "test-movement", "op": "scatter", "set": "scatter.clover", "points": [POND], "radius": 3.0}),
    );
    // A stroke that lays nothing says so, and the scenery stays as it was.
    let unchanged = objects(ui) == again;
    ui.check(
        unchanged
            && on_water.is_ok_and(|r| {
                r["laid"].as_u64().unwrap_or(0) == 0 && r["done"] == "nothing changed"
            }),
        "nothing lays on the pond's water",
    );

    ui.flow("scatter: erase and undo");
    let erased = ui.editor.run_tool(
        "map_scatter",
        json!({"map": "test-movement", "op": "erase", "set": "scatter.clover", "points": [POND], "radius": 30.0}),
    );
    ui.settle();
    let left = objects(ui).len();
    ui.check(
        erased.is_ok_and(|r| r["erased"].as_u64().unwrap_or(0) > 0) && left < with_bank.len(),
        "erasing takes the set's pieces away",
    );
    undo_all(ui, 6);
    let back = objects(ui) == original && unsaved(ui) == 0;
    ui.check(back, "undo takes every stroke back");
    ui.click("Terrain");
    ui.frames(6);
}

/// Brush presets and previews on Test Movement: each brush's presets set its numbers
/// and leave its size, the numbers stay under Custom; hovering shows what a brush would lay
/// (Soil's texture, Shape's ground, Details' pieces, Scatter's models), and a Scatter click
/// lays exactly the pieces its preview showed. The pickers show pictures (outline kinds,
/// ramp edges, the atmosphere).
pub(super) fn brush_flows(ui: &mut Ui) {
    use egui::{Key, Modifiers, PointerButton, pos2};
    use serde_json::{Value, json};
    const SCENERY: &str = "maps/test/test-movement.utcm/scenery.json";
    // Open level ground south of the start plateau.
    const OPEN: [f32; 2] = [330.0, 560.0];
    let view = pos2(900.0, 520.0);
    let brush = |ui: &mut Ui| ui.editor.map_brush().unwrap_or(Value::Null);
    let hover = |ui: &mut Ui| {
        ui.send(vec![egui::Event::PointerMoved(view + egui::vec2(1.0, 0.0))]);
        ui.send(vec![egui::Event::PointerMoved(view)]);
        ui.frames(4);
    };
    let near = |v: &Value, x: f64| v.as_f64().is_some_and(|v| (v - x).abs() < 1e-3);

    ui.flow("brushes: soil presets");
    ui.editor.set_map_camera(OPEN, 40.0, 0.0, 0.9);
    ui.settle();
    ui.send(vec![egui::Event::PointerMoved(view)]);
    ui.key(Key::D, Modifiers::NONE);
    ui.frames(10);
    let was = brush(ui);
    ui.check(
        was["paint"]["preset"] == "Soft",
        "Soil starts on its Soft preset",
    );
    let shown = ["Hard", "Soft", "Feather", "Speckle", "Fill"]
        .iter()
        .all(|p| ui.find(p).is_some_and(|w| w.role == "Button"));
    ui.check(shown, "Soil offers Hard, Soft, Feather, Speckle and Fill");
    ui.click("Hard");
    ui.settle();
    let now = brush(ui);
    ui.check(
        near(&now["paint"]["strength"], 1.0)
            && near(&now["paint"]["falloff"], 0.1)
            && now["paint"]["radius"] == was["paint"]["radius"]
            && on(ui, "Hard"),
        "Hard sets the strength and falloff and keeps the size",
    );
    ui.send(vec![egui::Event::PointerMoved(view)]);
    ui.key(Key::CloseBracket, Modifiers::NONE);
    let grown = brush(ui);
    ui.check(
        grown["paint"]["radius"].as_f64() > was["paint"]["radius"].as_f64()
            && grown["paint"]["preset"] == "Hard",
        "] grows the brush and keeps its preset",
    );
    ui.click("Speckle");
    ui.settle();
    let noise = brush(ui)["paint"]["noise"].clone();
    ui.check(near(&noise, 0.65), "Speckle breaks the paint into flecks");
    ui.click("Custom");
    ui.frames(4);
    ui.check(
        ["Strength", "Falloff", "Noise"]
            .iter()
            .all(|l| ui.find(l).is_some()),
        "Custom holds the numbers",
    );
    let _ = ui.shoot("editor-ui-brush-presets-soil");
    // A soil that differs from the ground there, speckled and then hard.
    ui.click("Clover carpet");
    hover(ui);
    let shown = brush(ui)["shown"].clone();
    ui.check(
        shown["kind"] == "ground" && shown["count"].as_u64() >= Some(1),
        "hovering shows the soil the brush would paint",
    );
    let _ = ui.shoot("editor-ui-brush-preview-ground-speckle");
    ui.click("Hard");
    hover(ui);
    let _ = ui.shoot("editor-ui-brush-preview-ground");
    ui.click("Speckle");
    hover(ui);
    // Painted, it is an edit; the paint goes back.
    let before = unsaved(ui);
    ui.click_at(view, PointerButton::Primary);
    ui.settle();
    ui.check(unsaved(ui) > before, "a speckled dab paints");
    undo_all(ui, 3);
    ui.click("Damp brown");
    ui.click("Soft");
    ui.send(vec![egui::Event::PointerMoved(view)]);
    ui.key(Key::OpenBracket, Modifiers::NONE);

    ui.flow("brushes: shape presets and preview");
    ui.send(vec![egui::Event::PointerMoved(view)]);
    ui.key(Key::K, Modifiers::NONE);
    ui.frames(10);
    ui.check(
        ["Hard", "Soft", "Feather", "Bold"]
            .iter()
            .all(|p| ui.find(p).is_some()),
        "Shape offers its presets",
    );
    let was = brush(ui);
    ui.click("Bold");
    ui.settle();
    let now = brush(ui);
    ui.check(
        near(&now["sculpt"]["amount"], 250.0) && now["sculpt"]["radius"] == was["sculpt"]["radius"],
        "Bold pushes 2.5 m and keeps the size",
    );
    hover(ui);
    let shown = brush(ui)["shown"].clone();
    ui.check(
        shown["kind"] == "shape" && shown["count"].as_u64() > Some(10),
        "hovering shows the ground the stroke would make",
    );
    let _ = ui.shoot("editor-ui-brush-preview-shape");
    ui.click("Soft");

    ui.flow("brushes: detail preview");
    ui.send(vec![egui::Event::PointerMoved(view)]);
    ui.key(Key::N, Modifiers::NONE);
    ui.frames(30);
    ui.settle();
    ui.click("Fill");
    ui.settle();
    let density = brush(ui)["detail"]["density"].clone();
    ui.check(near(&density, 0.55), "Fill lays details densely");
    // Close enough to see pebbles.
    ui.editor.set_map_camera(OPEN, 12.0, 0.0, 0.9);
    ui.settle();
    hover(ui);
    let shown = brush(ui)["shown"].clone();
    ui.check(
        shown["kind"] == "detail" && shown["count"].as_u64() > Some(0),
        "hovering shows the pieces a click would lay",
    );
    let _ = ui.shoot("editor-ui-brush-preview-detail");
    ui.click("Even");
    ui.editor.set_map_camera(OPEN, 40.0, 0.0, 0.9);
    ui.settle();

    ui.flow("brushes: scatter preview is the click");
    ui.send(vec![egui::Event::PointerMoved(view)]);
    ui.key(Key::U, Modifiers::NONE);
    ui.frames(10);
    ui.click("Area");
    ui.click("Fill");
    ui.settle();
    let objects = |ui: &mut Ui| -> Vec<Value> {
        ui.editor
            .run_tool("read_document", json!({"document": SCENERY}))
            .ok()
            .and_then(|d| d["value"]["objects"].as_array().cloned())
            .unwrap_or_default()
    };
    let had = objects(ui);
    hover(ui);
    ui.frames(10);
    let ghosts: Vec<[f64; 2]> = brush(ui)["scatterPieces"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|p| Some([p[0].as_f64()?, p[1].as_f64()?]))
        .collect();
    ui.check(
        !ghosts.is_empty(),
        "hovering shows the pieces a click would lay",
    );
    let _ = ui.shoot("editor-ui-brush-preview-scatter");
    ui.click_at(view, PointerButton::Primary);
    ui.settle();
    let laid: Vec<[f64; 2]> = objects(ui)
        .iter()
        .skip(had.len())
        .filter_map(|o| Some([o["x"].as_f64()?, o["z"].as_f64()?]))
        .collect();
    let same = laid.len() == ghosts.len()
        && laid
            .iter()
            .zip(&ghosts)
            .all(|(a, b)| (a[0] - b[0]).abs() < 1e-3 && (a[1] - b[1]).abs() < 1e-3);
    ui.check(same, "the click lays exactly the pieces its preview showed");
    undo_all(ui, 3);
    ui.click("Even");

    ui.flow("brushes: pictures in the pickers");
    ui.click("Map");
    ui.settle();
    let atmosphere = ui.field(|w| w.role == "ComboBox" && w.label == "Atmosphere");
    ui.check(atmosphere.is_some(), "the atmosphere picker shows");
    let _ = ui.shoot("editor-ui-panel-map");
    ui.click("Layout");
    ui.settle();
    ui.click("Outlines");
    ui.settle();
    ui.check(
        ["Ground", "Rock", "Void", "Water"]
            .iter()
            .all(|k| ui.find(k).is_some_and(|w| w.role == "Button")),
        "an outline's kinds are tiles",
    );
    let _ = ui.shoot("editor-ui-panel-outlines");
    ui.click("Ramps");
    ui.settle();
    ui.check(
        ui.find("Straight").is_some() && ui.find("Natural").is_some(),
        "a ramp's edges are pictures",
    );
    let _ = ui.shoot("editor-ui-panel-ramps");
    ui.click("Terrain");
    ui.frames(6);
}

/// The Patch tool (D169) on Patch Bench: the tool by Shift U and its labelled controls, a
/// stroke that makes one patch of tagged scenery, ground details and soil, Reroll making
/// it again, a density through `map_patch` making it fuller, Delete taking everything it
/// made in one step, and undo back to the map as it was.
pub(super) fn patch_flows(ui: &mut Ui) {
    use egui::{Key, Modifiers, PointerButton, pos2, vec2};
    use serde_json::{Value, json};
    const ROOT: &str = "maps/test/test-patches.utcm";
    // Open low ground between the pond and the forest-floor frame.
    const AT: [f32; 2] = [204.0, 208.0];
    ui.flow("patch: open patch bench");
    ui.editor.select(canopy_editor::Kind::Maps);
    ui.settle();
    load_map(ui, "Test Patches", "Test Patches");
    ui.frames(30);
    let read = |ui: &mut Ui, file: &str, list: &str| -> Vec<Value> {
        ui.editor
            .run_tool(
                "read_document",
                json!({"document": format!("{ROOT}/{file}")}),
            )
            .ok()
            .and_then(|d| d["value"][list].as_array().cloned())
            .unwrap_or_default()
    };
    let ids = |ui: &mut Ui| -> Vec<String> {
        ui.editor
            .run_tool("map_patch", json!({"map": "test-patches", "op": "list"}))
            .ok()
            .and_then(|l| l["patches"].as_array().cloned())
            .unwrap_or_default()
            .iter()
            .filter_map(|p| p["id"].as_str().map(str::to_owned))
            .collect()
    };
    let of = |items: &[Value], id: &str| -> Vec<Value> {
        items
            .iter()
            .filter(|o| o["patch"].as_str() == Some(id))
            .cloned()
            .collect()
    };
    let original = read(ui, "scenery.json", "objects");
    let had = ids(ui);
    let view = pos2(900.0, 520.0);

    ui.flow("patch: the tool");
    ui.send(vec![egui::Event::PointerMoved(view)]);
    ui.key(Key::U, Modifiers::SHIFT);
    ui.frames(30);
    ui.check(on(ui, "Patch"), "Shift U picks Patch");
    let shown = on(ui, "Detail") && ui.editor.map_view() == Some("generated");
    ui.check(shown, "the Patch tool shows its mode's dressed world");
    ui.check(
        ["Size", "Density"].iter().all(|l| ui.find(l).is_some()),
        "its sliders are labelled",
    );
    ui.check(
        ["Forest grove", "Leaf litter"]
            .iter()
            .all(|s| ui.find(s).is_some()),
        "the panel offers the recipes",
    );
    ui.click("Forest grove");
    ui.editor.set_map_camera(AT, 60.0, 0.0, 0.9);
    ui.settle();
    let from = ui.editor.map_screen_point([AT[0] - 10.0, 3.0, AT[1]]);
    let to = ui.editor.map_screen_point([AT[0] + 10.0, 3.0, AT[1] + 2.0]);
    let (from, to) = (
        from.unwrap_or(view - vec2(100.0, 0.0)),
        to.unwrap_or(view + vec2(100.0, 0.0)),
    );
    ui.drag(from, to, PointerButton::Primary);
    ui.settle();
    let id = ids(ui)
        .into_iter()
        .find(|i| !had.contains(i))
        .unwrap_or_default();
    ui.check(!id.is_empty(), "a stroke makes a new patch");
    let made = read(ui, "scenery.json", "objects");
    let pieces = of(&made, &id);
    ui.check(!pieces.is_empty(), "the patch lays scenery tagged with it");
    let ground = of(&read(ui, "details.json", "details"), &id);
    ui.check(!ground.is_empty(), "and its soft ground details");
    ui.check(
        made.iter()
            .filter(|o| o["patch"].as_str() != Some(id.as_str()))
            .eq(original.iter()),
        "the map's other scenery is untouched",
    );
    ui.check(
        ["Reroll", "Delete", "New patch"]
            .iter()
            .all(|s| ui.find(s).is_some()),
        "the new patch is held, with Reroll, Delete and New patch",
    );
    ui.frames(10);
    ui.settle();
    ui.frames(10);
    let _ = ui.shoot("editor-ui-patch");

    ui.flow("patch: made again");
    click_in_panel(ui, "Reroll");
    ui.settle();
    let rerolled = of(&read(ui, "scenery.json", "objects"), &id);
    ui.check(
        !rerolled.is_empty() && rerolled != pieces,
        "Reroll makes the patch again from another seed",
    );
    let fuller = ui.editor.run_tool(
        "map_patch",
        json!({"map": "test-patches", "op": "edit", "id": id, "density": 2.0}),
    );
    ui.settle();
    let now = of(&read(ui, "scenery.json", "objects"), &id).len();
    ui.check(
        fuller.is_ok() && now > rerolled.len(),
        "a higher density makes it fuller",
    );

    ui.flow("patch: deleted whole");
    ui.send(vec![egui::Event::PointerMoved(view)]);
    ui.key(Key::Delete, Modifiers::NONE);
    ui.settle();
    let after = read(ui, "scenery.json", "objects");
    let gone = !ids(ui).contains(&id);
    ui.check(
        after == original && gone,
        "Delete takes the patch and everything it made",
    );
    undo_all(ui, 6);
    let back = read(ui, "scenery.json", "objects") == original && unsaved(ui) == 0;
    ui.check(back, "undo takes every step back");
    ui.click("Terrain");
    ui.frames(6);
}

/// A stand-in for an outside texture set, made from one of the package's own ground
/// textures (never a downloaded one) and named as Poliigon names its maps: colour,
/// OpenGL normal, roughness and displacement, in a folder of its own under `user`.
pub(super) fn ground_standin(scratch: &Path, user: &Path) -> Result<PathBuf> {
    use std::io::Read;
    let tile = |path: PathBuf| -> Result<(Vec<u8>, u32)> {
        let mut raw = Vec::new();
        flate2::read::GzDecoder::new(std::fs::File::open(&path)?).read_to_end(&mut raw)?;
        let side = ((raw.len() / 4) as f64).sqrt() as u32;
        Ok((raw, side))
    };
    let terrain = scratch.join("assets/terrain");
    let (albedo, side) = tile(terrain.join("forest-soil-37-moss-ground/data.bin"))?;
    let (normal, _) = tile(terrain.join("forest-soil-37-moss-ground-normal/data.bin"))?;
    let folder = user.join("GroundStandin001");
    std::fs::create_dir_all(&folder)?;
    let pick = |data: &[u8], f: &dyn Fn(&[u8]) -> Vec<u8>| -> Vec<u8> {
        data.chunks_exact(4).flat_map(f).collect()
    };
    let rgb = |name: &str, bytes: Vec<u8>| -> Result<()> {
        image::RgbImage::from_raw(side, side, bytes)
            .context("rgb")?
            .save(folder.join(name))?;
        Ok(())
    };
    let gray = |name: &str, bytes: Vec<u8>| -> Result<()> {
        image::GrayImage::from_raw(side, side, bytes)
            .context("gray")?
            .save(folder.join(name))?;
        Ok(())
    };
    rgb(
        "GroundStandin001_COL_VAR1_1K.png",
        pick(&albedo, &|p| p[..3].to_vec()),
    )?;
    gray(
        "GroundStandin001_ROUGH_1K.png",
        pick(&albedo, &|p| vec![p[3]]),
    )?;
    gray(
        "GroundStandin001_DISP_1K.png",
        pick(&normal, &|p| vec![p[3]]),
    )?;
    // OpenGL's green points up the picture: the other way from the terrain's tiles.
    rgb(
        "GroundStandin001_NRM_1K.png",
        pick(&normal, &|p| vec![p[0], 255 - p[1], p[2]]),
    )?;
    Ok(folder)
}

/// Ground textures (D171) on Mushroom Grove: the window from the Ground tool, the soil's
/// scale typed twice and seen at once without a new world, undo and redo, an outside
/// texture from a folder shown in the soil's place (nothing written), Keep's licence
/// warning (cancelled: the scratch package's assets are the repository's), and the soil
/// replaced by another of the package's ground textures on the same painted cells.
pub(super) fn ground_flows(ui: &mut Ui, scratch: &Path) {
    use egui::{Key, Modifiers, PointerButton, pos2};
    use serde_json::{Value, json};
    const BIOME: &str = "landscape/biomes/wood-grave.json";
    ui.flow("ground textures: open Mushroom Grove");
    ui.editor.select(canopy_editor::Kind::Maps);
    ui.settle();
    load_map(ui, "Test Movement", "Test Movement");
    ui.frames(10);
    let soil = |ui: &mut Ui, field: &str| -> Value {
        ui.editor
            .run_tool("read_document", json!({"document": BIOME}))
            .ok()
            .map(|d| d["value"]["terrain"]["soil"][field].clone())
            .unwrap_or(Value::Null)
    };
    let tiling = |ui: &mut Ui| soil(ui, "tiling").as_f64().unwrap_or(0.0);
    let original = tiling(ui);
    let view = pos2(690.0, 560.0);

    ui.flow("ground textures: the window");
    ui.send(vec![egui::Event::PointerMoved(view)]);
    ui.key(Key::D, Modifiers::NONE);
    ui.frames(2);
    click_in_panel(ui, "Ground textures");
    ui.settle();
    ui.check(
        ["Soil scale", "Grass scale", "Rock scale", "Extra 1 scale"]
            .iter()
            .all(|l| ui.find(l).is_some()),
        "the window lists the biome's layers with their scales",
    );
    ui.check(
        ["Soil tint", "Dirt blend", "Extra 1 breakup"]
            .iter()
            .all(|l| ui.find(l).is_some()),
        "and their tints and blend settings, labelled",
    );
    let shown = on(ui, "Detail") && ui.editor.map_view() == Some("generated");
    ui.check(shown, "the window turns to Detail's dressed world");
    // Open ground in the middle of the map, where the base soil shows unpainted.
    ui.editor.set_map_camera([416.0, 456.0], 116.0, 0.0, 0.98);
    ui.click("Game view");
    ui.settle();
    ui.frames(20);
    let _ = ui.shoot("editor-ui-ground-window");

    ui.flow("ground textures: the soil's scale");
    // The slider's typed value sits beside it on its row.
    let typed = |ui: &mut Ui, metres: &str| {
        let Some(slider) = ui.find("Soil scale") else {
            ui.check(false, "the soil's scale has a slider");
            return;
        };
        let y = slider.rect.center().y;
        let field = ui.field(|w| {
            (w.role == "SpinButton" || w.role.contains("TextInput"))
                && (w.rect.center().y - y).abs() < 8.0
        });
        let Some(field) = field else {
            ui.check(false, "the soil's scale can be typed");
            return;
        };
        ui.click_at(field.rect.center(), PointerButton::Primary);
        ui.select_all();
        ui.type_text(metres);
        ui.key(Key::Enter, Modifiers::NONE);
    };
    typed(ui, "4");
    ui.frames(3);
    let ok = (tiling(ui) - 12.5 / 4.0).abs() < 1e-3;
    ui.check(ok, "a typed scale of 4 m sets the soil's tiling to 3.125");
    ui.check(
        !ui.editor.map_building(),
        "the scale shows without a new world",
    );
    ui.frames(10);
    let _ = ui.shoot("editor-ui-ground-soil-4m");
    // Typing again moments later would fold into the same undo step.
    ui.editor.pass_time(1.6);
    typed(ui, "40");
    ui.frames(3);
    let ok = (tiling(ui) - 12.5 / 40.0).abs() < 1e-3;
    ui.check(ok, "a typed scale of 40 m sets the soil's tiling to 0.3125");
    ui.frames(10);
    let _ = ui.shoot("editor-ui-ground-soil-40m");

    ui.flow("ground textures: undo and redo");
    ui.send(vec![egui::Event::PointerMoved(view)]);
    ui.key(Key::Z, Modifiers::COMMAND);
    ui.frames(3);
    let ok = (tiling(ui) - 12.5 / 4.0).abs() < 1e-3;
    ui.check(ok, "undo takes the second scale back");
    ui.key(Key::Z, Modifiers::COMMAND | Modifiers::SHIFT);
    ui.frames(3);
    let ok = (tiling(ui) - 12.5 / 40.0).abs() < 1e-3;
    ui.check(ok, "redo brings it again");
    undo_all(ui, 4);
    let ok = (tiling(ui) - original).abs() < 1e-9 && unsaved(ui) == 0;
    ui.check(ok, "undo takes every scale back");

    ui.flow("ground textures: an outside texture");
    let folder = match ground_standin(scratch, &scratch.with_file_name("ground-standin")) {
        Ok(folder) => folder,
        Err(error) => {
            ui.check(false, &format!("the stand-in texture is made: {error}"));
            return;
        }
    };
    let assets_before = std::fs::read_dir(scratch.join("assets/terrain"))
        .map(|d| d.count())
        .unwrap_or(0);
    ui.type_into("Folder or files on disk", &folder.display().to_string());
    ui.click("Load texture");
    let start = Instant::now();
    while !ui.shows("Soil shows an outside texture") && start.elapsed() < Duration::from_secs(60) {
        ui.frames(1);
    }
    ui.check(
        ui.shows("Soil shows an outside texture"),
        "the folder's maps show in the soil's place, marked",
    );
    ui.check(
        ui.shows("albedo, normal (OpenGL), roughness, height"),
        "its colour, OpenGL normal, roughness and height are found by their names",
    );
    ui.check(
        unsaved(ui) == 0
            && std::fs::read_dir(scratch.join("assets/terrain")).map_or(0, |d| d.count())
                == assets_before,
        "nothing is edited or written",
    );
    ui.settle();
    ui.frames(20);
    let _ = ui.shoot("editor-ui-ground-outside");

    ui.flow("ground textures: keep asks first");
    ui.click("Keep Soil as asset");
    ui.frames(2);
    ui.check(
        ui.shows("licence allows it"),
        "Keep warns that the licence must allow it",
    );
    ui.check(
        ui.find("Keep texture").is_some_and(|w| !w.enabled),
        "and keeps nothing without a licence",
    );
    ui.click("Cancel");
    ui.frames(2);
    ui.check(!ui.shows("licence allows it"), "Cancel keeps nothing");
    ui.click("Remove outside Soil");
    ui.frames(4);
    ui.check(
        !ui.shows("Soil shows an outside texture"),
        "Remove shows the soil's own texture again",
    );

    ui.flow("ground textures: replace from the library");
    ui.click("Replace Soil");
    ui.frames(2);
    // The menu lists the library by name in a scroll area of its own: wheel down it till
    // the texture shows (a layer's own description names it too, outside the menu).
    const LEAF_LITTER: &str = "Forest soil 36 leaf litter";
    let item = |ui: &Ui| {
        ui.widgets()
            .iter()
            .find(|w| w.role == "Button" && w.label == LEAF_LITTER)
            .cloned()
    };
    for _ in 0..16 {
        if item(ui).is_some() {
            break;
        }
        let Some(first) = ui
            .widgets()
            .iter()
            .find(|w| w.role == "Button" && w.label.starts_with("Forest soil"))
            .cloned()
        else {
            break;
        };
        ui.send(vec![
            egui::Event::PointerMoved(first.rect.center()),
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0.0, -120.0),
                phase: egui::TouchPhase::Move,
                modifiers: Modifiers::NONE,
            },
        ]);
        ui.frames(6);
    }
    match item(ui) {
        Some(button) => ui.click_at(button.rect.center(), PointerButton::Primary),
        None => {
            ui.check(false, "the Replace menu lists Forest soil 36");
        }
    }
    ui.frames(3);
    let ok = soil(ui, "albedo") == json!("asset.terrain.forest-soil-36-leaf-litter")
        && soil(ui, "normal") == json!("asset.terrain.forest-soil-36-leaf-litter-normal");
    ui.check(ok, "Replace points the soil at another ground texture");
    ui.check(
        !ui.editor.map_building(),
        "the painted ground shows it without a new world",
    );
    ui.frames(20);
    let _ = ui.shoot("editor-ui-ground-replaced");
    undo_all(ui, 3);
    let ok = soil(ui, "albedo") == json!("asset.terrain.forest-soil-31-reference-earth");
    ui.check(ok, "undo takes the replacement back");
    ui.click("Close");
    ui.frames(2);
    ui.check(!ui.shows("Soil scale"), "Close closes the window");
    let _ = std::fs::remove_dir_all(&folder);
    ui.click("Terrain");
    ui.frames(6);
}
