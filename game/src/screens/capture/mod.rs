//! Offscreen captures through the real game: `canopy capture-screens --out <folder>
//! [--size <w>x<h>] [--scale <s>] [--only <group>]` (docs/captures).
//!
//! The real [`Game`] runs headless: the same flow, models, layouts and pack images as in
//! the window, driven through its intents and actions; matches really load and run on
//! the simulation thread and their frame renders behind the UI. Saves go to a temporary
//! user folder and updates never reach the network. Each group ([`GROUPS`]) captures one
//! area: the game's screens (`screens.rs`), the editor's workbenches (`editor.rs`),
//! benches built in memory (`benches.rs`), the editor used by hand (`ui/`) and its
//! timings (`editor_bench.rs`). A development tool: the shipped game has none of it.

use super::{
    Ctx, Game, Intent, Overlay, Screen,
    match_ui::{MenuPage, MissionHud},
    widgets::SeatField,
};
use crate::{paths::Paths, settings::Settings};
use anyhow::{Context, Result};
use canopy_render::{
    DeviceOptions, Gpu, Renderer,
    capture::{CAPTURE_FORMAT, Capture},
};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

mod benches;
mod editor;
mod editor_bench;
mod screens;
mod ui;
pub(crate) use ui::scratch_package;

/// The name the captures play under (shown in lobbies, saves and results).
const PLAYER: &str = "Ash";

/// A capture group: its name for `--only`, what it captures, and whether the full sweep
/// (no `--only`) takes it, in this order.
struct Group {
    name: &'static str,
    run: fn(&mut Rig, &Paths) -> Result<()>,
    sweep: bool,
}

const GROUPS: &[Group] = &[
    Group {
        name: "main-menu",
        run: |rig, _| rig.shoot("main-menu"),
        sweep: true,
    },
    Group {
        name: "releases",
        run: |rig, _| screens::releases(rig),
        sweep: true,
    },
    Group {
        name: "settings",
        run: |rig, _| screens::settings_tabs(rig),
        sweep: true,
    },
    Group {
        name: "feedback-menu",
        run: |rig, _| screens::feedback_menu(rig),
        sweep: true,
    },
    Group {
        name: "campaign",
        run: screens::campaigns,
        sweep: true,
    },
    Group {
        name: "skirmish",
        run: |rig, _| screens::skirmish(rig),
        sweep: true,
    },
    Group {
        name: "multiplayer",
        run: |rig, _| screens::multiplayer(rig),
        sweep: true,
    },
    Group {
        name: "match",
        run: |rig, _| screens::a_match(rig),
        sweep: true,
    },
    Group {
        name: "saves",
        run: |rig, _| screens::saves(rig),
        sweep: true,
    },
    Group {
        name: "editor",
        run: editor::editor,
        sweep: true,
    },
    Group {
        name: "feedback",
        run: |rig, _| screens::feedback(rig),
        sweep: false,
    },
    Group {
        name: "replays",
        run: |rig, _| screens::replays(rig),
        sweep: false,
    },
    Group {
        name: "editor-campaigns",
        run: editor::editor_campaigns,
        sweep: false,
    },
    Group {
        name: "editor-layout",
        run: editor::editor_layout,
        sweep: false,
    },
    Group {
        name: "atmospheres",
        run: editor::atmospheres,
        sweep: false,
    },
    Group {
        name: "effect-graph",
        run: editor::effect_graph,
        sweep: false,
    },
    Group {
        name: "blocks",
        run: benches::blocks,
        sweep: false,
    },
    Group {
        name: "slope",
        run: benches::slope,
        sweep: false,
    },
    Group {
        name: "biome-kit",
        run: benches::biome_kit,
        sweep: false,
    },
    Group {
        name: "lab",
        run: benches::lab,
        sweep: false,
    },
    Group {
        name: "editor-ui",
        run: ui::editor_ui,
        sweep: false,
    },
    // Times every workbench in use: a benchmark.
    Group {
        name: "editor-bench",
        run: editor_bench::editor_bench,
        sweep: false,
    },
    // Real turns with the user's stored key (a few cents), and a real painted picture.
    Group {
        name: "assistant-live",
        run: ui::assistant_live,
        sweep: false,
    },
    Group {
        name: "assistant-ideation",
        run: ui::assistant_ideation,
        sweep: false,
    },
];

struct Rig {
    gpu: Gpu,
    renderer: Renderer,
    target: Capture,
    game: Game,
    size: [u32; 2],
    scale: f32,
    out: PathBuf,
    written: Vec<String>,
}

impl Rig {
    fn frame(&mut self) {
        let mut ctx = Ctx {
            gpu: &self.gpu,
            renderer: &mut self.renderer,
            window: None,
            size: self.size,
            scale: self.scale,
        };
        self.game.update(&mut ctx);
    }

    /// Runs frames for `seconds` of wall time (at least three, so what is placed from
    /// last frame's boxes settles).
    fn settle(&mut self, seconds: f32) {
        let until = Instant::now() + Duration::from_secs_f32(seconds);
        let mut n = 0;
        while n < 3 || Instant::now() < until {
            self.frame();
            std::thread::sleep(Duration::from_millis(16));
            n += 1;
        }
    }

    fn until(&mut self, what: &str, limit: Duration, done: impl Fn(&Game) -> bool) -> Result<()> {
        let start = Instant::now();
        while !done(&self.game) {
            anyhow::ensure!(start.elapsed() < limit, "timed out waiting for {what}");
            self.frame();
            std::thread::sleep(Duration::from_millis(10));
        }
        Ok(())
    }

    /// Renders the last prepared frame and writes it.
    fn write(&mut self, name: &str) -> Result<()> {
        let (view, ui_view) = (self.target.view.clone(), self.target.ui_view.clone());
        let mut ctx = Ctx {
            gpu: &self.gpu,
            renderer: &mut self.renderer,
            window: None,
            size: self.size,
            scale: self.scale,
        };
        self.game.render(&mut ctx, &view, &ui_view);
        self.save(name)
    }

    /// Writes what the target holds.
    fn save(&mut self, name: &str) -> Result<()> {
        let mut encoder = self
            .gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        self.target.copy(&mut encoder);
        self.gpu.queue.submit([encoder.finish()]);
        let rgba = self.target.read(&self.gpu.device)?;
        let path = self.out.join(format!("{name}.png"));
        image::save_buffer(
            &path,
            &rgba,
            self.size[0],
            self.size[1],
            image::ColorType::Rgba8,
        )
        .with_context(|| path.display().to_string())?;
        println!("wrote {}", path.display());
        self.written.push(name.to_string());
        Ok(())
    }

    fn shoot(&mut self, name: &str) -> Result<()> {
        self.frame();
        self.write(name)
    }

    /// Shoots after a UI tweak the game's own frame would undo (sample overlays).
    fn shoot_as_is(&mut self, name: &str) -> Result<()> {
        self.game.prepare_ui(&self.gpu, &mut self.renderer, 1.0);
        self.write(name)
    }

    fn click(&mut self, name: &str) {
        let action = canopy_ui::Action {
            node: None,
            path: None,
            name: Some(name.into()),
            index: None,
            kind: canopy_ui::ActionKind::Click {
                button: canopy_ui::PointerButton::Primary,
                modifiers: canopy_ui::Modifiers::default(),
                count: 1,
            },
        };
        let mut ctx = Ctx {
            gpu: &self.gpu,
            renderer: &mut self.renderer,
            window: None,
            size: self.size,
            scale: self.scale,
        };
        self.game.action(&action, &mut ctx);
    }
}

/// The base package's elements a group's flows need as they are (a test map's layout, a
/// scenery's size): each `(path in the base package, what for)` must be there, else the
/// group stops at its start and says which.
fn require(paths: &Paths, needs: &[(&str, &str)]) -> Result<()> {
    let base = paths.base();
    let missing: Vec<String> = needs
        .iter()
        .filter(|(path, _)| !base.join(path).exists())
        .map(|(path, why)| format!("{path} ({why})"))
        .collect();
    anyhow::ensure!(
        missing.is_empty(),
        "this capture group needs, in the base package: {}",
        missing.join(", ")
    );
    Ok(())
}

/// The id of the first scenery (by file, under the base package's `scenery/`) whose
/// definition has `field`.
fn first_scenery_with(paths: &Paths, field: &str) -> Result<String> {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, out);
            } else if path.extension().is_some_and(|x| x == "json") {
                out.push(path);
            }
        }
    }
    let mut files = Vec::new();
    walk(&paths.base().join("scenery"), &mut files);
    files.sort();
    files
        .iter()
        .filter_map(|f| {
            serde_json::from_str::<serde_json::Value>(&std::fs::read_to_string(f).ok()?).ok()
        })
        .find(|json| json.get(field).is_some())
        .and_then(|json| json["id"].as_str().map(str::to_string))
        .with_context(|| format!("no scenery with a {field}"))
}

/// The editor rendered offscreen into the rig's target, for the editor's groups and the
/// benches. It derefs to the [`canopy_editor::Editor`] it drives.
struct EditorRig<'a> {
    editor: canopy_editor::Editor,
    rig: &'a mut Rig,
    /// The map [`EditorRig::tool`] names when its arguments name none.
    map: Option<String>,
}

impl<'a> EditorRig<'a> {
    fn new(rig: &'a mut Rig, paths: &Paths) -> Self {
        let format = CAPTURE_FORMAT.remove_srgb_suffix();
        let editor =
            canopy_editor::Editor::headless(&rig.gpu, format, crate::app::editor_setup(paths));
        Self {
            editor,
            rig,
            map: None,
        }
    }

    /// One frame with `events`.
    fn frame(&mut self, events: Vec<egui::Event>) {
        let rig = &self.rig;
        self.editor
            .run_headless_with(rig.size, rig.scale, &rig.gpu, events);
        std::thread::sleep(Duration::from_millis(20));
    }

    /// One frame at once.
    fn run(&mut self) {
        let rig = &self.rig;
        self.editor.run_headless(rig.size, rig.scale, &rig.gpu);
    }

    /// `n` frames, a moment apart (worlds build and art decodes on other threads).
    fn settle(&mut self, n: usize) {
        for _ in 0..n {
            let rig = &self.rig;
            self.editor.run_headless(rig.size, rig.scale, &rig.gpu);
            std::thread::sleep(Duration::from_millis(25));
        }
    }

    /// At least `n` frames, and until the check of the latest edits is in.
    fn checked(&mut self, n: usize) {
        let start = Instant::now();
        let mut frames = 0;
        while frames < n || (self.editor.checking() && start.elapsed() < Duration::from_secs(30)) {
            let rig = &self.rig;
            self.editor.run_headless(rig.size, rig.scale, &rig.gpu);
            std::thread::sleep(Duration::from_millis(15));
            frames += 1;
        }
    }

    /// Paints the last frame and writes it.
    fn shoot(&mut self, name: &str) -> Result<()> {
        let gpu = &self.rig.gpu;
        let mut encoder = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        self.editor.paint(&mut encoder, &self.rig.target.ui_view);
        gpu.queue.submit([encoder.finish()]);
        self.rig.save(name)
    }

    /// Shoots once [`EditorRig::checked`] with `n` frames.
    fn shoot_checked(&mut self, n: usize, name: &str) -> Result<()> {
        self.checked(n);
        self.shoot(name)
    }

    /// A target pixel as egui's logical point.
    fn point(&self, x: f32, y: f32) -> egui::Pos2 {
        egui::pos2(x / self.rig.scale, y / self.rig.scale)
    }

    /// A primary click at the target pixel `at`.
    fn click(&mut self, at: (f32, f32)) {
        let p = self.point(at.0, at.1);
        self.frame(vec![egui::Event::PointerMoved(p)]);
        self.frame(vec![press(p, true)]);
        self.frame(vec![press(p, false)]);
        self.frame(vec![]);
    }

    /// A primary drag between target pixels, in twelve steps.
    fn drag(&mut self, from: (f32, f32), to: (f32, f32)) {
        let a = self.point(from.0, from.1);
        self.frame(vec![egui::Event::PointerMoved(a)]);
        self.frame(vec![press(a, true)]);
        for i in 1..=12 {
            let t = i as f32 / 12.0;
            let p = self.point(from.0 + (to.0 - from.0) * t, from.1 + (to.1 - from.1) * t);
            self.frame(vec![egui::Event::PointerMoved(p)]);
        }
        self.frame(vec![press(self.point(to.0, to.1), false)]);
        self.frame(vec![]);
    }

    /// The pointer moved from `a` toward `b` in `steps`, pressed and not let go.
    fn hold_drag(&mut self, a: egui::Pos2, b: egui::Pos2, steps: usize) {
        self.frame(vec![egui::Event::PointerMoved(a)]);
        self.frame(vec![press(a, true)]);
        for i in 1..=steps {
            let t = i as f32 / steps as f32;
            self.frame(vec![egui::Event::PointerMoved(a + (b - a) * t)]);
        }
    }

    /// Escape pressed.
    fn escape(&mut self) {
        self.frame(vec![
            key(egui::Key::Escape, true),
            key(egui::Key::Escape, false),
        ]);
    }

    /// Runs the editor's MCP tool `name`; the bench's map is named when `args` names
    /// none (an `edit` names its documents itself).
    fn tool(&mut self, name: &str, mut args: serde_json::Value) -> Result<serde_json::Value> {
        if let Some(map) = &self.map
            && args.get("map").is_none()
            && name != "edit"
        {
            args["map"] = serde_json::json!(map);
        }
        self.editor
            .run_tool(name, args)
            .map_err(|e| anyhow::anyhow!("{name}: {e}"))
    }
}

impl std::ops::Deref for EditorRig<'_> {
    type Target = canopy_editor::Editor;
    fn deref(&self) -> &Self::Target {
        &self.editor
    }
}

impl std::ops::DerefMut for EditorRig<'_> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.editor
    }
}

/// The primary button at `p`.
fn press(p: egui::Pos2, pressed: bool) -> egui::Event {
    egui::Event::PointerButton {
        pos: p,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    }
}

/// A key without modifiers.
fn key(key: egui::Key, pressed: bool) -> egui::Event {
    egui::Event::Key {
        key,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    }
}

/// Renders the sweep's groups, or the group `only`, to PNGs in `out`.
pub fn run(
    paths: &Paths,
    out: &Path,
    size: [u32; 2],
    scale: f32,
    only: Option<&str>,
) -> Result<()> {
    let groups: Vec<&Group> = match only {
        Some(name) => {
            let group = GROUPS.iter().find(|g| g.name == name);
            vec![group.with_context(|| {
                let names: Vec<&str> = GROUPS.iter().map(|g| g.name).collect();
                format!("unknown capture group {name} ({})", names.join(", "))
            })?]
        }
        None => GROUPS.iter().filter(|g| g.sweep).collect(),
    };
    std::fs::create_dir_all(out)?;
    let gpu = Gpu::headless(DeviceOptions::default())?.context("no GPU adapter")?;
    let user = std::env::temp_dir().join(format!("canopy-capture-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&user);
    std::fs::create_dir_all(&user)?;
    let paths = Paths {
        data: paths.data.clone(),
        user: user.clone(),
        cache: user.join("cache"),
        replays: user.join("replays"),
    };
    // `CANOPY_CAPTURE_CAMPAIGNS=<folder>` installs that folder's campaign packages as the
    // player's, which the campaign group then plays.
    if let Some(folder) = std::env::var_os("CANOPY_CAPTURE_CAMPAIGNS") {
        let folders = canopy_content::campaign::package_folders(Path::new(&folder))
            .map_err(|e| anyhow::anyhow!("{e}"))?;
        for package in folders {
            let name = package.file_name().context("a package folder")?;
            ui::copy_tree(&package, &paths.user_campaigns().join(name))?;
        }
    }
    let look = canopy_scene::Look::load(&paths.data, None)?;
    let environment = canopy_render::Environment::new(&look.biome);
    let renderer = Renderer::new(&gpu, CAPTURE_FORMAT, size, environment);
    let settings = Settings {
        player_name: PLAYER.into(),
        ..Settings::default()
    };
    let mut game = Game::new(paths.clone(), settings, &gpu, None)?;
    game.offline_updates();
    let target = Capture::new(&gpu.device, size[0], size[1]);
    let mut rig = Rig {
        gpu,
        renderer,
        target,
        game,
        size,
        scale,
        out: out.to_path_buf(),
        written: Vec::new(),
    };
    rig.frame();
    rig.shoot("boot")?;
    rig.until("boot", Duration::from_secs(60), Game::booted)?;
    rig.settle(1.2);
    for group in groups {
        (group.run)(&mut rig, &paths).with_context(|| format!("capture group {}", group.name))?;
    }
    let _ = std::fs::remove_dir_all(&user);
    println!("{} captures", rig.written.len());
    Ok(())
}
