//! The editor used by hand (`canopy capture-screens --only editor-ui`): flows through
//! every workbench driven as a person would, by clicks, typing, keys and drags on the
//! widgets the editor lays out (found by their labels in egui's accessibility tree), each
//! checked for what it should do. It works on a copy of the base package (the asset
//! folders linked, never written), so saving and deleting are tried for real. A failed
//! check is written down with a picture of the moment and the flows go on; the group
//! fails at the end if any check did.

use super::*;
use canopy_editor::{Editor, Widget};

/// Roles a click can act on.
const CLICKABLE: [&str; 7] = [
    "Button",
    "Link",
    "CheckBox",
    "RadioButton",
    "Tab",
    "ToggleButton",
    "ComboBox",
];

pub(super) struct Ui<'a> {
    pub editor: Editor,
    /// The last Test in game the editor asked the game for (map, encounter, campaign).
    pub test: Option<canopy_editor::Test>,
    pub rig: &'a mut Rig,
    pub failures: Vec<String>,
    passed: usize,
    flow: String,
    /// The frames' costs while the editor's benchmark measures (`capture_bench.rs`).
    pub timing: Option<Vec<Sample>>,
    /// The last frame asked for the next one at once (an idle editor must not).
    pub at_once: bool,
}

/// One measured frame: its CPU time (the interface built, uploaded, painted and submitted)
/// and the GPU's after it (submit to idle).
#[derive(Debug, Clone, Copy)]
pub struct Sample {
    pub cpu: Duration,
    pub gpu: Duration,
    /// The editor asked for the next frame at once (else the window would sleep).
    pub at_once: bool,
}

impl<'a> Ui<'a> {
    pub fn new(rig: &'a mut Rig, editor: Editor) -> Self {
        let mut ui = Self {
            editor,
            test: None,
            rig,
            failures: Vec::new(),
            passed: 0,
            flow: String::new(),
            timing: None,
            at_once: false,
        };
        ui.editor.record_widgets();
        ui.frames(4);
        ui
    }

    pub fn flow(&mut self, name: &str) {
        println!("— {name}");
        self.flow = name.to_string();
    }

    pub fn send(&mut self, events: Vec<egui::Event>) {
        let start = Instant::now();
        let output =
            self.editor
                .run_headless_with(self.rig.size, self.rig.scale, &self.rig.gpu, events);
        let at_once = output.repaint == Some(Duration::ZERO);
        self.at_once = at_once;
        if output.test.is_some() {
            self.test = output.test;
        }
        if let Some(samples) = &mut self.timing {
            // As the window does: paint the frame and submit it.
            let gpu = &self.rig.gpu;
            let mut encoder = gpu
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
            self.editor.paint(&mut encoder, &self.rig.target.ui_view);
            gpu.queue.submit([encoder.finish()]);
            let submitted = Instant::now();
            let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
            samples.push(Sample {
                cpu: submitted - start,
                gpu: submitted.elapsed(),
                at_once,
            });
        }
        std::thread::sleep(Duration::from_millis(12));
    }

    pub fn frames(&mut self, n: usize) {
        for _ in 0..n {
            self.send(Vec::new());
        }
    }

    /// Frames until the check of the latest edits is in, an open map's world is made and
    /// shown (on other threads), and the layout has settled.
    pub fn settle(&mut self) {
        let start = Instant::now();
        let mut n = 0;
        while n < 4
            || ((self.editor.checking() || self.editor.map_building())
                && start.elapsed() < Duration::from_secs(20))
        {
            self.frames(1);
            n += 1;
        }
    }

    pub fn widgets(&self) -> &[Widget] {
        self.editor.widgets()
    }

    /// The widget a person would mean by `label`: a clickable one named exactly that,
    /// else one whose name starts with it.
    pub fn find(&self, label: &str) -> Option<Widget> {
        let clickable = |w: &&Widget| CLICKABLE.contains(&w.role.as_str());
        let named = |w: &&Widget| w.label == label || w.value == label;
        self.widgets()
            .iter()
            .filter(clickable)
            .find(named)
            .or_else(|| self.widgets().iter().find(named))
            .or_else(|| {
                self.widgets()
                    .iter()
                    .filter(clickable)
                    .find(|w| w.label.starts_with(label))
            })
            .cloned()
    }

    /// Whether any widget shows `text` (its label or value).
    pub fn shows(&self, text: &str) -> bool {
        self.widgets().iter().any(|w| {
            // Headings are drawn in capitals: compare without case.
            let text = text.to_lowercase();
            [&w.label, &w.value, &w.placeholder]
                .iter()
                .any(|t| t.to_lowercase().contains(&text))
        })
    }

    pub fn click_at(&mut self, pos: egui::Pos2, button: egui::PointerButton) {
        let press = |pressed| egui::Event::PointerButton {
            pos,
            button,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        self.send(vec![egui::Event::PointerMoved(pos)]);
        self.send(vec![press(true)]);
        self.send(vec![press(false)]);
        self.frames(2);
    }

    /// A click at `pos` with `modifiers` held (a Shift-click), let go after.
    pub fn click_with(&mut self, pos: egui::Pos2, modifiers: egui::Modifiers) {
        let press = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers,
        };
        self.send(vec![
            egui::Event::ModifiersChanged(modifiers),
            egui::Event::PointerMoved(pos),
        ]);
        self.send(vec![press(true)]);
        self.send(vec![press(false)]);
        self.send(vec![egui::Event::ModifiersChanged(egui::Modifiers::NONE)]);
        self.frames(1);
    }

    /// Clicks the widget named `label`; whether there was one (a failed check if not).
    pub fn click(&mut self, label: &str) -> bool {
        match self.find(label) {
            Some(w) if w.enabled => {
                self.click_at(w.rect.center(), egui::PointerButton::Primary);
                true
            }
            Some(_) => {
                self.fail(&format!("“{label}” is disabled"));
                false
            }
            None => {
                self.fail(&format!("no “{label}” to click"));
                false
            }
        }
    }

    /// Clicks the text field whose placeholder is `placeholder` (or the `n`th text field)
    /// and types `text` into it.
    pub fn type_into(&mut self, placeholder: &str, text: &str) -> bool {
        let field = self
            .widgets()
            .iter()
            .find(|w| w.role.contains("TextInput") && w.placeholder.contains(placeholder))
            .cloned();
        let Some(field) = field else {
            self.fail(&format!("no field “{placeholder}”"));
            return false;
        };
        self.click_at(field.rect.center(), egui::PointerButton::Primary);
        self.type_text(text);
        true
    }

    /// Replaces the text of the field whose value is `current` with `text`.
    pub fn type_over(&mut self, current: &str, text: &str) -> bool {
        let field = self.field(|w| {
            (w.role.contains("TextInput") || w.role == "SpinButton") && w.value == current
        });
        let Some(field) = field else {
            self.fail(&format!("no field holding “{current}”"));
            return false;
        };
        self.click_at(field.rect.center(), egui::PointerButton::Primary);
        self.select_all();
        self.type_text(text);
        true
    }

    /// The first widget matching `matches`, scrolled up to the middle of the screen first
    /// when it lies low: a long form or list lays out fields a person would scroll to, and
    /// a click where they lie below the view lands on whatever is there.
    pub fn field(&mut self, matches: impl Fn(&Widget) -> bool) -> Option<Widget> {
        let height = self.rig.size[1] as f32 / self.rig.scale;
        let mut last = None;
        for _ in 0..4 {
            let field = self.widgets().iter().find(|w| matches(w)).cloned()?;
            let y = field.rect.center().y;
            if y <= height * 0.8 || last == Some(y) {
                return Some(field);
            }
            last = Some(y);
            let pointer = egui::pos2(field.rect.center().x, height * 0.5);
            self.send(vec![
                egui::Event::PointerMoved(pointer),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: egui::vec2(0.0, height * 0.5 - y),
                    phase: egui::TouchPhase::Move,
                    modifiers: egui::Modifiers::NONE,
                },
            ]);
            // The wheel scrolls smoothly: wait until the field stands still.
            let mut at = y;
            for _ in 0..40 {
                self.frames(1);
                let now = self
                    .widgets()
                    .iter()
                    .find(|w| matches(w))
                    .map(|w| w.rect.center().y);
                if now == Some(at) {
                    break;
                }
                at = now.unwrap_or(at);
            }
        }
        self.widgets().iter().find(|w| matches(w)).cloned()
    }

    pub fn escape(&mut self) {
        self.key(egui::Key::Escape, egui::Modifiers::NONE);
    }

    pub fn type_text(&mut self, text: &str) {
        self.send(vec![egui::Event::Text(text.to_string())]);
        self.frames(2);
    }

    pub fn key(&mut self, key: egui::Key, modifiers: egui::Modifiers) {
        let event = |pressed| egui::Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers,
        };
        self.send(vec![event(true)]);
        self.send(vec![event(false)]);
        self.frames(2);
    }

    /// Selects everything in the focused field (to type over it).
    pub fn select_all(&mut self) {
        self.key(egui::Key::A, egui::Modifiers::COMMAND);
    }

    pub fn drag(&mut self, from: egui::Pos2, to: egui::Pos2, button: egui::PointerButton) {
        let press = |pos, pressed| egui::Event::PointerButton {
            pos,
            button,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        self.send(vec![egui::Event::PointerMoved(from)]);
        self.send(vec![press(from, true)]);
        for i in 1..=10 {
            let t = i as f32 / 10.0;
            self.send(vec![egui::Event::PointerMoved(from + (to - from) * t)]);
        }
        self.send(vec![press(to, false)]);
        self.frames(2);
    }

    pub fn check(&mut self, ok: bool, what: &str) -> bool {
        if ok {
            self.passed += 1;
        } else {
            self.fail(what);
        }
        ok
    }

    fn fail(&mut self, what: &str) {
        let n = self.failures.len() + 1;
        let line = format!("{}: {what}", self.flow);
        println!("   FAILED {line}");
        self.failures.push(line);
        let name = format!(
            "editor-ui-fail-{n:02}-{}",
            self.flow
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
                .collect::<String>()
        );
        let _ = self.shoot(&name);
        let _ = std::fs::write(self.rig.out.join(format!("{name}.txt")), self.dump());
    }

    pub fn shoot(&mut self, name: &str) -> Result<()> {
        let mut encoder = self
            .rig
            .gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        self.editor.paint(&mut encoder, &self.rig.target.ui_view);
        self.rig.gpu.queue.submit([encoder.finish()]);
        self.rig.save(name)
    }

    /// Every widget now, one per line (to read what a screen offers).
    pub fn dump(&self) -> String {
        self.widgets()
            .iter()
            .filter(|w| !w.label.is_empty() || !w.value.is_empty() || !w.placeholder.is_empty())
            .map(|w| {
                format!(
                    "{:<16} {:>5.0},{:<5.0} {}{}{}{}",
                    w.role,
                    w.rect.center().x,
                    w.rect.center().y,
                    w.label,
                    if w.value.is_empty() {
                        String::new()
                    } else {
                        format!(" = {}", w.value.chars().take(60).collect::<String>())
                    },
                    if w.placeholder.is_empty() {
                        String::new()
                    } else {
                        format!(" [{}]", w.placeholder)
                    },
                    if w.enabled { "" } else { " (disabled)" },
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    pub fn summary(&self) -> String {
        format!(
            "{} checks passed, {} failed",
            self.passed,
            self.failures.len()
        )
    }
}

/// A scratch copy of the base package: its documents copied, its asset folders linked
/// (read, never written by the flows).
pub(crate) fn scratch_package(base: &Path, to: &Path) -> Result<()> {
    let _ = std::fs::remove_dir_all(to);
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(base)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_name() == "assets" {
            #[cfg(unix)]
            std::os::unix::fs::symlink(entry.path(), &target)?;
            #[cfg(windows)]
            std::os::windows::fs::symlink_dir(entry.path(), &target)?;
            continue;
        }
        copy_tree(&entry.path(), &target)?;
    }
    Ok(())
}

fn copy_tree(from: &Path, to: &Path) -> Result<()> {
    if from.is_dir() {
        std::fs::create_dir_all(to)?;
        for entry in std::fs::read_dir(from)? {
            let entry = entry?;
            copy_tree(&entry.path(), &to.join(entry.file_name()))?;
        }
    } else {
        std::fs::copy(from, to)?;
    }
    Ok(())
}

pub(super) fn editor_ui(rig: &mut Rig, paths: &Paths) -> Result<()> {
    let scratch = paths.user.join("ui-base");
    scratch_package(&paths.data.join("base"), &scratch)?;
    let mut setup = crate::app::editor_setup(paths);
    setup.base = scratch.clone();
    let format = CAPTURE_FORMAT.remove_srgb_suffix();
    let editor = Editor::headless(&rig.gpu, format, setup);
    let mut ui = Ui::new(rig, editor);
    let mut report = String::new();
    for kind in canopy_editor::KINDS {
        ui.editor.select(kind);
        ui.editor.open_first(1);
        ui.settle();
        // Nothing moving, nothing in flight: the window would sleep instead of drawing.
        if kind == canopy_editor::Kind::Races {
            ui.flow("idle");
            ui.frames(4);
            ui.check(!ui.at_once, "an idle editor asks for no frames");
        }
        report.push_str(&format!("===== {kind:?}\n{}\n\n", ui.dump()));
    }
    std::fs::write(ui.rig.out.join("editor-ui-widgets.txt"), &report)?;
    shell_flows(&mut ui, &scratch);
    map_flows(&mut ui);
    reference_flows(&mut ui, &scratch);
    select_flows(&mut ui);
    selection_rules_flows(&mut ui);
    light_flows(&mut ui);
    lock_flows(&mut ui);
    decal_flows(&mut ui);
    test_flows(&mut ui);
    last_map_flows(&mut ui, paths, &scratch);
    detail_flows(&mut ui);
    scatter_flows(&mut ui);
    brush_flows(&mut ui);
    patch_flows(&mut ui);
    ground_flows(&mut ui, &scratch);
    workbench_flows(&mut ui);
    atmosphere_flows(&mut ui);
    outline_flows(&mut ui, &scratch);
    close_tab_flows(&mut ui, &scratch);
    leaving_flows(&mut ui, &scratch);
    println!("{}", ui.summary());
    let failures = std::mem::take(&mut ui.failures);
    anyhow::ensure!(
        failures.is_empty(),
        "the editor used by hand:\n{}",
        failures.join("\n")
    );
    Ok(())
}

/// The shell: the rail, a library's search, an element's rename, delete and create, its
/// Form and JSON, undo, saving, the file watcher and conflicts, the leave and save
/// prompts, links and Back, the problems list and the MCP panel.
fn shell_flows(ui: &mut Ui, scratch: &Path) {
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
        .find(|w| w.role.contains("TextInput") && w.placeholder.contains("unit.ants.scout"))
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

/// The header's unsaved count (0 when nothing is unsaved).
fn unsaved(ui: &Ui) -> usize {
    ui.widgets()
        .iter()
        .find_map(|w| {
            [&w.label, &w.value]
                .into_iter()
                .find_map(|t| t.strip_suffix(" unsaved").and_then(|n| n.parse().ok()))
        })
        .unwrap_or(0)
}

/// Opens the map named `name` through the header's Load dialog (D142), searching the
/// maps' library for `search` first; whether the dialog closed on the pick.
fn load_map(ui: &mut Ui, search: &str, name: &str) -> bool {
    ui.click("Load");
    ui.settle();
    let field = ui
        .widgets()
        .iter()
        .find(|w| w.role.contains("TextInput") && w.placeholder.contains("Search maps"))
        .cloned();
    match field {
        Some(field) => {
            ui.click_at(field.rect.center(), egui::PointerButton::Primary);
            ui.select_all();
            ui.type_text(search);
            ui.settle();
        }
        None => {
            ui.check(false, "the Load dialog has the maps' search");
        }
    }
    ui.click(name);
    ui.settle();
    !ui.shows("Load a map")
}

/// Clicks the widget named `label` in the map's panel on the right (the rail has
/// widgets of the same names: Buildings, Units).
fn click_in_panel(ui: &mut Ui, label: &str) -> bool {
    let edge = ui.rig.size[0] as f32 / ui.rig.scale - 340.0;
    let found = ui.field(|w| {
        w.rect.left() > edge
            && CLICKABLE.contains(&w.role.as_str())
            && (w.label == label || w.label.starts_with(label))
    });
    match found {
        Some(w) => {
            ui.click_at(w.rect.center(), egui::PointerButton::Primary);
            true
        }
        None => {
            ui.check(false, &format!("the panel has “{label}”"));
            false
        }
    }
}

/// Opens the panel's dropdown labelled `label` (a gallery's set or category); whether it
/// is there.
fn open_dropdown(ui: &mut Ui, label: &str) -> bool {
    let found = ui.field(|w| w.role == "ComboBox" && w.label == label);
    match found {
        Some(w) => {
            ui.click_at(w.rect.center(), egui::PointerButton::Primary);
            ui.frames(3);
            true
        }
        None => {
            ui.check(false, &format!("the panel has the dropdown “{label}”"));
            false
        }
    }
}

/// Picks `option` in the panel's dropdown `label`; whether it was offered.
fn choose(ui: &mut Ui, label: &str, option: &str) -> bool {
    if !open_dropdown(ui, label) {
        return false;
    }
    let offered = ui.find(option).is_some();
    if ui.check(offered, &format!("“{label}” offers {option}")) {
        ui.click(option);
        ui.settle();
    } else {
        ui.escape();
    }
    offered
}

/// Whether the toolbar, flyout or panel shows `label` chosen.
fn on(ui: &Ui, label: &str) -> bool {
    ui.find(label).is_some_and(|w| w.on)
}

/// Undoes until nothing is unsaved (at most `n` steps).
fn undo_all(ui: &mut Ui, n: usize) {
    for _ in 0..n {
        if unsaved(ui) == 0 {
            break;
        }
        ui.key(egui::Key::Z, egui::Modifiers::COMMAND);
        ui.settle();
    }
}

/// The atmosphere workbench (D124, D182): its layouts, the sun raised, a section switched
/// off, a derived atmosphere; and the map panel's atmosphere picker.
fn atmosphere_flows(ui: &mut Ui) {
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
    // The sun's edit already marks the atmosphere unsaved: the switch shows in its file.
    let bloom_in_file = |ui: &mut Ui| {
        ui.editor
            .run_tool(
                "read_document",
                serde_json::json!({"document": "landscape/atmospheres/wood-grave.json"}),
            )
            .ok()
            .map(|d| !d["value"]["bloom"].is_null())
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
        let flipped = was.map(|on| !on);
        let now = bloom_in_file(ui);
        ui.check(
            flipped.is_some() && now == flipped && shown == flipped,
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

/// The block editor: its tools by click and key, the views, placing, selecting and
/// deleting, the map's settings, and a new map.
fn map_flows(ui: &mut Ui) {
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
        .find(|w| w.role == "Button" && w.label == "Reference earth")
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
        ui.find("Short grass").is_some(),
        "Grass shows its kinds as tiles",
    );
    let _ = ui.shoot("editor-ui-gallery-grass");
    ui.click("Map");
    ui.settle();
    if open_dropdown(ui, "Water") {
        ui.check(
            ui.shows("The biome's own") && ui.shows("Forest pond"),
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
    ui.click("Snow");
    ui.settle();
    ui.check(unsaved(ui) > 0, "the weather is an edit");
    ui.check(
        ui.find("Snow").is_some_and(|w| w.on),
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
fn mcp_map_flows(ui: &mut Ui) {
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
fn hill_removal_flows(ui: &mut Ui) {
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
fn ramp_flows(ui: &mut Ui) {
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

/// The panel's level dropdown (D191's outlines): the level it shows.
fn level_shown(ui: &Ui) -> Option<String> {
    ui.widgets()
        .iter()
        .find(|w| w.role == "ComboBox" && w.label == "Level")
        .map(|w| w.value.clone())
}

/// The Outline tool (D191) on Test Match: a closed outline drawn by clicks on the plain
/// (the first point clicked again closes it), its level picked from the level dropdown,
/// each one undo step.
fn curve_outline_flows(ui: &mut Ui) {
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
fn layout_flows(ui: &mut Ui) {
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
fn layout_measure_flows(ui: &mut Ui) {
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
fn curve_tool_flows(ui: &mut Ui) {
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

/// The reference overlay on Test Match: its panel, a picture from a path, I hiding and
/// showing it, the opacity, the blends, a pasted view preset and the editor's lens back,
/// and the overlay remembered in the user folder.
fn reference_flows(ui: &mut Ui, scratch: &Path) {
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
fn select_flows(ui: &mut Ui) {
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
fn selection_rules_flows(ui: &mut Ui) {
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

/// The Detail brush (D133) on the canyon bench: the tool by key and the dressed world it
/// turns to, a stroke that lays details, the Eraser taking them away, undo, and the same
/// brush through its tool, where the same call lays the same details.
fn detail_flows(ui: &mut Ui) {
    use egui::{Key, Modifiers, PointerButton, pos2};
    use serde_json::json;
    const DETAILS: &str = "maps/test/test-details.utcm/details.json";
    ui.flow("details: open the canyon bench");
    load_map(ui, "Test Details", "Test Details");
    ui.frames(30);
    ui.check(ui.shows("Test Details"), "the canyon bench opens");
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
fn scatter_flows(ui: &mut Ui) {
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
fn brush_flows(ui: &mut Ui) {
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
fn patch_flows(ui: &mut Ui) {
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
fn ground_standin(scratch: &Path, user: &Path) -> Result<PathBuf> {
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
fn ground_flows(ui: &mut Ui, scratch: &Path) {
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
    std::thread::sleep(Duration::from_millis(1600));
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
    ui.click("Forest soil 36, leaf litter");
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

/// The light layer (M7) on the depth bench, lit first with a grid of lanterns (the base
/// package's maps carry no lights; saved to the scratch copy): the Lights tool by key, a
/// box round the lanterns, Put out and Relight, a typed intensity and a falloff as one step
/// each, a click; the sun dragged in Map's panel; the budget overlay; Shift L.
fn light_flows(ui: &mut Ui) {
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

/// The tick the stage or the lab shows (`… · 18 t / 7.00 s`, `Tick 160 …`).
fn shown_tick(ui: &Ui) -> Option<u32> {
    ui.widgets().iter().find_map(|w| {
        let text = if w.value.is_empty() {
            &w.label
        } else {
            &w.value
        };
        if let Some(rest) = text
            .split(" t / ")
            .next()
            .filter(|_| text.contains(" t / "))
        {
            return rest.rsplit(' ').next()?.parse().ok();
        }
        text.strip_prefix("Tick ")?
            .split(|c: char| !c.is_ascii_digit())
            .next()?
            .parse()
            .ok()
    })
}

/// A campaign's outline: what the assistant is told of it, the whole story's read-through
/// as the assistant reads it, and a picture in the Outline's Pictures tab.
fn outline_flows(ui: &mut Ui, scratch: &Path) {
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
        .campaign_tool("campaign_read_through", json!({}))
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
    let set = ui.editor.campaign_tool(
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
fn workbench_flows(ui: &mut Ui) {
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
    ui.type_into("Search assets", "Raider");
    ui.settle();
    ui.click("Raider");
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
    ui.type_over("Raider", "damp brown");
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

/// Lock (D175) on the depth bench's generated world: a piece of scenery right-clicked and
/// locked from its menu (one undo step), then passed over by a left click and a box, a
/// right drag that pans without opening the menu, Unlock from the menu, and undo.
fn lock_flows(ui: &mut Ui) {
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
fn decal_flows(ui: &mut Ui) {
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

/// Test in game with the open map's unsaved edits asks first: Cancel plays nothing, Don't
/// save plays the edited map, and in that match the game menu's surrender is Back to
/// editor, straight out of the match; Save writes the map, then plays it.
fn test_flows(ui: &mut Ui) {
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
        test.as_ref()
            .is_some_and(|t| t.map.is_some() && t.map_package.is_some()),
        "Don't save plays the edited map",
    );
    let ok = unsaved(ui) > 0;
    ui.check(ok, "and leaves its edits unsaved");

    ui.flow("test: back to editor");
    if let Some(test) = test {
        let started =
            ui.rig
                .game
                .test_in_game(test.content, test.map, test.map_package, None, false);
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
    let ok = ui
        .test
        .as_ref()
        .is_some_and(|t| t.map.is_some() && t.map_package.is_none());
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
fn last_map_flows(ui: &mut Ui, paths: &Paths, scratch: &Path) {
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
    let _ = std::fs::remove_file(paths.user.join("editor/state.json"));
}

/// Cmd+W closes the tab in front: at once when it is saved; with unsaved edits it asks
/// (Cancel keeps it, Don't save gives the edits up, Save writes them).
fn close_tab_flows(ui: &mut Ui, scratch: &Path) {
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

/// Clicks the lowest widget named `label`: a dialog's button rather than the header's
/// of the same name (Save).
fn click_modal(ui: &mut Ui, label: &str) -> bool {
    let found = ui
        .widgets()
        .iter()
        .filter(|w| CLICKABLE.contains(&w.role.as_str()) && w.label == label && w.enabled)
        .max_by(|a, b| a.rect.center().y.total_cmp(&b.rect.center().y))
        .cloned();
    match found {
        Some(w) => {
            ui.click_at(w.rect.center(), egui::PointerButton::Primary);
            true
        }
        None => ui.check(false, &format!("no “{label}” in a dialog")),
    }
}

/// What leaves the editor (Test in game, Try it, Play from a step) and what reaches the
/// package's files (a rename's uses, a deletion), saved and read back from disk.
fn leaving_flows(ui: &mut Ui, scratch: &Path) {
    use egui::{Key, Modifiers};
    ui.flow("test in game");
    ui.click("Maps");
    ui.settle();
    ui.test = None;
    ui.click("Test in game");
    ui.frames(4);
    ui.check(
        ui.test.as_ref().is_some_and(|t| t.map.is_some()),
        "Test in game hands the game the open map",
    );

    ui.flow("try an ability");
    ui.click("Abilities");
    ui.settle();
    ui.test = None;
    ui.click("Try it");
    ui.frames(4);
    ui.check(
        ui.test.as_ref().is_some_and(|t| t.encounter.is_some()),
        "Try it plays the unit's encounter",
    );

    ui.flow("play a campaign step");
    ui.click("Campaigns");
    ui.settle();
    ui.test = None;
    ui.click("Play");
    ui.frames(4);
    ui.check(
        ui.test.as_ref().is_some_and(|t| t.campaign.is_some()),
        "Play runs the campaign's step",
    );

    ui.flow("rename, saved");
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
    ui.key(Key::S, Modifiers::COMMAND);
    ui.settle();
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
    ui.key(Key::S, Modifiers::COMMAND);
    ui.settle();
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
        .find(|w| w.role.contains("TextInput") && w.placeholder.contains("unit.ants.scout"))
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

/// How many times `needle` appears in the package's JSON documents.
fn count_in(root: &Path, needle: &str) -> usize {
    let mut n = 0;
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if entry.file_name() == "assets" {
                continue;
            }
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|e| e == "json")
                && let Ok(text) = std::fs::read_to_string(&path)
            {
                n += text.matches(needle).count();
            }
        }
    }
    n
}

/// The assistant for real (`--only assistant-live`): turns sent to the provider with the
/// user's stored key (copied into the capture's user folder, never read here), on a copy
/// of the base package, each checked for what it should have done.
pub(super) fn assistant_live(rig: &mut Rig, paths: &Paths) -> Result<()> {
    let real = crate::paths::Paths::resolve(Some(paths.data.clone()))?;
    let provider = std::env::var("CANOPY_ASSISTANT_PROVIDER").unwrap_or_else(|_| "openai".into());
    let key_file = if provider == "openai" {
        "openai-key"
    } else {
        "anthropic-key"
    };
    let folder = paths.user.join("assistant");
    std::fs::create_dir_all(&folder)?;
    if real.user.join("assistant").join(key_file).exists() {
        std::fs::copy(
            real.user.join("assistant").join(key_file),
            folder.join(key_file),
        )?;
    }
    let scratch = paths.user.join("ui-base");
    scratch_package(&paths.data.join("base"), &scratch)?;
    let mut setup = crate::app::editor_setup(paths);
    setup.base = scratch.clone();
    let format = CAPTURE_FORMAT.remove_srgb_suffix();
    let editor = Editor::headless(&rig.gpu, format, setup);
    let mut ui = Ui::new(rig, editor);
    ui.editor.assistant_provider(&provider);

    // One turn: send, answer approvals as `allow` says, wait for the end, and print what
    // happened (the tools called, the text).
    let turn = |ui: &mut Ui, text: &str, allow: bool| -> Vec<serde_json::Value> {
        let before = ui.editor.assistant_messages().len();
        ui.editor.assistant_send(text);
        let start = Instant::now();
        let mut asked = Vec::new();
        while ui.editor.assistant_busy() && start.elapsed() < Duration::from_secs(300) {
            ui.frames(1);
            if let Some(tool) = ui.editor.assistant_waiting() {
                asked.push(tool);
                ui.editor.assistant_approve(allow);
            }
        }
        let messages = ui.editor.assistant_messages();
        let new: Vec<serde_json::Value> = messages[before..].to_vec();
        println!("   » {text}");
        for m in &new {
            for b in m["content"].as_array().into_iter().flatten() {
                match b["type"].as_str() {
                    Some("tool_use") => println!(
                        "     tool {} {}",
                        b["name"],
                        b["input"].to_string().chars().take(160).collect::<String>()
                    ),
                    Some("tool_result") if b["is_error"] == true => println!(
                        "     error {}",
                        b["content"]
                            .to_string()
                            .chars()
                            .take(200)
                            .collect::<String>()
                    ),
                    Some("text") if m["role"] == "assistant" => println!(
                        "     says {}",
                        b["text"]
                            .as_str()
                            .unwrap_or_default()
                            .replace('\n', " ")
                            .chars()
                            .take(400)
                            .collect::<String>()
                    ),
                    _ => {}
                }
            }
        }
        if !asked.is_empty() {
            println!(
                "     asked to approve: {asked:?} ({})",
                if allow { "allowed" } else { "declined" }
            );
        }
        if let Some(error) = ui.editor.assistant_error() {
            println!("     stopped: {error}");
        }
        new
    };
    let tools = |new: &[serde_json::Value]| -> Vec<String> {
        new.iter()
            .flat_map(|m| m["content"].as_array().cloned().unwrap_or_default())
            .filter(|b| b["type"] == "tool_use")
            .filter_map(|b| b["name"].as_str().map(str::to_string))
            .collect()
    };

    ui.flow("an edit");
    ui.click("Units");
    ui.settle();
    ui.type_into("Search units", "Raider");
    ui.settle();
    ui.click("Raider");
    ui.settle();
    let new = turn(
        &mut ui,
        "Make the unit I have open about 10% tougher (its max health), then check the package for problems. Don't save.",
        false,
    );
    let used = tools(&new);
    ui.check(
        ui.editor.assistant_error().is_none(),
        "the turn finishes without an error",
    );
    ui.check(
        used.iter().any(|t| t == "edit"),
        "it edits through the editor's tools",
    );
    ui.check(
        used.iter().any(|t| t == "problems"),
        "it checks for problems after editing",
    );
    ui.settle();
    ui.check(
        unsaved(&ui) > 0,
        "its edit is an unsaved change in the editor",
    );
    ui.check(
        ui.shows("204") || ui.shows("203") || ui.shows("205"),
        "the Raider's health went up by about 10%",
    );

    ui.flow("undo");
    let new = turn(&mut ui, "Undo that change.", false);
    ui.settle();
    ui.check(
        tools(&new).iter().any(|t| t == "undo"),
        "it undoes with the editor's undo",
    );
    ui.check(unsaved(&ui) == 0, "nothing is left unsaved");

    ui.flow("a map, looked at");
    let new = turn(
        &mut ui,
        "Look at the map test-match from above (use the picture) and tell me how many player starts it has and roughly where they are.",
        false,
    );
    let used = tools(&new);
    ui.check(
        used.iter().any(|t| t == "map_picture" || t == "map_info"),
        "it looks at the map with the map tools",
    );
    let said: String = new
        .iter()
        .filter(|m| m["role"] == "assistant")
        .flat_map(|m| m["content"].as_array().cloned().unwrap_or_default())
        .filter_map(|b| b["text"].as_str().map(str::to_string))
        .collect();
    ui.check(
        said.contains('2') || said.to_lowercase().contains("two"),
        "it counts the two starts",
    );

    ui.flow("approval");
    let file = scratch.join("units/ants/warrior.json");
    let before = std::fs::read_to_string(&file).unwrap_or_default();
    let _ = turn(
        &mut ui,
        "Set the Raider's vision to 33 and then save the package.",
        false,
    );
    ui.check(
        std::fs::read_to_string(&file).unwrap_or_default() == before,
        "a declined save writes nothing",
    );
    let _ = turn(&mut ui, "Undo every change you made.", false);

    let (usage, cost) = ui.editor.assistant_usage();
    println!("   tokens {usage:?}, about ${cost:.3}");
    println!("{}", ui.summary());
    let failures = std::mem::take(&mut ui.failures);
    anyhow::ensure!(
        failures.is_empty(),
        "the assistant for real:\n{}",
        failures.join("\n")
    );
    Ok(())
}

/// One assistant turn for real: send, answer approvals with `allow`, wait for the end, and
/// print what happened (the tools called, errors, the text). The new messages.
fn live_turn(ui: &mut Ui, text: &str, allow: bool) -> Vec<serde_json::Value> {
    let before = ui.editor.assistant_messages().len();
    ui.editor.assistant_send(text);
    let start = Instant::now();
    while ui.editor.assistant_busy() && start.elapsed() < Duration::from_secs(600) {
        ui.frames(1);
        if ui.editor.assistant_waiting().is_some() {
            ui.editor.assistant_approve(allow);
        }
    }
    let new: Vec<serde_json::Value> = ui.editor.assistant_messages()[before..].to_vec();
    println!("   » {text}");
    for m in &new {
        for b in m["content"].as_array().into_iter().flatten() {
            match b["type"].as_str() {
                Some("tool_use") => println!(
                    "     tool {} {}",
                    b["name"],
                    b["input"].to_string().chars().take(300).collect::<String>()
                ),
                Some("tool_result") if b["is_error"] == true => {
                    println!(
                        "     error {}",
                        b["content"]
                            .to_string()
                            .chars()
                            .take(300)
                            .collect::<String>()
                    )
                }
                Some("text") if m["role"] == "assistant" => {
                    println!("     says {}", b["text"].as_str().unwrap_or_default())
                }
                _ => {}
            }
        }
    }
    if let Some(error) = ui.editor.assistant_error() {
        println!("     stopped: {error}");
    }
    new
}

/// The tools a turn called.
fn live_tools(new: &[serde_json::Value]) -> Vec<String> {
    new.iter()
        .flat_map(|m| m["content"].as_array().cloned().unwrap_or_default())
        .filter(|b| b["type"] == "tool_use")
        .filter_map(|b| b["name"].as_str().map(str::to_string))
        .collect()
}

/// Ideation for real (`--only assistant-ideation`, D111): on a copy of the base package,
/// the user's stored keys copied into the capture's user folder (never read here), the
/// assistant is asked for ideas for a drafted mission it is looking at, then to paint one
/// picture of the chosen take and write the outline. Costs a few turns and one picture.
pub(super) fn assistant_ideation(rig: &mut Rig, paths: &Paths) -> Result<()> {
    let real = crate::paths::Paths::resolve(Some(paths.data.clone()))?;
    let provider = std::env::var("CANOPY_ASSISTANT_PROVIDER").unwrap_or_else(|_| "openai".into());
    let folder = paths.user.join("assistant");
    std::fs::create_dir_all(&folder)?;
    for key in ["openai-key", "anthropic-key"] {
        if real.user.join("assistant").join(key).exists() {
            std::fs::copy(real.user.join("assistant").join(key), folder.join(key))?;
        }
    }
    let scratch = paths.user.join("ui-base");
    scratch_package(&paths.data.join("base"), &scratch)?;
    let mut setup = crate::app::editor_setup(paths);
    setup.base = scratch.clone();
    let format = CAPTURE_FORMAT.remove_srgb_suffix();
    let editor = Editor::headless(&rig.gpu, format, setup);
    let mut ui = Ui::new(rig, editor);
    ui.editor.assistant_provider(&provider);

    ui.flow("ideas for the step in view");
    ui.click("Campaigns");
    ui.settle();
    ui.click("The Ant Vanguard");
    ui.settle();
    let document = "campaigns/vanguard.utcc/campaign.json";
    let story = ui
        .editor
        .campaign_tool(
            "campaign_steps",
            serde_json::json!({"campaign": "vanguard"}),
        )
        .unwrap_or_default();
    let index = story["steps"]
        .as_array()
        .and_then(|s| s.iter().position(|s| s["id"] == "engine-yards"));
    ui.editor.select_campaign_step(document, index);
    ui.editor.set_campaign_mode(document, "outline");
    ui.settle();
    let context = ui.editor.assistant_context();
    println!("   context:\n{context}");
    ui.check(
        context.contains("engine-yards"),
        "the context names the step in view",
    );
    let new = live_turn(
        &mut ui,
        "Help me come up with this mission. What could it be?",
        false,
    );
    let used = live_tools(&new);
    ui.check(ui.editor.assistant_error().is_none(), "the turn finishes");
    ui.check(
        used.iter().any(|t| t == "read_skill"),
        "it reads the ideation skill",
    );
    ui.check(
        used.iter()
            .any(|t| t == "campaign_read_through" || t == "campaign_outline"),
        "it reads the story around the step",
    );
    ui.check(
        !used
            .iter()
            .any(|t| t == "set_campaign_outline" || t == "generate_image"),
        "it pitches before writing or painting",
    );

    ui.flow("a picture and the outline");
    let new = live_turn(
        &mut ui,
        "I like your recommended take. Paint one picture of its key place (one take, the fast model is fine), look at it, then write the take into this step's outline. Don't save.",
        true,
    );
    let used = live_tools(&new);
    ui.check(ui.editor.assistant_error().is_none(), "the turn finishes");
    ui.check(
        used.iter().any(|t| t == "generate_image"),
        "it paints a picture",
    );
    let images = scratch.join("campaigns/vanguard.utcc/outlines/images");
    let painted: Vec<std::path::PathBuf> = std::fs::read_dir(&images)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .collect();
    ui.check(
        !painted.is_empty(),
        "the picture is written to outlines/images",
    );
    for file in &painted {
        if let Some(name) = file.file_name() {
            let _ = std::fs::copy(file, ui.rig.out.join(name));
        }
    }
    let outline = ui
        .editor
        .campaign_tool(
            "campaign_outline",
            serde_json::json!({"campaign": "vanguard", "step": "engine-yards"}),
        )
        .unwrap_or_default();
    println!(
        "   outline: {}",
        serde_json::to_string_pretty(&outline["outline"]).unwrap_or_default()
    );
    ui.check(
        outline["outline"]["images"]
            .as_array()
            .is_some_and(|i| !i.is_empty()),
        "the outline lists the picture",
    );
    ui.check(
        outline["outline"]["pillars"].is_object() || outline["outline"]["beats"].is_array(),
        "the take is written into the outline",
    );
    ui.settle();
    ui.click("Pictures (1)");
    ui.settle();
    ui.frames(30);
    let _ = ui.shoot("assistant-ideation-pictures");

    let (usage, cost) = ui.editor.assistant_usage();
    println!("   tokens {usage:?}, about ${cost:.3} (and the picture)");
    println!("{}", ui.summary());
    let failures = std::mem::take(&mut ui.failures);
    anyhow::ensure!(
        failures.is_empty(),
        "ideation for real:\n{}",
        failures.join("\n")
    );
    Ok(())
}
