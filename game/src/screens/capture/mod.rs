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
