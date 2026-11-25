//! The editor used by hand (`canopy capture-screens --only editor-ui`): flows through
//! every workbench driven as a person would, by clicks, typing, keys and drags on the
//! widgets the editor lays out (found by their labels in egui's accessibility tree), each
//! checked for what it should do. It works on a copy of the base package (the asset
//! folders linked, never written), so saving and deleting are tried for real. A failed
//! check is written down with a picture of the moment and the flows go on; the group
//! fails at the end if any check did.

use super::*;
use canopy_editor::{Editor, Widget};

mod assistant;
mod curves;
mod maps;
mod painting;
mod placing;
mod shell;
pub(super) use assistant::{assistant_ideation, assistant_live};
use curves::*;
use maps::*;
use painting::*;
use placing::*;
use shell::*;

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

    /// Clicks the widget named `label`; whether there was one (a failed check if not). A
    /// widget laid out below the view (a long panel) is scrolled up first, as a person
    /// would.
    pub fn click(&mut self, label: &str) -> bool {
        let height = self.rig.size[1] as f32 / self.rig.scale;
        let found = match self.find(label) {
            Some(w) if w.rect.center().y > height => {
                let (role, name) = (w.role.clone(), w.label.clone());
                self.field(|v| v.role == role && v.label == name)
            }
            found => found,
        };
        match found {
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
/// What the flows work on as it is: the test maps they open by name, the unit they rename
/// (it has uses in other files), the assets, soils, biome and scenery whose names, files,
/// clips and size they check.
const FLOWS_NEED: &[(&str, &str)] = &[
    ("maps/test/test-match.utcm", "the map flows' Test Match"),
    (
        "maps/test/test-details.utcm",
        "the detail brush's Test Details",
    ),
    (
        "maps/test/test-movement.utcm",
        "the scatter and ground flows' Test Movement",
    ),
    (
        "maps/test/test-patches.utcm",
        "the patch flows' Test Patches",
    ),
    ("maps/test/test-editor.utcm", "the depth bench Test Editor"),
    ("units/ants/warrior.json", "the Raider the shell renames"),
    ("assets/units/ants-raider", "the asset with a walk clip"),
    (
        "assets/terrain/forest-soil-02-damp-brown",
        "the ground texture searched for",
    ),
    (
        "assets/terrain/forest-soil-31-reference-earth",
        "a soil the ground flows choose",
    ),
    (
        "assets/terrain/forest-soil-36-leaf-litter",
        "a soil the ground flows choose",
    ),
    (
        "assets/terrain/forest-soil-37-moss-ground",
        "the ground stand-in's texture",
    ),
    (
        "landscape/biomes/wood-grave.json",
        "the biome whose soils the ground flows edit",
    ),
    (
        "landscape/atmospheres/wood-grave.json",
        "the atmosphere the shell opens",
    ),
    (
        "scenery/charred/mass-shelf.json",
        "the rock mass the selection flows raise",
    ),
];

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

pub(super) fn copy_tree(from: &Path, to: &Path) -> Result<()> {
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

/// The repository's Combat Lab scenarios, put back as they were when the flows end:
/// the editor mounts them beside the package, so a saved rename writes into them.
struct LabsKept {
    labs: PathBuf,
    copy: PathBuf,
}

impl LabsKept {
    fn new(paths: &Paths) -> Result<Self> {
        let labs = paths.data.join(canopy_content::lab::LABS_FOLDER);
        let copy = paths.user.join("ui-labs");
        let _ = std::fs::remove_dir_all(&copy);
        copy_tree(&labs, &copy)?;
        Ok(Self { labs, copy })
    }
}

impl Drop for LabsKept {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.labs);
        if let Err(error) = copy_tree(&self.copy, &self.labs) {
            tracing::warn!(%error, "editor-ui: the lab scenarios could not be put back");
            return;
        }
        let _ = std::fs::remove_dir_all(&self.copy);
    }
}

pub(super) fn editor_ui(rig: &mut Rig, paths: &Paths) -> Result<()> {
    require(paths, FLOWS_NEED)?;
    let scratch = paths.user.join("ui-base");
    scratch_package(&paths.base(), &scratch)?;
    let _labs = LabsKept::new(paths)?;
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
    // `CANOPY_UI_FLOWS=atmosphere,lights` runs only those (while working on one; later
    // flows may count on what earlier ones left).
    let only = std::env::var("CANOPY_UI_FLOWS").ok();
    let wanted = |name: &str| {
        only.as_deref()
            .is_none_or(|o| o.split(',').any(|n| n == name))
    };
    if wanted("shell") {
        shell_flows(&mut ui, &scratch);
    }
    if wanted("map") {
        map_flows(&mut ui);
    }
    if wanted("reference") {
        reference_flows(&mut ui, &scratch);
    }
    if wanted("select") {
        select_flows(&mut ui);
    }
    if wanted("selection_rules") {
        selection_rules_flows(&mut ui);
    }
    if wanted("light") {
        light_flows(&mut ui);
    }
    if wanted("lock") {
        lock_flows(&mut ui);
    }
    if wanted("decal") {
        decal_flows(&mut ui);
    }
    if wanted("test") {
        test_flows(&mut ui);
    }
    if wanted("last_map") {
        last_map_flows(&mut ui, paths, &scratch);
    }
    if wanted("detail") {
        detail_flows(&mut ui);
    }
    if wanted("scatter") {
        scatter_flows(&mut ui);
    }
    if wanted("brush") {
        brush_flows(&mut ui);
    }
    if wanted("patch") {
        patch_flows(&mut ui);
    }
    if wanted("ground") {
        ground_flows(&mut ui, &scratch);
    }
    if wanted("workbench") {
        workbench_flows(&mut ui);
    }
    if wanted("atmosphere") {
        atmosphere_flows(&mut ui);
    }
    if wanted("outline") {
        outline_flows(&mut ui, &scratch);
    }
    if wanted("close_tab") {
        close_tab_flows(&mut ui, &scratch);
    }
    if wanted("leaving") {
        leaving_flows(&mut ui, &scratch);
    }
    println!("{}", ui.summary());
    let failures = std::mem::take(&mut ui.failures);
    anyhow::ensure!(
        failures.is_empty(),
        "the editor used by hand:\n{}",
        failures.join("\n")
    );
    Ok(())
}

/// The header's unsaved count (0 when nothing is unsaved).
pub(super) fn unsaved(ui: &Ui) -> usize {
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
pub(super) fn load_map(ui: &mut Ui, search: &str, name: &str) -> bool {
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
pub(super) fn click_in_panel(ui: &mut Ui, label: &str) -> bool {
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
pub(super) fn open_dropdown(ui: &mut Ui, label: &str) -> bool {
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
pub(super) fn choose(ui: &mut Ui, label: &str, option: &str) -> bool {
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
pub(super) fn on(ui: &Ui, label: &str) -> bool {
    ui.find(label).is_some_and(|w| w.on)
}

/// Undoes until nothing is unsaved (at most `n` steps).
pub(super) fn undo_all(ui: &mut Ui, n: usize) {
    for _ in 0..n {
        if unsaved(ui) == 0 {
            break;
        }
        ui.key(egui::Key::Z, egui::Modifiers::COMMAND);
        ui.settle();
    }
}

/// The panel's level dropdown (D191's outlines): the level it shows.
pub(super) fn level_shown(ui: &Ui) -> Option<String> {
    ui.widgets()
        .iter()
        .find(|w| w.role == "ComboBox" && w.label == "Level")
        .map(|w| w.value.clone())
}

/// The tick the stage or the lab shows (`… · 18 t / 7.00 s`, `Tick 160 …`).
pub(super) fn shown_tick(ui: &Ui) -> Option<u32> {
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

/// Clicks the lowest widget named `label`: a dialog's button rather than the header's
/// of the same name (Save).
pub(super) fn click_modal(ui: &mut Ui, label: &str) -> bool {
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

/// How many times `needle` appears in the package's JSON documents.
pub(super) fn count_in(root: &Path, needle: &str) -> usize {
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
