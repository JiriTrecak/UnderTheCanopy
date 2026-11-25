//! The map editor by hand: opening maps, the blocks and their tools, its MCP tools, hills
//! and ramps.

use super::*;

/// The block editor: its tools by click and key, the views, placing, selecting and
/// deleting, the map's settings, and a new map.
pub(super) fn map_flows(ui: &mut Ui) {
    use egui::{Key, Modifiers, PointerButton, pos2};
    ui.flow("open a map");
    ui.click("Maps");
    ui.settle();
    ui.check(
        !ui.widgets()
            .iter()
            .any(|w| w.placeholder.contains("Search maps"))
            && ui.find("Load").is_some(),
        "the Maps editor has no library panel, a Load button instead",
    );
    ui.click("Load");
    ui.settle();
    ui.check(ui.shows("Load a map"), "Load opens the maps' library");
    ui.check(
        ui.find("Import StarCraft II map…").is_some() && ui.find("Plus").is_some(),
        "the dialog holds the library's New map and import",
    );
    let _ = ui.shoot("editor-ui-load-dialog");
    ui.click("test");
    ui.settle();
    ui.type_into("Search maps", "Test Match");
    ui.settle();
    ui.click("Test Match");
    ui.settle();
    ui.frames(20);
    ui.check(!ui.shows("Load a map"), "picking a map closes the dialog");
    ui.check(ui.shows("Test Match"), "the map opens");
    let view = pos2(690.0, 560.0);

    ui.flow("rename in the header");
    let name = |ui: &Ui| {
        ui.widgets()
            .iter()
            .find(|w| w.role.contains("TextInput") && w.placeholder == "Map name")
            .map(|w| w.value.clone())
    };
    ui.check(
        name(ui).as_deref() == Some("Test Match"),
        "the header holds the map's name",
    );
    let _ = ui.shoot("editor-ui-header");
    if ui.type_into("Map name", "") {
        ui.select_all();
        ui.type_text("Test Matches");
        ui.key(Key::Escape, Modifiers::NONE);
        ui.settle();
        ui.check(
            name(ui).as_deref() == Some("Test Match") && unsaved(ui) == 0,
            "Esc gives a typed name up",
        );
    }
    if ui.type_into("Map name", "") {
        ui.select_all();
        ui.type_text("Test Matches");
        ui.key(Key::Enter, Modifiers::NONE);
        ui.settle();
        ui.check(
            name(ui).as_deref() == Some("Test Matches") && unsaved(ui) == 1,
            "Enter renames the map, as an edit",
        );
        ui.check(
            ui.find("Undo").is_some_and(|w| w.enabled),
            "the rename can be undone",
        );
        ui.click("Undo");
        ui.settle();
        ui.check(
            name(ui).as_deref() == Some("Test Match") && unsaved(ui) == 0,
            "undo gives the old name back",
        );
    }

    ui.flow("toolbar");
    for mode in ["Layout", "Terrain", "Detail"] {
        ui.check(
            ui.find(mode).is_some(),
            &format!("the view's bar has {mode}"),
        );
    }
    ui.check(on(ui, "Terrain"), "a map opens in Terrain");
    for category in [
        "Select", "Levels", "Edges", "Sculpt", "Kinds", "Water", "Map", "Debug",
    ] {
        ui.check(
            ui.find(category).is_some(),
            &format!("Terrain's toolbar has {category}"),
        );
    }
    ui.check(
        ui.find("Doodads").is_none() && ui.find("Outlines").is_none(),
        "Terrain's toolbar holds its own tools only",
    );
    ui.check(on(ui, "Select"), "Select is the first tool");
    let shots = [
        ("Select", "editor-ui-category-select"),
        ("Levels", "editor-ui-category-terrain"),
        ("Map", "editor-ui-category-map"),
        ("Debug", "editor-ui-category-debug"),
    ];
    for (category, shot) in shots {
        ui.click(category);
        ui.settle();
        ui.check(on(ui, category), &format!("a click picks {category}"));
        let _ = ui.shoot(shot);
    }
    ui.click("Detail");
    ui.settle();
    let shown = on(ui, "Detail")
        && ui.editor.map_view() == Some("generated")
        && ui.find("Levels").is_none();
    ui.check(shown, "Detail shows the generated world with its own tools");
    let shots = [
        ("Ground", "editor-ui-category-ground"),
        ("Foliage", "editor-ui-category-foliage"),
        ("Doodads", "editor-ui-category-doodads"),
    ];
    for (category, shot) in shots {
        ui.click(category);
        ui.settle();
        ui.check(on(ui, category), &format!("a click picks {category}"));
        let _ = ui.shoot(shot);
    }
    ui.click("Terrain");
    ui.settle();
    let blocks = on(ui, "Terrain") && ui.editor.map_view() == Some("blocks");
    ui.check(blocks, "Terrain shows the blocks again");
    ui.click("Levels");
    ui.click("Raise");
    ui.check(on(ui, "Raise"), "the panel picks Raise");
    ui.drag(view, view + egui::vec2(60.0, 40.0), PointerButton::Primary);
    ui.settle();
    ui.check(unsaved(ui) > 0, "a raise drag edits the blocks");
    undo_all(ui, 5);
    ui.check(unsaved(ui) == 0, "undo takes the raise back");

    ui.flow("keys");
    for (key, modifiers, shown) in [
        (Key::W, Modifiers::NONE, "Level"),
        (Key::R, Modifiers::NONE, "Ramp"),
        (Key::T, Modifiers::NONE, "Cut"),
        (Key::O, Modifiers::NONE, "Round"),
        (Key::J, Modifiers::NONE, "Slope"),
        (Key::K, Modifiers::NONE, "Sculpt"),
        (Key::C, Modifiers::NONE, "Cell by cell"),
        (Key::C, Modifiers::SHIFT, "Whole blocks"),
        (Key::D, Modifiers::NONE, "Soil"),
        (Key::F, Modifiers::NONE, "Cliff face"),
        (Key::A, Modifiers::NONE, "Grass"),
        (Key::P, Modifiers::NONE, "Gameplay"),
        (Key::Num5, Modifiers::NONE, "Map"),
        (Key::Num6, Modifiers::NONE, "Debug"),
        (Key::F1, Modifiers::NONE, "Layout"),
        (Key::S, Modifiers::SHIFT, "Measure"),
        (Key::Num4, Modifiers::NONE, "Ramps"),
        (Key::F2, Modifiers::NONE, "Terrain"),
        (Key::Num2, Modifiers::NONE, "Levels"),
        (Key::Z, Modifiers::NONE, "Raise"),
        (Key::S, Modifiers::NONE, "Select"),
    ] {
        ui.send(vec![egui::Event::PointerMoved(view)]);
        ui.key(key, modifiers);
        ui.check(on(ui, shown), &format!("{key:?} picks {shown}"));
    }

    ui.flow("kinds and water");
    ui.click("Terrain");
    ui.click("Kinds");
    ui.click("Whole blocks");
    ui.check(
        ui.find("Rock").is_some() && ui.find("Shallow water").is_none(),
        "Kinds lays the ground's kinds",
    );
    ui.click("Rock");
    ui.check(on(ui, "Rock"), "a tile picks the kind");
    ui.drag(view, view + egui::vec2(40.0, 40.0), PointerButton::Primary);
    ui.settle();
    ui.check(unsaved(ui) > 0, "a kinds drag edits the blocks");
    undo_all(ui, 5);
    ui.click("Water");
    ui.check(
        ui.find("Shallow water").is_some() && ui.find("Ice").is_some() && ui.find("Rock").is_none(),
        "Water lays water and ice",
    );

    ui.flow("galleries");
    let _ = ui.shoot("editor-ui-gallery-water-kinds");
    ui.click("Kinds");
    ui.settle();
    let _ = ui.shoot("editor-ui-gallery-kinds");
    // By key: the Kinds gallery has a tile named Ground.
    ui.send(vec![egui::Event::PointerMoved(view)]);
    ui.key(Key::D, Modifiers::NONE);
    ui.settle();
    // The brush's size in metres (D188) heads the panel, the soils below it.
    let brush = ui.find("Size").map(|w| w.rect.top());
    let soil = ui
        .widgets()
        .iter()
        .find(|w| w.role == "Button" && w.label == "Ancient grass")
        .map(|w| w.rect.top());
    ui.check(
        matches!((brush, soil), (Some(b), Some(s)) if b < s),
        "the brush comes before the soils' gallery",
    );
    let _ = ui.shoot("editor-ui-gallery-soil");
    ui.send(vec![egui::Event::PointerMoved(view)]);
    ui.key(Key::F, Modifiers::NONE);
    ui.settle();
    let _ = ui.shoot("editor-ui-gallery-faces");
    ui.send(vec![egui::Event::PointerMoved(view)]);
    ui.key(Key::A, Modifiers::NONE);
    ui.settle();
    ui.check(
        ui.find("Moss grass").is_some(),
        "Grass shows its kinds as tiles",
    );
    let _ = ui.shoot("editor-ui-gallery-grass");
    ui.click("Map");
    ui.settle();
    if open_dropdown(ui, "Water") {
        ui.check(
            ui.shows("The biome's own") && ui.shows("Enchanted Forest water"),
            "the map's water is a gallery of the water profiles",
        );
        let _ = ui.shoot("editor-ui-gallery-water");
        ui.escape();
    }
    ui.click("Terrain");
    ui.settle();

    ui.flow("slope");
    ui.click("Edges");
    ui.click("Slope");
    ui.settle();
    ui.check(
        ui.find("Make hill").is_none()
            && ui.find("Rebuild hills").is_none()
            && ui.find("blocks each side").is_none(),
        "Slope only clears old hills",
    );
    ui.check(
        ui.shows("New hills: Ramp"),
        "Slope points to Ramp's natural edges",
    );
    hill_removal_flows(ui);
    ramp_flows(ui);
    curve_outline_flows(ui);
    layout_flows(ui);
    curve_tool_flows(ui);
    mcp_map_flows(ui);

    ui.flow("views");
    ui.click("Terrain");
    ui.settle();
    ui.check(
        ui.find("Blocks").is_none() && ui.find("Generated").is_none(),
        "the modes pick the view: no Blocks or Generated switch",
    );
    ui.click("Debug");
    ui.click("Pathing");
    ui.frames(10);
    ui.check(on(ui, "Pathing"), "Pathing shows");
    ui.send(vec![egui::Event::PointerMoved(view)]);
    ui.key(Key::H, Modifiers::NONE);
    ui.frames(4);
    let back = ui.editor.map_view() == Some("blocks");
    ui.check(back, "H takes Pathing off, back to Terrain's blocks");
    ui.click("Keep detail");
    ui.frames(10);
    let split = on(ui, "Keep detail") && ui.editor.map_view() == Some("split");
    ui.check(
        split,
        "Keep detail shows the detailed world beside the blocks",
    );
    let _ = ui.shoot("editor-ui-keep-detail");
    ui.send(vec![egui::Event::PointerMoved(view)]);
    ui.key(Key::V, Modifiers::NONE);
    ui.frames(4);
    let off = !on(ui, "Keep detail") && ui.editor.map_view() == Some("blocks");
    ui.check(off, "V takes it off again");
    ui.click("Detail");
    ui.settle();
    let detail = ui.find("Keep detail").is_none() && ui.editor.map_view() == Some("generated");
    ui.check(
        detail,
        "Detail shows the detailed world, with no Keep detail",
    );
    ui.click("Terrain");
    ui.settle();
    let terrain = ui.editor.map_view() == Some("blocks");
    ui.check(terrain, "back to the blocks");

    ui.flow("place");
    // P: Gameplay's placing, in Detail (the view kept).
    ui.send(vec![egui::Event::PointerMoved(view)]);
    ui.key(Key::P, Modifiers::NONE);
    ui.settle();
    let gameplay =
        on(ui, "Detail") && on(ui, "Gameplay") && ui.editor.map_view() == Some("generated");
    ui.check(gameplay, "P picks Gameplay in Detail, its world shown");
    if open_dropdown(ui, "Category") {
        ui.check(
            ui.shows("Starts") && ui.shows("Breakables") && ui.shows("Camps"),
            "Gameplay's categories are a dropdown of what plays",
        );
        ui.escape();
    }
    ui.check(
        ui.find("Starts").is_none_or(|w| w.role == "ComboBox") && ui.find("Main base P1").is_some(),
        "the chosen category is a gallery under its dropdown",
    );
    choose(ui, "Category", "Camps");
    ui.check(
        !ui.shows("easy camp") && {
            let edge = ui.rig.size[0] as f32 / ui.rig.scale - 340.0;
            ui.widgets()
                .iter()
                .filter(|w| w.role == "Button" && w.rect.left() > edge)
                .count()
                >= 6
        },
        "camps are a gallery of the content's camps, not three strengths",
    );
    let _ = ui.shoot("editor-ui-camps");
    choose(ui, "Category", "Buildings");
    choose(ui, "Group", "Ants");
    let spire = ui.find("Acid Spire");
    ui.check(spire.is_some(), "the catalog lists a race's buildings");
    ui.click("Acid Spire");
    ui.settle();
    let _ = ui.shoot("editor-ui-place-gallery");
    ui.click("Scenery");
    ui.settle();
    if open_dropdown(ui, "Group") {
        ui.check(
            !ui.shows("Plants and trees") && ui.shows("Landmarks"),
            "Scenery holds the scenery but its plants",
        );
        ui.escape();
    }
    let _ = ui.shoot("editor-ui-scenery-gallery");
    ui.click("Foliage");
    ui.click("Plants");
    ui.settle();
    ui.check(
        on(ui, "Plants") && !ui.shows("Landmarks"),
        "Plants holds the foliage alone",
    );
    let _ = ui.shoot("editor-ui-plants-gallery");
    ui.click("Doodads");
    ui.click("Gameplay");
    ui.settle();
    let spot = pos2(1000.0, 820.0);
    ui.send(vec![egui::Event::PointerMoved(spot)]);
    ui.frames(4);
    ui.click_at(spot, PointerButton::Primary);
    ui.settle();
    let placed = unsaved(ui) > 0;
    ui.check(
        placed || ui.shows("may not stand") || ui.shows("cannot"),
        "a click places it, or says why not",
    );
    undo_all(ui, 3);

    ui.flow("select and delete");
    ui.click("Select");
    // The main base's hall in the view's upper middle (D167: a base is picked whole).
    let hall = pos2(1030.0, 250.0);
    ui.send(vec![egui::Event::PointerMoved(hall)]);
    ui.frames(2);
    ui.click_at(hall, PointerButton::Primary);
    ui.settle();
    let selected = ui.shows("selected") || ui.shows("Delete");
    ui.check(selected, "a box selects what lies in it");
    ui.send(vec![egui::Event::PointerMoved(view)]);
    ui.key(Key::Delete, Modifiers::NONE);
    ui.settle();
    ui.check(unsaved(ui) > 0, "Delete removes the selection");
    undo_all(ui, 3);
    ui.check(unsaved(ui) == 0, "undo brings it back");
    ui.escape();

    ui.flow("turn with Q and E");
    ui.drag(
        pos2(1550.0, 1000.0),
        pos2(200.0, 160.0),
        PointerButton::Primary,
    );
    ui.settle();
    ui.send(vec![egui::Event::PointerMoved(view)]);
    // A base turns its fruit round its hall (D167), or says why not beside the pointer.
    ui.key(Key::E, Modifiers::NONE);
    ui.settle();
    let _ = ui.shoot("editor-ui-turn-buildings");
    undo_all(ui, 3);
    ui.check(unsaved(ui) == 0, "undo takes any turn back");
    ui.escape();

    ui.flow("map settings");
    ui.click("Map");
    ui.settle();
    ui.check(
        ui.find("Atmosphere").is_some() && ui.find("Point").is_some(),
        "Map's panel holds the atmosphere and symmetry",
    );
    ui.click("Fireflies");
    ui.settle();
    ui.check(unsaved(ui) > 0, "the weather is an edit");
    ui.check(
        ui.find("Fireflies").is_some_and(|w| w.on),
        "the weather shows chosen",
    );
    ui.click("Dusk");
    ui.settle();
    ui.click("Small");
    ui.settle();
    ui.check(
        ui.shows("(now 256)"),
        "a size preset shows the new size before it applies",
    );
    ui.click("Apply");
    ui.settle();
    ui.frames(10);
    ui.check(
        ui.shows("160 cells") && !ui.shows("(now"),
        "Apply resizes the map",
    );
    undo_all(ui, 6);
    ui.check(ui.shows("256 cells"), "undo restores the size");
    click_in_panel(ui, "Point");
    ui.check(on(ui, "Point"), "symmetry is set in the panel");
    click_in_panel(ui, "Off");

    ui.flow("mission script");
    let script = |ui: &Ui| {
        ui.widgets()
            .iter()
            .find(|w| w.role.contains("TextInput") && w.placeholder == "Mission script")
            .cloned()
    };
    if click_in_panel(ui, "Lua") {
        ui.settle();
        ui.check(unsaved(ui) > 0, "Lua makes a script for a map without one");
        ui.frames(4);
        match script(ui) {
            Some(field) => {
                ui.click_at(field.rect.center(), PointerButton::Primary);
                ui.type_text("-- the ui check");
                ui.settle();
                ui.check(
                    script(ui).is_some_and(|w| w.value.contains("the ui check")),
                    "typing edits the script",
                );
                let _ = ui.shoot("editor-ui-script");
                ui.click("Close");
                ui.settle();
                ui.check(script(ui).is_none(), "Close closes the script");
            }
            None => {
                ui.check(false, "the script opens");
            }
        }
        undo_all(ui, 6);
        ui.check(unsaved(ui) == 0, "undo takes the script away");
    }
    ui.click("Select");

    ui.flow("new map");
    ui.click("Load");
    ui.settle();
    ui.click("Plus");
    ui.settle();
    ui.check(ui.shows("New map"), "the new map dialog opens");
    if ui.type_into("amber-falls", "ui-test-map") {
        ui.click("Create");
        ui.settle();
        ui.frames(10);
        ui.check(
            ui.shows("ui-test-map") || ui.shows("Ui Test Map"),
            "the new map opens",
        );
        undo_all(ui, 3);
        ui.check(
            !ui.shows("ui-test-map"),
            "undo takes the new map away, its tab too",
        );
    }
}

/// MCP's map tools on a new map, as an agent authoring one uses them: create_map lays two
/// main bases (D167); map_place over an older map's start of the same player replaces it;
/// map_paint lists and paints the soils (D188); map_info gives Layout's readouts; and
/// map_picture draws the map. Every step is undone again.
pub(super) fn mcp_map_flows(ui: &mut Ui) {
    use serde_json::json;
    const MAP: &str = "mcp-test-map";
    ui.flow("mcp: a new map's bases, paint and readouts");
    let mut steps = 0;
    let made = ui.editor.run_tool(
        "create_map",
        json!({"id": MAP, "size": 128, "folder": "test"}),
    );
    ui.check(made.is_ok(), "create_map makes a map");
    if made.is_err() {
        return;
    }
    steps += 1;
    // Shown, as an agent's map is, so its world is built after each change.
    let was = ui.editor.active_document();
    ui.editor
        .open_document(&format!("maps/test/{MAP}.utcm/map.json"));
    ui.settle();
    let info = |ui: &mut Ui| {
        ui.editor
            .run_tool("map_info", json!({"map": MAP}))
            .unwrap_or_default()
    };
    let count = |v: &serde_json::Value| v.as_array().map_or(0, Vec::len);
    let first = info(ui);
    ui.check(
        count(&first["bases"]) == 2 && count(&first["starts"]) == 2,
        "a new map has two main bases, as map_place lays them",
    );
    ui.check(
        count(&first["readouts"]["walks"]) == 1
            && first["readouts"]["walks"][0]["metres"].is_number()
            && first["readouts"]["narrowCells"].is_number(),
        "map_info gives Layout's readouts: narrow passages and the walk between the starts",
    );
    // An older map: starts without bases.
    let document = format!("maps/test/{MAP}.utcm/map.json");
    let start = |player: u8, at: f64| json!({"player": player, "x": at, "z": at, "setup": "", "mainFort": format!("start.player.{player}/main-fort")});
    let older = ui.editor.run_tool(
        "edit",
        json!({"label": "Older starts", "commands": [
            {"op": "remove", "document": document, "pointer": "/bases"},
            {"op": "set", "document": document, "pointer": "/playerStarts",
             "value": [start(1, 48.5), start(2, 79.5)]},
        ]}),
    );
    ui.check(older.is_ok(), "the map is made an older one, with starts");
    steps += usize::from(older.is_ok());
    let placed = ui.editor.run_tool(
        "map_place",
        json!({"map": MAP, "kind": "main-base", "player": 1, "x": 44, "z": 44}),
    );
    steps += usize::from(placed.is_ok());
    let after = info(ui);
    ui.check(
        placed.is_ok_and(|a| a["replacedStart"] == json!(1))
            && count(&after["bases"]) == 1
            && count(&after["starts"]) == 2,
        "map_place's main base takes the place of the player's older start",
    );
    let soils = ui
        .editor
        .run_tool("map_paint", json!({"map": MAP, "op": "list"}))
        .unwrap_or_default();
    let layer = soils["soils"]
        .as_array()
        .and_then(|s| s.get(1))
        .map(|s| s["layer"].clone());
    ui.check(layer.is_some(), "map_paint lists the biome's soils");
    let painted = ui.editor.run_tool(
        "map_paint",
        json!({"map": MAP, "layer": layer, "points": [[60, 60], [70, 64]], "radius": 4}),
    );
    ui.check(
        painted
            .as_ref()
            .is_ok_and(|a| a["done"] == json!("Paint the ground")),
        "map_paint paints a soil as one step",
    );
    steps += usize::from(painted.is_ok());
    let picture = ui
        .editor
        .run_tool("map_picture", json!({"map": MAP}))
        .unwrap_or_default();
    ui.check(
        picture["png"].as_str().is_some_and(|p| p.len() > 100),
        "map_picture draws the map",
    );
    ui.settle();
    for _ in 0..steps {
        let _ = ui.editor.run_tool("undo", json!({}));
        ui.settle();
    }
    if let Some(document) = was {
        ui.editor.open_document(&document);
        ui.settle();
    }
    ui.check(
        !ui.editor.map_building(),
        "undone, the new map leaves nothing building",
    );
}

/// Slope's Remove hill on Test Match (D157; hills are ramps with natural edges now,
/// D160): an old hill made through MCP, the whole of it highlighted under the pointer, a
/// click levelling it flat as one step, undo bringing it back.
pub(super) fn hill_removal_flows(ui: &mut Ui) {
    use egui::{Key, Modifiers, PointerButton};
    use serde_json::json;
    const MAP: &str = "test-match";
    ui.flow("slope: a hill to remove");
    let blocks = |ui: &mut Ui, args: serde_json::Value| {
        let mut args = args;
        args["map"] = json!(MAP);
        ui.editor.run_tool("map_blocks", args)
    };
    // The plain (level 1), a plateau (level 2) west of x = 128, and a hill rising from
    // the plain onto it along the middle of its edge.
    let made = blocks(
        ui,
        json!({"op": "level", "from": [40, 40], "to": [215, 215], "level": 1}),
    )
    .and_then(|_| {
        blocks(
            ui,
            json!({"op": "level", "from": [40, 40], "to": [127, 160], "level": 2}),
        )
    })
    .and_then(|_| {
        blocks(
            ui,
            json!({"op": "slope", "points": [[128, 80], [128, 120]], "radius": 1, "mode": "rise"}),
        )
    });
    ui.check(made.is_ok(), "the hill is made through the tools");
    // Whether a hill lies at `at`: levelling it works, and is undone again.
    let hill_at = |ui: &mut Ui, at: [f32; 2]| {
        let there = blocks(ui, json!({"op": "unslope", "at": at}))
            .is_ok_and(|r| r.get("done").and_then(|d| d.as_str()) != Some("nothing changed"));
        if there {
            // Undo goes to the view under the pointer.
            ui.send(vec![egui::Event::PointerMoved(egui::pos2(690.0, 560.0))]);
            ui.key(Key::Z, Modifiers::COMMAND);
            ui.settle();
        }
        there
    };
    let foot = [134.0, 100.0];
    let there = hill_at(ui, foot);
    ui.check(there, "the hill is there");

    ui.flow("slope: remove hill");
    ui.click("Terrain");
    ui.click("Edges");
    ui.click("Slope");
    ui.check(
        ui.find("blocks each side").is_none()
            && ui.find("Make hill").is_none()
            && ui.find("Rebuild hills").is_none(),
        "Slope only clears old hills: no width, no Make hill, no Rebuild hills",
    );
    ui.editor.set_map_camera([128.0, 100.0], 70.0, 0.0, 0.8);
    ui.frames(10);
    let Some(p) = ui
        .editor
        .map_screen_point([foot[0], 5.0, foot[1]])
        .filter(|p| (300.0..1600.0).contains(&p.x) && (150.0..700.0).contains(&p.y))
    else {
        ui.check(false, "the hill is in view");
        return;
    };
    ui.send(vec![egui::Event::PointerMoved(p)]);
    ui.frames(4);
    ui.check(
        ui.shows("Levels the hill flat at level 1"),
        "over the hill the tool says what a click does",
    );
    let _ = ui.shoot("editor-ui-slope-remove-hover");
    ui.click_at(p, PointerButton::Primary);
    ui.settle();
    let gone = !hill_at(ui, foot) && !hill_at(ui, [130.0, 82.0]);
    ui.check(gone, "the whole hill is gone, not only where the click was");
    ui.send(vec![egui::Event::PointerMoved(p)]);
    ui.frames(4);
    let _ = ui.shoot("editor-ui-slope-removed");
    ui.send(vec![egui::Event::PointerMoved(p)]);
    ui.key(Key::Z, Modifiers::COMMAND);
    ui.settle();
    let back = hill_at(ui, foot);
    ui.check(back, "one undo brings the whole hill back");
    undo_all(ui, 8);
    ui.check(unsaved(ui) == 0, "undo takes the hill and the plateau back");
}

/// The Ramp tool (D160) on Test Match: a cliff and a diagonal cliff of cut blocks made
/// through the tools; the tool's size, cut and edges (R switching the edges); a ramp
/// locked onto each edge and laid by a click where it shows; a spot with no cliff refused
/// with its reason; Select picking a ramp by its ground, its panel widening it and making
/// its edges natural, one undo step each; Delete taking it away; undo bringing all back.
pub(super) fn ramp_flows(ui: &mut Ui) {
    use egui::{Key, Modifiers, PointerButton};
    use serde_json::json;
    const MAP: &str = "test-match";
    ui.flow("ramp: cliffs to lay ramps on");
    let blocks = |ui: &mut Ui, args: serde_json::Value| {
        let mut args = args;
        args["map"] = json!(MAP);
        ui.editor.run_tool("map_blocks", args)
    };
    // The plain (level 1); a plateau (level 2) west of x = 128; another north-west of
    // the diagonal x + z = 256, its corners cut so its edge runs straight.
    let made = blocks(
        ui,
        json!({"op": "level", "from": [40, 40], "to": [215, 215], "level": 1}),
    )
    .and_then(|_| {
        blocks(
            ui,
            json!({"op": "level", "from": [40, 40], "to": [127, 120], "level": 2}),
        )
    })
    .and_then(|_| {
        blocks(
            ui,
            json!({"op": "level", "fill": true, "level": 2,
                "points": [[40, 136], [120, 136], [40, 216]]}),
        )
    })
    .and_then(|_| {
        blocks(
            ui,
            json!({"op": "round", "fill": true,
                "points": [[36, 132], [128, 132], [36, 224]]}),
        )
    });
    ui.check(made.is_ok(), "the cliffs are made through the tools");
    // The map's ramps, through MCP's list.
    let ramps = |ui: &mut Ui| -> Vec<serde_json::Value> {
        ui.editor
            .run_tool("map_ramps", json!({"map": MAP, "op": "list"}))
            .ok()
            .and_then(|r| r["ramps"].as_array().cloned())
            .unwrap_or_default()
    };

    ui.flow("ramp: settings");
    ui.click("Terrain");
    ui.click("Edges");
    ui.click("Ramp");
    ui.settle();
    ui.check(
        ui.find("cells wide").is_some()
            && ui.find("cells long").is_some()
            && ui.find("cells cut in").is_some(),
        "Ramp's width, length and cut are labelled sliders",
    );
    ui.check(on(ui, "Straight"), "a ramp's edges start straight");
    // The camera close over each spot, the pointer on it (never over the tool strips).
    let hover = |ui: &mut Ui, at: [f32; 2], height: f32| -> Option<egui::Pos2> {
        ui.editor.set_map_camera(at, 60.0, 0.0, 0.8);
        ui.frames(10);
        let p = ui.editor.map_screen_point([at[0], height, at[1]])?;
        if !(300.0..1600.0).contains(&p.x) || !(150.0..700.0).contains(&p.y) {
            return None;
        }
        ui.send(vec![egui::Event::PointerMoved(p)]);
        ui.frames(4);
        Some(p)
    };

    ui.flow("ramp: an axis ramp");
    let axis = [134.0, 82.0];
    match hover(ui, axis, 3.0) {
        Some(p) => {
            ui.key(Key::R, Modifiers::NONE);
            ui.check(on(ui, "Natural"), "R switches to natural edges");
            ui.key(Key::R, Modifiers::NONE);
            ui.check(on(ui, "Straight"), "and back");
            ui.frames(4);
            ui.check(
                ui.shows("Click near a cliff edge"),
                "by the cliff the ramp locks on and fits",
            );
            let _ = ui.shoot("editor-ui-ramp-axis");
            ui.click_at(p, PointerButton::Primary);
            ui.settle();
            let laid = ramps(ui);
            ui.check(
                laid.len() == 1 && laid[0]["fall"] == "e",
                "a click lays one ramp, falling straight out from the cliff",
            );
        }
        None => {
            ui.check(false, "the cliff is in view");
        }
    }

    ui.flow("ramp: a diagonal ramp");
    let diagonal = [92.0, 172.0];
    match hover(ui, diagonal, 3.0) {
        Some(p) => {
            ui.check(
                ui.shows("Click near a cliff edge"),
                "by the diagonal cliff the ramp fits",
            );
            let _ = ui.shoot("editor-ui-ramp-diagonal");
            ui.click_at(p, PointerButton::Primary);
            ui.settle();
            let laid = ramps(ui);
            ui.check(
                laid.len() == 2 && laid[1]["fall"] == "se",
                "the diagonal ramp falls straight out from its cliff",
            );
        }
        None => {
            ui.check(false, "the diagonal cliff is in view");
        }
    }

    ui.flow("ramp: refused where no cliff is near");
    let flat = [180.0, 70.0];
    match hover(ui, flat, 3.0) {
        Some(p) => {
            ui.check(
                ui.shows("No cliff edge near"),
                "on flat ground the tool says why nothing fits",
            );
            let _ = ui.shoot("editor-ui-ramp-invalid");
            ui.click_at(p, PointerButton::Primary);
            ui.settle();
            let none = ramps(ui).len() == 2;
            ui.check(none, "a click there lays nothing");
        }
        None => {
            ui.check(false, "the plain is in view");
        }
    }

    ui.flow("ramp: select and change");
    ui.click("Select");
    match hover(ui, axis, 2.0) {
        Some(p) => {
            ui.click_at(p, PointerButton::Primary);
            ui.settle();
            ui.check(
                ui.shows("climbs 1 level"),
                "Select picks the ramp by its ground and shows it",
            );
            // The width's "+": the one on the row of "cells wide", 2 cells a step (D190:
            // its ends on cell corners).
            let width = ramps(ui).first().and_then(|r| r["width"].as_u64());
            let row = ui.find("cells wide").map(|w| w.rect.center().y);
            let plus = row.and_then(|y| {
                ui.widgets()
                    .iter()
                    .filter(|w| w.label == "+")
                    .min_by(|a, b| {
                        (a.rect.center().y - y)
                            .abs()
                            .total_cmp(&(b.rect.center().y - y).abs())
                    })
                    .cloned()
            });
            match plus {
                Some(w) => {
                    ui.click_at(w.rect.center(), PointerButton::Primary);
                    ui.settle();
                }
                None => {
                    ui.check(false, "the panel steps the width");
                }
            }
            let after = ramps(ui);
            let wider = width.map(|w| w + 2);
            ui.check(
                wider.is_some() && after.first().and_then(|r| r["width"].as_u64()) == wider,
                "two cells wider through the panel",
            );
            ui.click("Natural");
            ui.settle();
            let natural = ramps(ui).first().is_some_and(|r| r["edges"] == "natural");
            ui.check(natural, "its edges natural");
            ui.send(vec![egui::Event::PointerMoved(p)]);
            ui.frames(4);
            let _ = ui.shoot("editor-ui-ramp-panel");

            ui.flow("ramp: one undo per change");
            ui.key(Key::Z, Modifiers::COMMAND);
            ui.settle();
            let back = ramps(ui);
            ui.check(
                back.first()
                    .is_some_and(|r| r["edges"] == "straight" && r["width"].as_u64() == wider),
                "one undo takes the edges back",
            );

            ui.flow("ramp: delete");
            ui.send(vec![egui::Event::PointerMoved(p)]);
            ui.click_at(p, PointerButton::Primary);
            ui.settle();
            ui.send(vec![egui::Event::PointerMoved(p)]);
            ui.key(Key::Delete, Modifiers::NONE);
            ui.settle();
            let gone = ramps(ui).len() == 1;
            ui.check(gone, "Delete takes the ramp away");
        }
        None => {
            ui.check(false, "the ramp is in view");
        }
    }
    undo_all(ui, 12);
    ui.check(unsaved(ui) == 0, "undo takes the ramps and cliffs back");
    // The view where the flows after it expect it: over the plain.
    let _ = hover(ui, [180.0, 70.0], 3.0);
}
