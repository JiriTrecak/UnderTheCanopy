//! Offscreen captures of every screen: `canopy capture-screens --out <folder>
//! [--size <w>x<h>] [--scale <s>]` (docs/captures/m4-screens).
//!
//! The real [`Game`] runs headless: the same flow, models, layouts and pack images as in
//! the window, driven through its intents and actions; matches really load and run on
//! the simulation thread and their frame renders behind the UI. Saves go to a temporary
//! user folder. Multiplayer shows a real server when `CANOPY_MATCH_SERVER` names one (a
//! local match server, `just server`): the capture opens a second client's lobby so the
//! list has a room, joins it, then hosts a lobby with computer and closed seats. No shipped map is a mission, so the mission HUD captures
//! feed a sample mission state (marked `-sample` in their names). The `editor` group
//! renders the editor (`canopy_editor`) offscreen in a few states.

use super::{
    Ctx, Game, Intent, Overlay, Screen,
    match_ui::{MenuPage, MissionHud},
    widgets::SeatField,
};
use crate::{paths::Paths, settings::Settings};
use anyhow::{Context, Result};
use canopy_render::{DeviceOptions, Gpu, Renderer, capture::CAPTURE_FORMAT};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// An sRGB target with a non-sRGB view for the UI, read back as RGBA8.
struct Target {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    ui_view: wgpu::TextureView,
    buffer: wgpu::Buffer,
    size: [u32; 2],
    padded_row: u32,
}

impl Target {
    fn new(gpu: &Gpu, size: [u32; 2]) -> Self {
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("screen capture"),
            size: wgpu::Extent3d {
                width: size[0],
                height: size[1],
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: CAPTURE_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[CAPTURE_FORMAT.remove_srgb_suffix()],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let ui_view = texture.create_view(&wgpu::TextureViewDescriptor {
            format: Some(CAPTURE_FORMAT.remove_srgb_suffix()),
            ..Default::default()
        });
        let padded_row = (size[0] * 4).div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT)
            * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("screen capture readback"),
            size: u64::from(padded_row) * u64::from(size[1]),
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self {
            texture,
            view,
            ui_view,
            buffer,
            size,
            padded_row,
        }
    }

    fn read(&self, gpu: &Gpu) -> Result<Vec<u8>> {
        let mut encoder = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        encoder.copy_texture_to_buffer(
            self.texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &self.buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(self.padded_row),
                    rows_per_image: Some(self.size[1]),
                },
            },
            wgpu::Extent3d {
                width: self.size[0],
                height: self.size[1],
                depth_or_array_layers: 1,
            },
        );
        gpu.queue.submit([encoder.finish()]);
        let (tx, rx) = std::sync::mpsc::channel();
        self.buffer.map_async(wgpu::MapMode::Read, .., move |r| {
            let _ = tx.send(r);
        });
        gpu.device.poll(wgpu::PollType::wait_indefinitely())?;
        rx.recv()??;
        let mut out = Vec::with_capacity((self.size[0] * self.size[1] * 4) as usize);
        {
            let mapped = self.buffer.get_mapped_range(..)?;
            for row in mapped.chunks_exact(self.padded_row as usize) {
                out.extend_from_slice(&row[..self.size[0] as usize * 4]);
            }
        }
        self.buffer.unmap();
        Ok(out)
    }
}

mod ui;
pub(crate) use ui::scratch_package;

mod benches;
mod editor;
mod editor_bench;
mod screens;
use benches::*;
use editor::*;
use screens::*;

struct Rig {
    gpu: Gpu,
    renderer: Renderer,
    target: Target,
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
        let rgba = self.target.read(&self.gpu)?;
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

/// Renders every screen to PNGs in `out` (`only`: one group, `releases` or `multiplayer`).
pub fn run(
    paths: &Paths,
    out: &Path,
    size: [u32; 2],
    scale: f32,
    only: Option<&str>,
) -> Result<()> {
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
        player_name: "Jiri".into(),
        ..Settings::default()
    };
    let mut game = Game::new(paths.clone(), settings, &gpu, None)?;
    game.offline_updates();
    let target = Target::new(&gpu, size);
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
    if let Some(group) = only {
        match group {
            "main-menu" => rig.shoot("main-menu")?,
            "skirmish" => skirmish(&mut rig)?,
            "releases" => releases(&mut rig)?,
            "multiplayer" => multiplayer(&mut rig)?,
            "editor" => editor(&mut rig, &paths)?,
            "blocks" => blocks(&mut rig, &paths)?,
            "editor-layout" => editor_layout(&mut rig, &paths)?,
            "slope" => slope(&mut rig, &paths)?,
            "wood-grave-kit" => wood_grave_kit(&mut rig, &paths)?,
            "lab" => lab(&mut rig, &paths)?,
            "editor-campaigns" => editor_campaigns(&mut rig, &paths)?,
            "atmospheres" => atmospheres(&mut rig, &paths)?,
            "editor-ui" => ui::editor_ui(&mut rig, &paths)?,
            // Times every workbench in use; a benchmark, never in a sweep.
            "editor-bench" => editor_bench::editor_bench(&mut rig, &paths)?,
            "effect-graph" => effect_graph(&mut rig, &paths)?,
            // Real turns with the user's stored key: costs a few cents; never in a sweep.
            "assistant-live" => ui::assistant_live(&mut rig, &paths)?,
            // An ideation session with one painted picture: real turns and a real image.
            "assistant-ideation" => ui::assistant_ideation(&mut rig, &paths)?,
            "settings" => settings_tabs(&mut rig)?,
            "campaign" => campaigns(&mut rig, &paths)?,
            "replays" => {
                start_skirmish(&mut rig)?;
                rig.until("the match", Duration::from_secs(180), |g| g.flow.in_match())?;
                // A minute and a half of match time to replay.
                if let Some(p) = &rig.game.playing {
                    p.game.sim().control(crate::sim::Control::Speed(8.0));
                }
                rig.settle(12.0);
                // The result offers the replay.
                let outcome = canopy_sim::state::Outcome {
                    winner: Some(canopy_content::placement::Owner::Player(0)),
                    defeated: vec![canopy_content::placement::Owner::Player(1)],
                };
                if let Some(playing) = &mut rig.game.playing {
                    playing.outcome = Some(outcome.clone());
                }
                rig.game.decided(Some(outcome), false);
                rig.settle(0.2);
                rig.click("result.save-replay");
                rig.settle(0.2);
                rig.shoot("result-replay-saved")?;
                rig.game.apply(Intent::LeaveMatch);
                rig.settle(0.3);
                replays(&mut rig)?;
            }
            "feedback" => {
                feedback_menu(&mut rig)?;
                start_skirmish(&mut rig)?;
                rig.until("the match", Duration::from_secs(180), |g| g.flow.in_match())?;
                rig.settle(3.0);
                rig.game.apply(Intent::Show(Overlay::GameMenu));
                rig.settle(0.2);
                feedback_match(&mut rig)?;
            }
            other => anyhow::bail!(
                "unknown capture group {other} (main-menu, releases, multiplayer, editor, blocks, lab, neutrals, cameras, settings, feedback, replays, campaign, editor-campaigns)"
            ),
        }
        let _ = std::fs::remove_dir_all(&user);
        println!("{} captures", rig.written.len());
        return Ok(());
    }
    rig.shoot("main-menu")?;
    releases(&mut rig)?;
    settings_tabs(&mut rig)?;
    feedback_menu(&mut rig)?;

    campaigns(&mut rig, &paths)?;

    skirmish(&mut rig)?;
    multiplayer(&mut rig)?;
    a_match(&mut rig)?;

    // Loading a save from the main menu.
    rig.game.open_saves();
    rig.settle(0.2);
    rig.shoot("saves-main-menu")?;
    editor(&mut rig, &paths)?;
    let _ = std::fs::remove_dir_all(&user);
    println!("{} captures", rig.written.len());
    Ok(())
}
