//! The editor's shell by hand: the rail, libraries, the element forms, saving, conflicts,
//! tabs and leaving; the workbenches' own panels (atmosphere, outline) and Test in game.

use super::*;
use canopy_editor::{Play, Test};

/// The shell: the rail, a library's search, an element's rename, delete and create, its
/// Form and JSON, undo, saving, the file watcher and conflicts, the leave and save
/// prompts, links and Back, the problems list and the MCP panel.
pub(super) fn shell_flows(ui: &mut Ui, scratch: &Path) {
    use egui::{Key, Modifiers};
    ui.flow("rail and search");
    ui.click("Units");
    ui.settle();
    ui.check(
        ui.shows("Units and heroes"),
        "the rail opens the Units editor",
    );
    ui.type_into("Search units", "Raider");
    ui.settle();
    ui.check(ui.find("Raider").is_some(), "the search finds the Raider");
    ui.check(
        ui.find("Needler").is_none(),
        "the search hides what does not match",
    );
    ui.click("Raider");
    ui.settle();
    ui.check(
        ui.shows("unit.ants.warrior"),
        "a click opens the element (its id in the inspector)",
    );

    ui.flow("rename id");
    ui.click("Rename id…");
    ui.settle();
    ui.check(ui.shows("Rename id"), "the rename dialog opens");
    ui.type_over("unit.ants.warrior", "unit.ants.warrior-ui");
    ui.click("Rename");
    ui.settle();
    ui.check(ui.shows("unit.ants.warrior-ui"), "the id is renamed");
    ui.check(
        ui.find("Undo").is_some_and(|w| w.enabled),
        "undo is offered",
    );
    ui.click("Undo");
    ui.settle();
    ui.check(
        ui.shows("unit.ants.warrior") && !ui.shows("unit.ants.warrior-ui"),
        "undo takes the rename back",
    );

    ui.flow("delete refused while used");
    ui.click("Delete…");
    ui.settle();
    ui.check(
        ui.shows("Remove these uses first"),
        "deleting a used element is refused with its uses",
    );
    ui.click("Close");
    ui.settle();

    ui.flow("create an element");
    ui.click("Plus");
    ui.settle();
    ui.check(ui.shows("New in"), "the create dialog opens");
    let id_field = ui
        .widgets()
        .iter()
        .find(|w| w.role.contains("TextInput") && w.placeholder.contains("kind.group.name"))
        .cloned();
    if let Some(field) = id_field {
        ui.click_at(field.rect.center(), egui::PointerButton::Primary);
        ui.select_all();
        ui.type_text("unit.ants.ui-test");
    } else {
        ui.check(false, "the create dialog has an id field");
    }
    ui.click("Create");
    ui.settle();
    ui.check(ui.shows("unit.ants.ui-test"), "the new element opens");
    ui.click("Undo");
    ui.settle();
    ui.check(
        !ui.shows("unit.ants.ui-test"),
        "undo takes the new element back",
    );

    ui.flow("form");
    ui.escape();
    ui.click("Raider");
    ui.settle();
    ui.click("Form");
    ui.settle();
    let _ = std::fs::write(ui.rig.out.join("dump-form.txt"), ui.dump());
    ui.check(ui.shows("Max hp"), "the form shows the definition's fields");
    let hp = ui.field(|w| w.role == "SpinButton" && w.value == "185");
    match hp {
        Some(field) => {
            ui.click_at(field.rect.center(), egui::PointerButton::Primary);
            ui.select_all();
            ui.type_text("204");
            ui.key(Key::Enter, Modifiers::NONE);
            ui.settle();
            ui.check(
                ui.shows("1 unsaved"),
                "a form edit marks the document unsaved",
            );
        }
        None => {
            ui.check(false, "the form has the health field (185)");
        }
    }
    ui.escape();
    ui.settle();
    ui.check(ui.shows("204"), "the overview shows the new health");
    ui.click("Undo");
    ui.settle();
    ui.check(!ui.shows("1 unsaved"), "undo leaves nothing unsaved");

    ui.flow("json");
    ui.click("JSON");
    ui.settle();
    let json = ui
        .widgets()
        .iter()
        .find(|w| w.role == "MultilineTextInput" && w.value.starts_with('{'))
        .cloned();
    match json {
        Some(field) => {
            ui.click_at(field.rect.center(), egui::PointerButton::Primary);
            ui.select_all();
            ui.type_text("{ \"id\": ");
            ui.click("Apply");
            ui.settle();
            ui.check(
                ui.find("Revert").is_some(),
                "broken JSON is not applied and can be reverted",
            );
            ui.click("Revert");
            ui.settle();
        }
        None => {
            ui.check(false, "the JSON sheet shows the document");
        }
    }
    ui.escape();
    ui.settle();
    ui.check(!ui.shows("unsaved"), "nothing was applied");

    ui.flow("save, the watcher and conflicts");
    let file = scratch.join("units/ants/warrior.json");
    let before = std::fs::read_to_string(&file).unwrap_or_default();
    ui.click("Form");
    ui.settle();
    if ui.type_over("185", "190") {
        ui.key(Key::Enter, Modifiers::NONE);
    }
    ui.escape();
    ui.settle();
    ui.key(Key::S, Modifiers::COMMAND);
    ui.settle();
    let after = std::fs::read_to_string(&file).unwrap_or_default();
    ui.check(
        after.contains("190") && after != before,
        "Cmd+S writes the change to the file",
    );
    ui.check(
        after.ends_with("}\n") && after.contains("\n  \"id\""),
        "the file stays in the file format",
    );
    ui.check(!ui.shows("unsaved"), "saving clears the unsaved mark");
    // Changed on disk with no unsaved edits: the editor follows quietly.
    let _ = std::fs::write(&file, after.replace("190", "191"));
    std::thread::sleep(Duration::from_millis(400));
    ui.settle();
    ui.frames(10);
    ui.check(ui.shows("191"), "a file changed on disk reloads");
    // Changed on disk under unsaved edits: the editor asks.
    ui.click("Form");
    ui.settle();
    if ui.type_over("191", "192") {
        ui.key(Key::Enter, Modifiers::NONE);
    }
    ui.escape();
    ui.settle();
    let now = std::fs::read_to_string(&file).unwrap_or_default();
    let _ = std::fs::write(&file, now.replace("191", "193"));
    std::thread::sleep(Duration::from_millis(400));
    ui.frames(10);
    ui.check(
        ui.shows("Changed on disk"),
        "a conflict asks which version to keep",
    );
    ui.click("Take the file's version");
    ui.settle();
    ui.check(ui.shows("193"), "taking the file's version shows it");

    ui.flow("save with problems and leaving");
    ui.click("JSON");
    ui.settle();
    let json = ui
        .widgets()
        .iter()
        .find(|w| w.role == "MultilineTextInput" && w.value.starts_with('{'))
        .cloned();
    if let Some(field) = json {
        let broken = field
            .value
            .replacen("\"maxHp\": 193", "\"maxHp\": \"lots\"", 1);
        ui.click_at(field.rect.center(), egui::PointerButton::Primary);
        ui.select_all();
        ui.type_text(&broken);
        ui.click("Apply");
    }
    ui.escape();
    ui.settle();
    ui.check(ui.shows("1 problem"), "a broken edit shows as a problem");
    ui.key(Key::S, Modifiers::COMMAND);
    ui.settle();
    ui.check(
        ui.shows("The package has problems"),
        "saving with problems asks first",
    );
    ui.click("Cancel");
    ui.settle();
    ui.check(
        std::fs::read_to_string(&file)
            .unwrap_or_default()
            .contains("193"),
        "cancelling saves nothing",
    );
    ui.click("1 problem");
    ui.settle();
    ui.check(
        ui.shows("expected u32") || ui.shows("invalid type"),
        "the problems list says what is wrong",
    );
    ui.click("Exit");
    ui.settle();
    ui.check(
        ui.shows("Unsaved changes"),
        "leaving with unsaved changes asks first",
    );
    ui.click("Cancel");
    ui.settle();
    ui.click("Undo");
    ui.settle();
    ui.check(ui.shows("No problems"), "undo clears the problem");

    ui.flow("links and back");
    ui.click("Frenzy");
    ui.settle();
    ui.check(
        ui.shows("Abilities"),
        "a link opens the element in its own editor",
    );
    ui.click("ChevronLeft");
    ui.settle();
    ui.check(
        ui.shows("Units and heroes"),
        "Back returns to where the link was followed",
    );

    ui.flow("mcp panel");
    // Nothing left open over the header (a late watcher's conflict, a prompt).
    ui.escape();
    ui.settle();
    ui.click("MCP off");
    ui.settle();
    ui.check(
        ui.shows("MCP server for agents"),
        "the MCP chip opens its panel",
    );
    ui.check(
        ui.shows("claude mcp add"),
        "the panel shows the command for Claude Code",
    );
    ui.click("Close");
    ui.settle();
    ui.check(!ui.shows("MCP server for agents"), "the panel closes");
}

/// The atmosphere workbench (D124, D182): its layouts, the sun raised, a section switched
/// off, a derived atmosphere; and the map panel's atmosphere picker.
pub(super) fn atmosphere_flows(ui: &mut Ui) {
    use egui::{PointerButton, pos2};
    ui.flow("atmosphere picker");
    ui.editor.select(canopy_editor::Kind::Maps);
    ui.editor.open_first(1);
    ui.settle();
    ui.frames(20);
    ui.click("Map");
    ui.settle();
    let picker = ui.field(|w| w.role == "ComboBox" && w.label == "Atmosphere");
    if ui.check(picker.is_some(), "the map panel has an atmosphere picker") {
        ui.click_at(
            picker.expect("checked").rect.center(),
            PointerButton::Primary,
        );
        ui.frames(3);
        ui.check(
            ui.shows("The biome's own"),
            "the picker offers the biome's own",
        );
        ui.escape();
    }
    ui.flow("atmosphere workbench");
    ui.editor.select(canopy_editor::Kind::Atmospheres);
    ui.editor.open_first(1);
    ui.settle();
    ui.frames(30);
    ui.check(ui.shows("Stage "), "the workbench shows its stage");
    if ui.click("A/B") {
        ui.frames(10);
        ui.check(ui.shows("Stage Now"), "A/B shows the atmosphere now");
    }
    ui.click("One");
    ui.frames(4);
    ui.check(ui.shows("Bearing"), "the sun shows its bearing");
    let before = unsaved(ui);
    let height = ui.field(|w| w.role == "Slider" && w.label == "Height");
    if ui.check(height.is_some(), "the sun has a height") {
        let at = height.expect("checked").rect.center();
        ui.drag(at, at + egui::vec2(40.0, 0.0), PointerButton::Primary);
        ui.settle();
        ui.check(unsaved(ui) > before, "raising the sun is an edit");
    }
    // The sun's edit already marks the atmosphere unsaved: the switch shows in its file
    // (a derived atmosphere switches off what it inherits with a null).
    let bloom_in_file = |ui: &mut Ui| {
        let document = ui.editor.active_document()?;
        ui.editor
            .run_tool("read_document", serde_json::json!({ "document": document }))
            .ok()
            .map(|d| d["value"].get("bloom").cloned())
    };
    let bloom = ui.field(|w| w.role == "CheckBox" && w.label == "Bloom on");
    if ui.check(bloom.is_some(), "bloom switches on and off") {
        let bloom = bloom.expect("checked");
        let was = bloom_in_file(ui);
        ui.click_at(bloom.rect.center(), PointerButton::Primary);
        ui.settle();
        let shown = ui
            .field(|w| w.role == "CheckBox" && w.label == "Bloom on")
            .map(|w| w.on);
        let now = bloom_in_file(ui);
        ui.check(
            was.is_some() && now != was && shown == Some(!bloom.on),
            "switching bloom is an edit",
        );
    }
    if ui.click("Derive") {
        ui.settle();
        ui.frames(10);
        ui.check(ui.shows("variant"), "a derived atmosphere opens");
    }
    undo_all(ui, 12);
    // The ground brush (D125): a stroke paints cells, as one undo step.
    ui.flow("ground brush");
    ui.editor.select(canopy_editor::Kind::Maps);
    ui.editor.open_first(1);
    ui.settle();
    ui.frames(10);
    ui.key(egui::Key::D, egui::Modifiers::NONE);
    ui.check(
        ui.shows("Shift paints the base"),
        "D picks the ground brush",
    );
    let before = unsaved(ui);
    let (w, h) = (
        ui.rig.size[0] as f32 / ui.rig.scale,
        ui.rig.size[1] as f32 / ui.rig.scale,
    );
    ui.drag(
        pos2(w * 0.42, h * 0.5),
        pos2(w * 0.55, h * 0.52),
        PointerButton::Primary,
    );
    ui.settle();
    ui.check(unsaved(ui) > before, "painting the ground is an edit");
    undo_all(ui, 4);
    // The grass brush (D127): a stroke paints grass, as one undo step.
    ui.flow("grass brush");
    ui.key(egui::Key::A, egui::Modifiers::NONE);
    ui.check(
        ui.shows("Shift clears the grass"),
        "A picks the grass brush",
    );
    let before = unsaved(ui);
    ui.drag(
        pos2(w * 0.42, h * 0.55),
        pos2(w * 0.55, h * 0.57),
        PointerButton::Primary,
    );
    ui.settle();
    ui.check(unsaved(ui) > before, "painting grass is an edit");
    undo_all(ui, 4);
}

/// A campaign's outline: what the assistant is told of it, the whole story's read-through
/// as the assistant reads it, and a picture in the Outline's Pictures tab.
pub(super) fn outline_flows(ui: &mut Ui, scratch: &Path) {
    use serde_json::json;
    ui.flow("campaign outline");
    ui.click("Campaigns");
    ui.settle();
    ui.click("The Ant Vanguard");
    ui.settle();
    // Every row has an Outline button too: the view bar's is set as its click does.
    let document = "campaigns/vanguard.utcc/campaign.json";
    ui.editor.select_campaign_step(document, Some(2));
    ui.editor.set_campaign_mode(document, "outline");
    ui.settle();
    let context = ui.editor.assistant_context();
    ui.check(
        context.contains("View: Outline") && context.contains("Step: step 2, mission 1"),
        "the assistant is told the view and the step",
    );
    ui.check(
        context.contains("Before it: step 1") && context.contains("After it: step 3"),
        "and the steps around it",
    );
    let story = ui
        .editor
        .run_tool("campaign_read_through", json!({}))
        .unwrap_or_default();
    let steps = story["campaigns"][0]["steps"]
        .as_array()
        .map_or(0, Vec::len);
    ui.check(steps > 10, "the read-through gives every step");
    ui.check(
        story["campaigns"][0]["steps"].as_array().is_some_and(|s| {
            s.iter()
                .any(|s| s["afterEarlyAccess"] == true && s["outline"].is_object())
        }),
        "with the outlines past the early access line",
    );
    // A picture in the first step's outline shows in its Pictures tab.
    let images = scratch.join("campaigns/vanguard.utcc/outlines/images");
    let _ = std::fs::create_dir_all(&images);
    let mut bytes = Vec::new();
    let _ = image::DynamicImage::new_rgb8(96, 64).write_to(
        &mut std::io::Cursor::new(&mut bytes),
        image::ImageFormat::Png,
    );
    let _ = std::fs::write(images.join("ui-check-1.png"), bytes);
    let set = ui.editor.run_tool(
        "set_campaign_outline",
        json!({"campaign": "vanguard", "step": 2, "fields": {"images": [{"file": "ui-check-1.png", "caption": "A check"}]}}),
    );
    ui.check(set.is_ok(), "a picture is added to the outline");
    ui.settle();
    let counted = ui.click("Pictures (1)");
    ui.check(counted, "the Pictures tab counts it");
    ui.settle();
    let shown = ui.click("Picture ui-check-1.png");
    ui.check(shown, "the grid shows it");
    ui.settle();
    ui.check(ui.find("All pictures").is_some(), "a click opens it large");
    ui.click("All pictures");
    ui.settle();
    let seen = ui.editor.run_tool(
        "view_image",
        json!({"campaign": "vanguard", "file": "ui-check-1.png"}),
    );
    ui.check(
        seen.as_ref()
            .is_ok_and(|v| v["jpeg"].is_string() && v["about"]["step"] == "hollow-brood"),
        "the assistant can look at it, and is told whose it is",
    );
    let outside = ui.editor.run_tool(
        "view_image",
        json!({"campaign": "vanguard", "file": "../campaign.json"}),
    );
    ui.check(outside.is_err(), "but not at a file outside the pictures");
    // The assistant opening an outline shows its step's Outline, not its JSON.
    ui.editor.set_campaign_mode(document, "steps");
    let opened = ui.editor.run_tool(
        "open",
        json!({"document": "campaigns/vanguard.utcc/outlines/engine-yards.json"}),
    );
    ui.settle();
    let context = ui.editor.assistant_context();
    ui.check(
        opened.is_ok() && context.contains("engine-yards") && context.contains("View: Outline"),
        "opening an outline shows its step in the Outline view",
    );
    undo_all(ui, 3);
    ui.check(unsaved(ui) == 0, "undo takes the picture out");
    ui.editor.set_campaign_mode(document, "steps");
    ui.settle();
    let _ = std::fs::remove_dir_all(&images);
}

/// Campaigns, the ability stage, the Combat Lab, assets, the other overviews and the
/// assistant's sidebar.
pub(super) fn workbench_flows(ui: &mut Ui) {
    use egui::{Key, Modifiers, PointerButton, pos2};
    ui.flow("campaign steps");
    ui.click("Campaigns");
    ui.settle();
    ui.click("The Ant Vanguard");
    ui.settle();
    ui.check(ui.shows("The Ant Vanguard"), "the campaign opens");
    ui.check(
        ui.find("Step 0: Prologue").is_some(),
        "its steps are listed by their titles",
    );
    ui.click("+ Story");
    ui.settle();
    ui.check(unsaved(ui) > 0, "+ Story adds a step");
    ui.click("Step 2: The Hollow Brood");
    ui.settle();
    ui.check(
        ui.shows("Hero level cap") || ui.shows("Map"),
        "selecting a mission shows its fields",
    );
    undo_all(ui, 4);
    ui.check(unsaved(ui) == 0, "undo takes the new step back");

    ui.flow("ability stage");
    ui.click("Abilities");
    ui.settle();
    ui.type_into("Search abilities", "Volatile");
    ui.settle();
    ui.click("Volatile Draught");
    ui.settle();
    ui.click("Stage");
    ui.settle();
    ui.frames(20);
    ui.check(
        ui.find("Cast  Q").is_some(),
        "the stage shows its transport",
    );
    ui.click("Cast  Q");
    ui.frames(10);
    // A unit spell waits for a click in the viewport; Q again aims at the first target.
    ui.send(vec![egui::Event::PointerMoved(pos2(800.0, 400.0))]);
    ui.key(Key::Q, Modifiers::NONE);
    ui.frames(30);
    let tick = shown_tick(ui).unwrap_or(0);
    ui.check(tick > 0, "a cast plays");
    ui.click("Reset  R");
    ui.frames(6);
    ui.check(
        shown_tick(ui).unwrap_or(1) == 0,
        "Reset starts the take again",
    );
    ui.click("Overview");
    ui.settle();

    ui.flow("combat lab");
    ui.click("Lab");
    ui.settle();
    let _ = ui.shoot("editor-ui-lab-library");
    ui.click("One through a hundred");
    ui.settle();
    ui.frames(10);
    ui.check(ui.find("Play").is_some(), "a scenario opens with its run");
    ui.click("Play");
    ui.frames(40);
    let tick = shown_tick(ui).unwrap_or(0);
    ui.check(tick > 0, "Play runs the scenario");
    ui.click("Pause");
    ui.click("Step");
    ui.frames(3);
    ui.check(shown_tick(ui).unwrap_or(0) > tick, "Step runs a tick");
    ui.click("Restart");
    ui.frames(4);
    ui.check(
        shown_tick(ui).unwrap_or(1) == 0,
        "Restart goes back to the start",
    );
    ui.click("Close cells C");
    ui.drag(
        pos2(500.0, 300.0),
        pos2(560.0, 340.0),
        PointerButton::Primary,
    );
    ui.settle();
    ui.check(unsaved(ui) > 0, "closing cells edits the scenario");
    undo_all(ui, 4);
    ui.check(unsaved(ui) == 0, "undo opens them again");

    ui.flow("assets");
    ui.click("Assets");
    ui.settle();
    ui.click("Only assets nothing names");
    ui.settle();
    ui.check(
        ui.find("Only assets nothing names").is_some_and(|w| w.on),
        "the filter turns on",
    );
    ui.click("Only assets nothing names");
    ui.settle();
    ui.type_into("Search assets", "Tinker");
    ui.settle();
    ui.click("Tinker");
    ui.settle();
    ui.frames(10);
    ui.check(ui.shows("geometry.glb"), "an asset shows its files");
    ui.click("walk");
    ui.frames(4);
    ui.check(
        ui.find("walk").is_some_and(|w| w.on),
        "a clip plays in the preview",
    );
    ui.click("Plus");
    ui.settle();
    ui.check(
        ui.shows("Import Poly Haven ground texture…"),
        "Assets' + offers the Poly Haven import",
    );
    ui.escape();
    ui.settle();
    ui.type_over("Tinker", "damp brown");
    ui.settle();
    ui.click("Forest soil 02, damp brown · albedo/roughness");
    ui.settle();
    ui.frames(4);
    ui.check(
        ui.shows("3 × 3 tiles · 1024² each") && ui.shows("Height"),
        "a ground texture shows its pictures",
    );
    let _ = ui.shoot("editor-ui-ground-texture");

    ui.flow("overviews");
    for (rail, search, element, shown) in [
        (
            "Buildings",
            "Search items and buildings",
            "War Nest",
            "Trains",
        ),
        (
            "Effects",
            "Search effects",
            "Amber disruption shard",
            "Used by",
        ),
        ("Races", "Search races and rules", "Ants", "Heroes"),
    ] {
        ui.click(rail);
        ui.settle();
        ui.type_into(search, element);
        ui.settle();
        ui.click(element);
        ui.settle();
        ui.check(
            ui.shows(shown),
            &format!("{element}'s overview shows {shown}"),
        );
    }

    ui.flow("assistant");
    ui.click("Robot");
    ui.settle();
    ui.check(
        ui.shows("Ask, and it works in the editor"),
        "the assistant opens",
    );
    ui.type_into("Add an API key", "Make the Raider tougher");
    ui.key(Key::Enter, Modifiers::NONE);
    ui.settle();
    ui.check(
        ui.shows("API key in the settings") && ui.shows("Provider"),
        "without a key the settings open and say why",
    );
    ui.click("OpenAI");
    ui.settle();
    ui.check(
        ui.shows("OpenAI API key") || ui.shows("OPENAI API KEY"),
        "the provider switches",
    );
    ui.click("Anthropic");
    ui.click("Threads");
    ui.settle();
    ui.click("Close");
    ui.settle();
    ui.check(!ui.shows("Ask, and it works"), "the assistant closes");
}

/// Test in game with the open map's unsaved edits asks first: Cancel plays nothing, Don't
/// save plays the edited map, and in that match the game menu's surrender is Back to
/// editor, straight out of the match; Save writes the map, then plays it.
pub(super) fn test_flows(ui: &mut Ui) {
    use serde_json::json;
    const PACKAGE: &str = "maps/test/test-editor.utcm/package.json";
    ui.flow("test: asks to save first");
    let renamed = ui.editor.run_tool(
        "edit",
        json!({"label": "Rename", "commands": [
            {"op": "set", "document": PACKAGE, "pointer": "/name", "value": "Depth Bench UI"}
        ]}),
    );
    ui.check(renamed.is_ok(), "the map is edited through the tools");
    ui.settle();
    ui.test = None;
    ui.click("Test in game");
    ui.settle();
    let ok = ui.shows("Save the map first?") && ui.find("Don't save").is_some();
    ui.check(ok, "Test in game with unsaved edits asks first");
    click_modal(ui, "Cancel");
    ui.settle();
    let ok = ui.test.is_none() && unsaved(ui) > 0;
    ui.check(ok, "Cancel plays nothing and keeps the edits");

    ui.flow("test: don't save");
    ui.click("Test in game");
    ui.settle();
    click_modal(ui, "Don't save");
    ui.frames(4);
    let test = ui.test.take();
    ui.check(
        test.as_ref().is_some_and(|t| {
            matches!(
                &t.play,
                Play::Skirmish {
                    map: Some(_),
                    package: Some(_),
                    ..
                }
            )
        }),
        "Don't save plays the edited map",
    );
    let ok = unsaved(ui) > 0;
    ui.check(ok, "and leaves its edits unsaved");

    ui.flow("test: back to editor");
    if let Some(Test {
        content,
        play: Play::Skirmish { map, package, .. },
    }) = test
    {
        let started = ui.rig.game.test_in_game(content, map, package, None, false);
        ui.check(started.is_ok(), "the game starts the test match");
        let loaded = ui
            .rig
            .until("the test match", Duration::from_secs(180), |g| {
                g.flow.in_match()
            });
        ui.check(loaded.is_ok(), "the test match loads");
        ui.rig.game.apply(Intent::Show(Overlay::GameMenu));
        ui.rig.game.match_menu.page = MenuPage::Main;
        ui.rig.settle(0.3);
        let label = ui
            .rig
            .game
            .host
            .ui
            .find("game-menu/main/surrender")
            .and_then(|id| ui.rig.game.host.ui.text(id).map(str::to_string));
        ui.check(
            label.as_deref() == Some("Back to editor"),
            "the test's game menu offers Back to editor",
        );
        let _ = ui.rig.shoot("editor-ui-test-menu");
        ui.rig.click("gm.surrender");
        ui.check(
            !ui.rig.game.flow.in_match() && ui.rig.game.match_menu.result.is_none(),
            "Back to editor leaves the match at once, with no result",
        );
        let ok = ui.rig.game.test_finished();
        ui.check(ok, "and hands the window back to the editor");
    }

    ui.flow("test: save");
    ui.click("Test in game");
    ui.settle();
    click_modal(ui, "Save");
    ui.settle();
    let ok = unsaved(ui) == 0;
    ui.check(ok, "Save writes the map");
    let ok = ui.test.as_ref().is_some_and(|t| {
        matches!(
            &t.play,
            Play::Skirmish {
                map: Some(_),
                package: None,
                ..
            }
        )
    });
    ui.check(ok, "then plays it as saved");
    ui.test = None;
    let renamed = ui.editor.run_tool(
        "edit",
        json!({"label": "Rename", "commands": [
            {"op": "set", "document": PACKAGE, "pointer": "/name", "value": "Test Editor"}
        ]}),
    );
    ui.check(renamed.is_ok(), "the name goes back");
    ui.key(egui::Key::S, egui::Modifiers::COMMAND);
    ui.settle();
}

/// The map last open comes back: a second editor on the same user folder shows the depth
/// bench as soon as it shows Maps.
pub(super) fn last_map_flows(ui: &mut Ui, paths: &Paths, scratch: &Path) {
    ui.flow("last map: opened again");
    let mut setup = crate::app::editor_setup(paths);
    setup.base = scratch.to_path_buf();
    let format = CAPTURE_FORMAT.remove_srgb_suffix();
    let fresh = Editor::headless(&ui.rig.gpu, format, setup);
    let editor = std::mem::replace(&mut ui.editor, fresh);
    ui.editor.record_widgets();
    ui.editor.select(canopy_editor::Kind::Maps);
    ui.settle();
    let ok = ui.editor.active_document().as_deref() == Some("maps/test/test-editor.utcm/map.json");
    ui.check(ok, "the Maps editor opens the map last open");
    let _ = ui.shoot("editor-ui-last-map");
    ui.editor = editor;
    ui.frames(2);
    // Later captures start without it.
    let _ = std::fs::remove_file(paths.user.join("editor/settings.json"));
}

/// Cmd+W closes the tab in front: at once when it is saved; with unsaved edits it asks
/// (Cancel keeps it, Don't save gives the edits up, Save writes them).
pub(super) fn close_tab_flows(ui: &mut Ui, scratch: &Path) {
    use egui::{Key, Modifiers};
    use serde_json::{Value, json};
    ui.flow("close tab: asks for unsaved edits");
    ui.editor.select(canopy_editor::Kind::Units);
    ui.editor.open_first(2);
    ui.settle();
    let Some(document) = ui.editor.active_document() else {
        ui.check(false, "a unit is open");
        return;
    };
    let hp = |ui: &mut Ui| -> Option<i64> {
        let doc = ui
            .editor
            .run_tool("read_document", json!({"document": document}))
            .ok()?;
        doc["value"]["body"]["maxHp"].as_i64()
    };
    let Some(original) = hp(ui) else {
        ui.check(false, "the unit has health");
        return;
    };
    let edit = |ui: &mut Ui, value: i64| {
        let _ = ui.editor.run_step(
            "Health",
            vec![canopy_editor::Command::Set {
                document: document.clone(),
                pointer: "/body/maxHp".into(),
                value: Value::from(value),
                at: None,
            }],
        );
        ui.settle();
    };
    edit(ui, original + 7);
    let close = |ui: &mut Ui| {
        ui.send(vec![egui::Event::PointerMoved(egui::pos2(800.0, 500.0))]);
        ui.key(Key::W, Modifiers::COMMAND);
        ui.settle();
    };
    close(ui);
    let ok = ui.find("Don't save").is_some()
        && ui.editor.active_document().as_deref() == Some(&document);
    ui.check(ok, "Cmd+W on unsaved edits asks first");
    click_modal(ui, "Cancel");
    ui.settle();
    let ok =
        ui.editor.active_document().as_deref() == Some(&document) && hp(ui) == Some(original + 7);
    ui.check(ok, "Cancel keeps the tab and its edits");
    close(ui);
    click_modal(ui, "Don't save");
    ui.settle();
    let ok = ui.editor.active_document().as_deref() != Some(&document);
    ui.check(ok, "Don't save closes the tab");
    let ok = hp(ui) == Some(original) && unsaved(ui) == 0;
    ui.check(ok, "and gives its edits up");

    ui.flow("close tab: save");
    ui.editor.open_document(&document);
    ui.settle();
    edit(ui, original + 9);
    close(ui);
    click_modal(ui, "Save");
    ui.settle();
    let file = std::fs::read_to_string(scratch.join(&document)).unwrap_or_default();
    let ok = ui.editor.active_document().as_deref() != Some(&document)
        && file.contains(&format!("\"maxHp\": {}", original + 9));
    ui.check(ok, "Save writes the document and closes its tab");
    ui.editor.open_document(&document);
    ui.settle();
    edit(ui, original);
    ui.key(Key::S, Modifiers::COMMAND);
    ui.settle();

    ui.flow("close tab: saved closes at once");
    let open = ui.editor.active_document();
    close(ui);
    let ok = ui.find("Don't save").is_none() && ui.editor.active_document() != open;
    ui.check(ok, "Cmd+W closes a saved tab without asking");
}

/// What leaves the editor (Test in game, Try it, Play from a step) and what reaches the
/// package's files (a rename's uses, a deletion), saved and read back from disk.
pub(super) fn leaving_flows(ui: &mut Ui, scratch: &Path) {
    use egui::{Key, Modifiers};
    ui.flow("test in game");
    ui.click("Maps");
    ui.settle();
    ui.test = None;
    ui.click("Test in game");
    ui.frames(4);
    ui.check(
        ui.test
            .as_ref()
            .is_some_and(|t| matches!(&t.play, Play::Skirmish { map: Some(_), .. })),
        "Test in game hands the game the open map",
    );

    ui.flow("test in game, a map with game data of its own");
    let opened = load_map(ui, "Defense of the Forest", "Defense of the Forest");
    ui.check(opened, "the map with its own units opens");
    ui.test = None;
    ui.click("Test in game");
    ui.frames(4);
    let test = ui.test.take();
    let base = ui.editor.checked_content();
    ui.check(
        test.as_ref()
            .zip(base.as_ref())
            .is_some_and(|(t, b)| t.content.definitions.len() > b.definitions.len()),
        "Test in game plays the map's own data layered over the package's (D198)",
    );
    if let Some(Test {
        content,
        play: Play::Skirmish { map, package, .. },
    }) = test
    {
        let started = ui.rig.game.test_in_game(content, map, package, None, false);
        ui.check(started.is_ok(), "the game takes the test");
        let in_match = ui
            .rig
            .until("the test match", Duration::from_secs(180), |g| {
                g.flow.in_match()
            })
            .is_ok();
        ui.check(in_match, "the map's test match starts");
        ui.rig.game.apply(Intent::LeaveMatch);
        let left = ui
            .rig
            .until("the main menu", Duration::from_secs(30), |g| {
                matches!(g.flow.screen(), Screen::MainMenu)
            })
            .is_ok();
        let finished = left && ui.rig.game.test_finished();
        ui.check(finished, "the test ends at the main menu");
    }
    // Later flows check without it.
    ui.key(Key::W, Modifiers::COMMAND);
    ui.settle();

    ui.flow("try an ability");
    ui.click("Abilities");
    ui.settle();
    ui.test = None;
    ui.click("Try it");
    ui.frames(4);
    ui.check(
        ui.test
            .as_ref()
            .is_some_and(|t| matches!(t.play, Play::Encounter(_))),
        "Try it plays the unit's encounter",
    );

    ui.flow("play a campaign step");
    ui.click("Campaigns");
    ui.settle();
    ui.test = None;
    ui.click("Play");
    ui.frames(4);
    ui.check(
        ui.test
            .as_ref()
            .is_some_and(|t| matches!(t.play, Play::Campaign(_))),
        "Play runs the campaign's step",
    );

    // Cmd+S, and Save anyway when the check asks: the rename touches campaign missions
    // whose maps the editor's map check finds unplayable as shipped, which is not the
    // rename's doing (its uses are checked below).
    fn save_as_asked(ui: &mut Ui) {
        ui.key(Key::S, Modifiers::COMMAND);
        ui.settle();
        if ui.find("Save anyway").is_some() {
            ui.click("Save anyway");
            ui.settle();
        }
    }
    ui.flow("rename, saved");
    // Cmd+S saves once the check of the latest edits passes: the earlier flows' edits go
    // first, so only the rename is judged and saved.
    ui.editor.undo_all();
    ui.settle();
    ui.click("Units");
    ui.settle();
    ui.type_into("Search units", "Raider");
    ui.settle();
    ui.click("Raider");
    ui.settle();
    ui.click("Rename id…");
    ui.settle();
    ui.type_over("unit.ants.warrior", "unit.ants.warrior-ui");
    ui.click("Rename");
    ui.settle();
    save_as_asked(ui);
    let uses = count_in(scratch, "unit.ants.warrior-ui");
    ui.check(uses > 3, "a saved rename rewrote its uses in their files");
    ui.check(
        count_in(scratch, "\"unit.ants.warrior\"") == 0,
        "no file still names the old id",
    );
    ui.click("Rename id…");
    ui.settle();
    ui.type_over("unit.ants.warrior-ui", "unit.ants.warrior");
    ui.click("Rename");
    ui.settle();
    save_as_asked(ui);
    ui.check(
        count_in(scratch, "unit.ants.warrior-ui") == 0,
        "renaming back restores every file",
    );

    ui.flow("delete, saved");
    ui.click("Plus");
    ui.settle();
    if let Some(field) = ui
        .widgets()
        .iter()
        .find(|w| w.role.contains("TextInput") && w.placeholder.contains("kind.group.name"))
        .cloned()
    {
        ui.click_at(field.rect.center(), egui::PointerButton::Primary);
        ui.select_all();
        ui.type_text("unit.ants.ui-scratch");
    }
    ui.click("Create");
    ui.settle();
    let file = scratch.join("units/ants/ui-scratch.json");
    ui.key(Key::S, Modifiers::COMMAND);
    ui.settle();
    if ui.shows("The package has problems") {
        // A new element has no text yet: save it anyway, as the dialog offers.
        ui.click("Save anyway");
        ui.settle();
    }
    ui.check(file.exists(), "a new element is written on save");
    ui.click("Delete…");
    ui.settle();
    ui.check(
        ui.shows("Delete unit.ants.ui-scratch?"),
        "deleting an unused element asks first",
    );
    ui.click("Delete");
    ui.settle();
    ui.check(file.exists(), "a deletion waits for the save");
    ui.key(Key::S, Modifiers::COMMAND);
    ui.settle();
    if ui.shows("The package has problems") {
        ui.click("Save anyway");
        ui.settle();
    }
    ui.check(!file.exists(), "saving removes the deleted element's file");
    ui.check(
        count_in(scratch, "unit.ants.ui-scratch") == 0,
        "its own text library entries went with it",
    );
    ui.check(unsaved(ui) == 0, "and nothing is left unsaved");
}
