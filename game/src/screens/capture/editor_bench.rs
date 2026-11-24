//! The editor's benchmark (`canopy capture-screens --only editor-bench`): every workbench
//! opened and used as a person would (idle, switching, opening, typing, panning the graph,
//! the stage and the lab running, brushes on a large map, the check after an edit,
//! saving), on a copy of the base package, each frame timed from the interface built to
//! the GPU idle. It prints a table per scenario (frames, CPU mean, p95 and worst, GPU mean
//! and worst) with the costliest spans, and writes it to `<out>/editor-bench.md`. Content
//! is picked from the package itself (the largest effect graph and lab scenario, the
//! first ability with a stage), so no id is named here.

use super::ui::{Sample, Ui, scratch_package};
use super::*;
use crate::telemetry;
use canopy_editor::{Editor, KINDS, Kind};
use serde_json::{Value, json};
use std::fmt::Write as _;

/// One scenario's measured frames and spans.
struct Row {
    name: String,
    samples: Vec<Sample>,
    spans: std::collections::BTreeMap<&'static str, telemetry::SpanTime>,
    /// Wall time of the whole scenario (frames and the driver's pauses).
    wall: Duration,
}

struct Bench<'a> {
    ui: Ui<'a>,
    rows: Vec<Row>,
    started: Instant,
    name: String,
}

impl<'a> Bench<'a> {
    fn begin(&mut self, name: &str) {
        println!("— {name}");
        self.name = name.to_string();
        self.ui.timing = Some(Vec::new());
        let _ = telemetry::span_times();
        self.started = Instant::now();
    }

    fn end(&mut self) {
        let samples = self.ui.timing.take().unwrap_or_default();
        self.rows.push(Row {
            name: std::mem::take(&mut self.name),
            samples,
            spans: telemetry::span_times(),
            wall: self.started.elapsed(),
        });
    }

    /// `n` idle frames, measured as `name`.
    fn idle(&mut self, name: &str, n: usize) {
        self.begin(name);
        self.ui.frames(n);
        self.end();
    }

    /// `n` frames that only draw the viewports again (the window between the interface's
    /// frames), measured as `name`.
    fn again(&mut self, name: &str, n: usize) {
        self.begin(name);
        for _ in 0..n {
            let start = Instant::now();
            let gpu = &self.ui.rig.gpu;
            self.ui.editor.redraw_viewports(gpu);
            let mut encoder = gpu
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
            self.ui
                .editor
                .paint(&mut encoder, &self.ui.rig.target.ui_view);
            gpu.queue.submit([encoder.finish()]);
            let submitted = Instant::now();
            let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
            if let Some(samples) = &mut self.ui.timing {
                samples.push(Sample {
                    cpu: submitted - start,
                    gpu: submitted.elapsed(),
                    at_once: false,
                });
            }
            std::thread::sleep(Duration::from_millis(12));
        }
        self.end();
    }
}

fn ms(d: Duration) -> f32 {
    d.as_secs_f32() * 1000.0
}

fn table(rows: &[Row]) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "| scenario | frames | next at once | cpu mean | cpu p95 | cpu max | gpu mean | gpu max | wall s | costliest spans (total ms / max ms) |"
    );
    let _ = writeln!(out, "|---|---|---|---|---|---|---|---|---|---|");
    for row in rows.iter().filter(|r| !r.samples.is_empty()) {
        let n = row.samples.len().max(1);
        let mut cpu: Vec<f32> = row.samples.iter().map(|s| ms(s.cpu)).collect();
        cpu.sort_by(f32::total_cmp);
        let mean = |v: &[f32]| v.iter().sum::<f32>() / n as f32;
        let gpu: Vec<f32> = row.samples.iter().map(|s| ms(s.gpu)).collect();
        let p95 = cpu
            .get((cpu.len() * 95 / 100).min(cpu.len().saturating_sub(1)))
            .copied()
            .unwrap_or(0.0);
        let mut spans: Vec<_> = row
            .spans
            .iter()
            .filter(|(name, _)| !matches!(**name, "editor_frame" | "editor_paint"))
            .collect();
        spans.sort_by_key(|s| std::cmp::Reverse(s.1.total));
        let spans: Vec<String> = spans
            .iter()
            .take(10)
            .map(|(name, t)| format!("{name} {:.1}/{:.1}", ms(t.total), ms(t.max)))
            .collect();
        let _ = writeln!(
            out,
            "| {} | {} | {}% | {:.2} | {:.2} | {:.2} | {:.2} | {:.2} | {:.1} | {} |",
            row.name,
            row.samples.len(),
            100 * row.samples.iter().filter(|s| s.at_once).count() / n,
            mean(&cpu),
            p95,
            cpu.last().copied().unwrap_or(0.0),
            mean(&gpu),
            gpu.iter().copied().fold(0.0, f32::max),
            row.wall.as_secs_f32(),
            spans.join(", ")
        );
    }
    out
}

/// The elements the editor `editor` lists (MCP's list_elements).
fn elements(ui: &mut Ui, editor: &str) -> Vec<Value> {
    match ui
        .editor
        .run_tool("list_elements", json!({ "editor": editor }))
    {
        Ok(Value::Array(list)) => list,
        Ok(value) => value
            .as_object()
            .and_then(|o| o.values().find_map(Value::as_array))
            .cloned()
            .unwrap_or_default(),
        Err(error) => {
            println!("  list_elements {editor}: {error}");
            Vec::new()
        }
    }
}

fn field<'v>(element: &'v Value, name: &str) -> &'v str {
    element.get(name).and_then(Value::as_str).unwrap_or("")
}

/// The element whose document is the largest file (the busiest one to show).
fn largest(base: &Path, list: &[Value], pick: impl Fn(&Value) -> bool) -> Option<Value> {
    list.iter()
        .filter(|e| pick(e))
        .max_by_key(|e| {
            let document = field(e, "document");
            let path = match document.strip_prefix("@labs/") {
                Some(lab) => base.join("..").join("labs").join(lab),
                None => base.join(document),
            };
            std::fs::metadata(path).map(|m| m.len()).unwrap_or(0)
        })
        .cloned()
}

/// Frames until the map's world is built again and shown (at most `limit`).
fn until_built(b: &mut Bench, limit: Duration) {
    let started = Instant::now();
    b.ui.frames(3);
    while b.ui.editor.map_building() && started.elapsed() < limit {
        b.ui.frames(1);
    }
    b.ui.frames(2);
    println!("    shown after {:.0} ms", ms(started.elapsed()));
}

/// The map at `root` in the Generated view: tool clicks, a Raise click and a stroke, each
/// measured until the world shows it.
fn world_rows(b: &mut Bench, root: &str, name: &str) {
    let document = format!("{root}/map.json");
    b.ui.editor.select(Kind::Maps);
    b.ui.editor.open_document(&document);
    b.ui.settle();
    b.ui.editor.set_block_view("generated");
    b.begin(&format!("{name} open generated"));
    until_built(b, Duration::from_secs(60));
    b.end();
    b.idle(&format!("{name} generated idle"), 30);
    let view = egui::pos2(690.0, 560.0);
    b.begin(&format!("{name} tool clicks"));
    for category in ["Levels", "Edges", "Kinds", "Map", "Select"] {
        b.ui.click(category);
        b.ui.frames(4);
    }
    until_built(b, Duration::from_secs(60));
    b.end();
    b.ui.editor.set_block_tool("raise");
    b.ui.frames(4);
    until_built(b, Duration::from_secs(60));
    b.begin(&format!("{name} raise click"));
    b.ui.click_at(view, egui::PointerButton::Primary);
    until_built(b, Duration::from_secs(60));
    b.end();
    b.begin(&format!("{name} raise stroke"));
    b.ui.drag(
        view,
        view + egui::vec2(160.0, 40.0),
        egui::PointerButton::Primary,
    );
    until_built(b, Duration::from_secs(60));
    b.end();
    b.ui.editor.undo_all();
    b.ui.settle();
    until_built(b, Duration::from_secs(60));
    // The same in the blocks.
    b.ui.editor.set_block_view("blocks");
    b.ui.settle();
    b.begin(&format!("{name} blocks raise click"));
    b.ui.click_at(view, egui::PointerButton::Primary);
    until_built(b, Duration::from_secs(60));
    b.end();
    b.begin(&format!("{name} blocks raise stroke"));
    b.ui.drag(
        view,
        view + egui::vec2(160.0, 40.0),
        egui::PointerButton::Primary,
    );
    until_built(b, Duration::from_secs(60));
    b.end();
    b.ui.editor.undo_all();
    b.ui.settle();
}

/// A drag measured as a person makes one: pressed at `from`, moved to `to` over `steps`
/// frames (about half a second), then let go. Two rows: `<name> drag` (the frames while
/// it moves) and `<name> release` (from letting go until the world shows it, its wall time
/// the release's settle).
fn gesture(
    b: &mut Bench,
    name: &str,
    from: egui::Pos2,
    to: egui::Pos2,
    button: egui::PointerButton,
    modifiers: egui::Modifiers,
    steps: usize,
) {
    let press = |pos, pressed| egui::Event::PointerButton {
        pos,
        button,
        pressed,
        modifiers,
    };
    b.ui.send(vec![
        egui::Event::ModifiersChanged(modifiers),
        egui::Event::PointerMoved(from),
    ]);
    b.begin(&format!("{name} drag"));
    b.ui.send(vec![press(from, true)]);
    for i in 1..=steps {
        let t = i as f32 / steps as f32;
        b.ui.send(vec![egui::Event::PointerMoved(from + (to - from) * t)]);
    }
    b.end();
    b.begin(&format!("{name} release"));
    b.ui.send(vec![press(to, false)]);
    b.ui.send(vec![egui::Event::ModifiersChanged(egui::Modifiers::NONE)]);
    until_built(b, Duration::from_secs(60));
    b.end();
}

/// A key pressed and the world shown again after it, measured as `name`.
fn keyed(b: &mut Bench, name: &str, key: egui::Key, modifiers: egui::Modifiers) {
    b.begin(name);
    b.ui.key(key, modifiers);
    until_built(b, Duration::from_secs(60));
    b.end();
}

/// A toolbar button clicked and the world shown again after it, measured as `name`.
fn clicked(b: &mut Bench, name: &str, label: &str) {
    b.begin(name);
    b.ui.click(label);
    until_built(b, Duration::from_secs(60));
    b.end();
}

/// The curve of `tool`'s list (`map_outlines`, `map_rivers`, `map_hills`) with at least
/// three points, not a lake, whose point lies nearest the map's middle (a frame round the
/// map would be dragged off it): its id and that point.
fn first_curve(ui: &mut Ui, map: &str, tool: &str, key: &str) -> Option<(String, [f32; 2])> {
    let size = ui.editor.map_size().unwrap_or(256) as f32;
    let list = ui
        .editor
        .run_tool(tool, json!({"map": map, "op": "list"}))
        .ok()?;
    list[key]
        .as_array()?
        .iter()
        .filter(|c| c["kind"] != "water")
        .filter_map(|c| {
            let points = c["points"].as_array()?;
            if points.len() < 3 {
                return None;
            }
            let id = c["id"].as_str()?.to_string();
            points
                .iter()
                .filter_map(|p| Some([p[0].as_f64()? as f32, p[1].as_f64()? as f32]))
                .map(|p| (id.clone(), p))
                .min_by(|a, b| {
                    let d = |p: [f32; 2]| (p[0] - size / 2.0).hypot(p[1] - size / 2.0);
                    d(a.1).total_cmp(&d(b.1))
                })
        })
        .min_by(|a, b| {
            let d = |p: [f32; 2]| (p[0] - size / 2.0).hypot(p[1] - size / 2.0);
            d(a.1).total_cmp(&d(b.1))
        })
}

/// Editing a real map (`CANOPY_BENCH=editing`, the maps in `CANOPY_BENCH_MAPS`, default
/// `test-match`): a curve's point dragged in Layout (outline, river, hill), a base
/// moved, undo and redo, the modes switched, Keep detail on, and in Terrain and Detail a
/// sculpt, a ground paint and a scatter stroke; every drag and every release timed until
/// the world shows it.
fn editing_rows(b: &mut Bench, scratch: &Path, root: &str, name: &str) {
    use egui::{Key, Modifiers, PointerButton};
    let document = format!("{root}/map.json");
    b.ui.editor.select(Kind::Maps);
    b.ui.editor.open_document(&document);
    b.ui.settle();
    b.begin(&format!("{name} open"));
    until_built(b, Duration::from_secs(120));
    b.end();
    let size = b.ui.editor.map_size().unwrap_or(256) as f32;
    let middle = [size / 2.0, size / 2.0];
    let cmd = Modifiers::COMMAND;
    let redo = Modifiers {
        shift: true,
        ..Modifiers::COMMAND
    };

    // Layout: the whole map on the sheet.
    b.ui.editor.set_block_tool("layout");
    b.ui.settle();
    until_built(b, Duration::from_secs(60));
    b.ui.editor.set_layout_view(middle, 3.5);
    b.ui.frames(6);
    b.idle(&format!("{name} layout idle"), 30);
    if let Some(p) = b.ui.editor.map_screen_point([middle[0], 0.0, middle[1]]) {
        gesture(
            b,
            &format!("{name} layout pan"),
            p,
            p + egui::vec2(120.0, 60.0),
            PointerButton::Middle,
            Modifiers::NONE,
            30,
        );
        b.ui.editor.set_layout_view(middle, 3.5);
        b.ui.frames(4);
    }
    // A curve's point, dragged about 6 m.
    for (kind, tool, key) in [
        ("outline", "map_outlines", "outlines"),
        ("river", "map_rivers", "rivers"),
        ("hill", "map_hills", "hills"),
    ] {
        let Some((id, at)) = first_curve(&mut b.ui, name, tool, key) else {
            println!("  {name}: no {kind}");
            continue;
        };
        b.ui.editor.set_layout_view(at, 6.0);
        b.ui.editor.hold_curve(kind, &id);
        b.ui.frames(4);
        let Some(p) = b.ui.editor.map_screen_point([at[0], 0.0, at[1]]) else {
            continue;
        };
        let before =
            b.ui.editor
                .run_tool(tool, json!({"map": name, "op": "list"}));
        gesture(
            b,
            &format!("{name} {kind} point"),
            p,
            p + egui::vec2(30.0, 20.0),
            PointerButton::Primary,
            Modifiers::NONE,
            30,
        );
        let after =
            b.ui.editor
                .run_tool(tool, json!({"map": name, "op": "list"}));
        println!("    {kind} {id} moved: {}", before.ok() != after.ok());
        keyed(b, &format!("{name} {kind} undo"), Key::Z, cmd);
        keyed(b, &format!("{name} {kind} redo"), Key::Z, redo);
        b.ui.escape();
        b.ui.escape();
    }
    // A base moved with Select.
    let bases = std::fs::read_to_string(scratch.join(&document))
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|m| m["bases"].as_array().cloned())
        .unwrap_or_default();
    let base = bases
        .iter()
        .find_map(|v| Some([v["x"].as_f64()? as f32, v["z"].as_f64()? as f32]));
    if let Some(at) = base {
        b.ui.editor.set_block_tool("select");
        b.ui.editor.set_layout_view(at, 6.0);
        b.ui.frames(4);
        if let Some(p) = b.ui.editor.map_screen_point([at[0], 0.0, at[1]]) {
            b.ui.click_at(p, PointerButton::Primary);
            b.ui.settle();
            gesture(
                b,
                &format!("{name} base move"),
                p,
                p + egui::vec2(48.0, 24.0),
                PointerButton::Primary,
                Modifiers::NONE,
                30,
            );
            keyed(b, &format!("{name} base undo"), Key::Z, cmd);
            b.ui.escape();
        }
    } else {
        println!("  {name}: no base");
    }
    // The modes switched by their buttons.
    b.ui.editor.set_layout_view(middle, 3.5);
    clicked(b, &format!("{name} to Terrain"), "Terrain");
    clicked(b, &format!("{name} to Detail"), "Detail");
    b.idle(&format!("{name} detail idle"), 30);
    clicked(b, &format!("{name} to Layout"), "Layout");
    // Keep detail, and a curve's point dragged beside the generated world.
    keyed(
        b,
        &format!("{name} keep detail on"),
        Key::V,
        Modifiers::NONE,
    );
    b.ui.frames(20);
    until_built(b, Duration::from_secs(60));
    b.idle(&format!("{name} keep detail idle"), 30);
    if let Some((id, at)) = first_curve(&mut b.ui, name, "map_outlines", "outlines") {
        b.ui.editor.hold_curve("outline", &id);
        b.ui.editor.set_layout_view(at, 6.0);
        b.ui.frames(6);
        if let Some(p) = b.ui.editor.map_screen_point([at[0], 0.0, at[1]]) {
            gesture(
                b,
                &format!("{name} keep detail outline point"),
                p,
                p + egui::vec2(30.0, 20.0),
                PointerButton::Primary,
                Modifiers::NONE,
                30,
            );
            // The generated world follows a moment later.
            b.begin(&format!("{name} keep detail follows"));
            let started = Instant::now();
            b.ui.frames(4);
            while (b.ui.editor.map_building() || started.elapsed() < Duration::from_millis(2600))
                && started.elapsed() < Duration::from_secs(60)
            {
                b.ui.frames(1);
            }
            b.end();
            keyed(b, &format!("{name} keep detail undo"), Key::Z, cmd);
        }
        b.ui.escape();
    }
    keyed(
        b,
        &format!("{name} keep detail off"),
        Key::V,
        Modifiers::NONE,
    );
    // Terrain and Detail: strokes in the 3D view.
    let (w, h) = (
        b.ui.rig.size[0] as f32 / b.ui.rig.scale,
        b.ui.rig.size[1] as f32 / b.ui.rig.scale,
    );
    let from = egui::pos2(w * 0.35, h * 0.55);
    let to = egui::pos2(w * 0.5, h * 0.6);
    for (tool, label) in [
        ("shape:raise", "sculpt"),
        ("ground", "ground paint"),
        ("scatter", "scatter"),
    ] {
        b.ui.editor.set_block_tool(tool);
        b.ui.settle();
        until_built(b, Duration::from_secs(60));
        b.ui.editor.set_map_camera(middle, 90.0, 0.0, 0.95);
        b.ui.frames(4);
        until_built(b, Duration::from_secs(60));
        gesture(
            b,
            &format!("{name} {label} stroke"),
            from,
            to,
            PointerButton::Primary,
            Modifiers::NONE,
            30,
        );
        keyed(b, &format!("{name} {label} undo"), Key::Z, cmd);
    }
    b.ui.editor.undo_all();
    b.ui.settle();
    until_built(b, Duration::from_secs(60));
}

pub(super) fn editor_bench(rig: &mut Rig, paths: &Paths) -> Result<()> {
    require(
        paths,
        &[
            (
                "maps/test/test-match.utcm",
                "the map whose curves are dragged",
            ),
            ("maps/test/test-movement.utcm", "a map searched for"),
            ("maps/test/test-details.utcm", "a map searched for"),
        ],
    )?;
    telemetry::time_spans(true);
    let scratch = paths.user.join("bench-base");
    scratch_package(&paths.base(), &scratch)?;
    let mut setup = crate::app::editor_setup(paths);
    setup.base = scratch.clone();
    let format = CAPTURE_FORMAT.remove_srgb_suffix();
    let editor = Editor::headless(&rig.gpu, format, setup);
    let out = rig.out.clone();
    let mut bench = Bench {
        ui: Ui::new(rig, editor),
        rows: Vec::new(),
        started: Instant::now(),
        name: String::new(),
    };
    bench.ui.settle();
    let base = paths.base();
    let b = &mut bench;
    // `CANOPY_BENCH=map,graph` runs only the sections named.
    let wanted = std::env::var("CANOPY_BENCH").ok();
    let on = |section: &str| {
        wanted
            .as_deref()
            .is_none_or(|w| w.split(',').any(|s| s.trim() == section))
    };

    // Idle: nothing changes, frame after frame.
    for kind in KINDS.into_iter().filter(|_| on("idle")) {
        b.ui.editor.select(kind);
        b.ui.editor.open_first(1);
        b.ui.settle();
        b.ui.frames(20);
        b.idle(&format!("idle {kind:?}"), 60);
        if matches!(kind, Kind::Maps | Kind::Units) {
            b.again(&format!("viewports again {kind:?}"), 60);
        }
    }

    // Switching workbenches by the rail.
    b.begin("switch workbenches");
    for _ in 0..if on("switch") { 2 } else { 0 } {
        for kind in KINDS {
            b.ui.click(kind.label());
        }
    }
    b.end();

    // Opening documents: the units one after another.
    let units = elements(&mut b.ui, "units");
    b.ui.editor.select(Kind::Units);
    b.ui.settle();
    b.begin("open 12 units");
    for unit in units.iter().take(if on("open") { 12 } else { 0 }) {
        b.ui.editor.open_document(field(unit, "document"));
        b.ui.frames(3);
    }
    b.end();

    // Typing in a form: a unit's Form, characters into its first text field.
    if let Some(unit) = units.first().filter(|_| on("form")) {
        b.ui.editor.open_document(field(unit, "document"));
        b.ui.settle();
        b.ui.editor.show_sheet("form");
        b.ui.settle();
        let text =
            b.ui.widgets()
                .iter()
                .find(|w| w.role.contains("TextInput") && !w.value.is_empty())
                .cloned();
        if let Some(text) = text {
            b.ui.click_at(text.rect.center(), egui::PointerButton::Primary);
            b.ui.key(egui::Key::End, egui::Modifiers::NONE);
            b.begin("type in a form");
            for c in "abcdefghijkl".chars() {
                b.ui.type_text(&c.to_string());
            }
            b.end();
            b.idle("form after typing (check catching up)", 30);
        } else {
            println!("  no text field in the form");
        }
        b.ui.editor.show_sheet("none");
        b.ui.editor.undo_all();
        b.ui.settle();
    }

    // An edit and the check after it, then saving it.
    if let Some(unit) = units.first().filter(|_| on("check")) {
        let document = field(unit, "document").to_string();
        b.begin("edit + check");
        let started = Instant::now();
        let _ = b.ui.editor.run_step(
            "bench",
            vec![canopy_editor::Command::Set {
                document: document.clone(),
                pointer: "/bench".into(),
                value: json!(1),
                at: None,
            }],
        );
        b.ui.settle();
        println!("  check after an edit: {:.0} ms", ms(started.elapsed()));
        b.end();
        b.begin("save");
        let _ = b.ui.editor.run_tool("save", json!({ "force": true }));
        b.ui.frames(4);
        b.end();
    }

    // The effect graph: its node previews looping, and the canvas panned.
    let effects = elements(&mut b.ui, "effects");
    let graph = largest(&base, &effects, |e| {
        std::fs::read_to_string(base.join(field(e, "document")))
            .is_ok_and(|t| t.contains("\"graph\""))
    });
    if let Some(effect) = graph.as_ref().filter(|_| on("graph")) {
        println!("  graph: {}", field(effect, "document"));
        b.ui.editor.select(Kind::Effects);
        b.ui.editor.open_document(field(effect, "document"));
        b.ui.editor.show_graph();
        b.ui.settle();
        b.ui.frames(40);
        b.idle("effect graph (previews looping)", 90);
        let (w, h) = (
            b.ui.rig.size[0] as f32 / b.ui.rig.scale,
            b.ui.rig.size[1] as f32 / b.ui.rig.scale,
        );
        b.begin("effect graph pan");
        for _ in 0..3 {
            b.ui.drag(
                egui::pos2(w * 0.45, h * 0.8),
                egui::pos2(w * 0.55, h * 0.75),
                egui::PointerButton::Middle,
            );
        }
        b.end();
        b.ui.editor.open_stage(field(effect, "id"));
        b.ui.settle();
        b.ui.editor.stage_cast();
        b.idle("effect stage playing", 90);
    }

    // The ability stage casting.
    let abilities = elements(&mut b.ui, "abilities");
    if let Some(ability) = abilities.first().filter(|_| on("stage")) {
        b.ui.editor.select(Kind::Abilities);
        b.ui.editor.open_stage(field(ability, "id"));
        b.ui.settle();
        b.ui.frames(20);
        b.ui.editor.stage_cast();
        b.idle("ability stage casting", 90);
        // The cast over, the stage stands still.
        b.ui.frames(200);
        b.idle("ability stage paused", 60);
        b.again("ability stage paused viewports again", 60);
    }

    // The Combat Lab running its largest scenario.
    let labs = elements(&mut b.ui, "lab");
    if let Some(lab) = largest(&base, &labs, |_| true).filter(|_| on("lab")) {
        let document = field(&lab, "document").to_string();
        println!("  lab: {document}");
        b.ui.editor.select(Kind::Lab);
        b.ui.editor.open_document(&document);
        b.ui.settle();
        b.ui.frames(10);
        b.idle("lab paused", 60);
        b.again("lab paused viewports again", 60);
        if b.ui.find("Play").is_some() {
            b.ui.click("Play");
            b.idle("lab running", 120);
            b.ui.click("Pause");
        }
    }

    // Campaigns: the steps, and the read-through.
    let campaigns = elements(&mut b.ui, "campaigns");
    if let Some(campaign) = campaigns.first().filter(|_| on("campaign")) {
        let document = field(campaign, "document").to_string();
        b.ui.editor.select(Kind::Campaigns);
        b.ui.editor.open_document(&document);
        b.ui.settle();
        b.idle("campaign steps", 60);
        b.ui.editor.set_campaign_mode(&document, "read-through");
        b.ui.settle();
        b.idle("campaign read-through", 60);
        b.ui.editor.set_campaign_mode(&document, "steps");
    }

    // The assistant beside an editor.
    if on("assistant") {
        b.ui.editor.set_assistant(true);
        b.ui.settle();
        b.idle("assistant open", 60);
        b.ui.editor.set_assistant(false);
    }

    // Maps: a large map, idle, a brush stroke and the world regenerating.
    let created = on("map").then(|| {
        b.ui.editor.run_tool(
            "create_map",
            json!({"id": "bench-large", "name": "Bench", "size": 1024, "folder": "skirmish"}),
        )
    });
    match created.unwrap_or(Err("skipped".into())) {
        Ok(_) => {
            b.ui.editor.select(Kind::Maps);
            b.ui.editor
                .open_document("maps/skirmish/bench-large.utcm/map.json");
            b.ui.settle();
            b.ui.frames(30);
            b.idle("map 1024 idle", 60);
            b.again("map 1024 viewports again", 60);
            let (w, h) = (
                b.ui.rig.size[0] as f32 / b.ui.rig.scale,
                b.ui.rig.size[1] as f32 / b.ui.rig.scale,
            );
            b.ui.editor.set_block_tool("raise");
            b.begin("map 1024 raise strokes");
            for i in 0..3 {
                let y = h * (0.4 + 0.1 * i as f32);
                b.ui.drag(
                    egui::pos2(w * 0.4, y),
                    egui::pos2(w * 0.6, y + 20.0),
                    egui::PointerButton::Primary,
                );
            }
            b.end();
            b.idle("map 1024 after strokes", 60);
            b.ui.editor.set_block_view("split");
            b.ui.settle();
            b.ui.frames(60);
            b.idle("map 1024 split idle", 60);
            b.ui.editor.set_block_view("blocks");
        }
        Err(error) => println!("  create_map: {error}"),
    }

    // The generated world of the shipped maps (`world`): tool clicks, a Raise click and a
    // stroke in the Generated view, the world regenerating after each.
    if on("world") {
        let maps = elements(&mut b.ui, "maps");
        for search in ["test-movement", "test-details"] {
            let Some(map) = maps
                .iter()
                .find(|m| field(m, "document").contains(&format!("/{search}.utcm/")))
            else {
                println!("  no map {search}");
                continue;
            };
            let root = field(map, "document")
                .rsplit_once('/')
                .map_or("", |(root, _)| root)
                .to_string();
            world_rows(b, &root, search);
        }
    }

    // Editing real maps (`editing`): only when asked, as its maps are the lab's.
    if wanted
        .as_deref()
        .is_some_and(|w| w.split(',').any(|s| s.trim() == "editing"))
    {
        let names = std::env::var("CANOPY_BENCH_MAPS").unwrap_or_else(|_| "test-match".into());
        let maps = elements(&mut b.ui, "maps");
        for search in names.split(',').map(str::trim) {
            let Some(map) = maps
                .iter()
                .find(|m| field(m, "document").contains(&format!("/{search}.utcm/")))
            else {
                println!("  no map {search}");
                continue;
            };
            let root = field(map, "document")
                .rsplit_once('/')
                .map_or("", |(root, _)| root)
                .to_string();
            editing_rows(b, &scratch, &root, search);
        }
    }

    let table = table(&bench.rows);
    println!("\n{table}");
    // Every span of every scenario, for digging.
    let mut details = String::new();
    for row in bench.rows.iter().filter(|r| !r.samples.is_empty()) {
        let _ = writeln!(details, "\n## {}\n", row.name);
        let mut spans: Vec<_> = row.spans.iter().collect();
        spans.sort_by_key(|s| std::cmp::Reverse(s.1.total));
        for (name, t) in spans {
            let _ = writeln!(
                details,
                "- {name}: {} × total {:.1} ms, max {:.1} ms",
                t.count,
                ms(t.total),
                ms(t.max)
            );
        }
    }
    std::fs::write(out.join("editor-bench.md"), format!("{table}{details}"))?;
    telemetry::time_spans(false);
    let _ = std::fs::remove_dir_all(&scratch);
    Ok(())
}
