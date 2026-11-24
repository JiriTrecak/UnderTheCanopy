//! The egui debug overlay (renderer §6: egui is for debug and tuning only): frame rate,
//! CPU and per-pass GPU timings, the simulation's tick cost, what the computer players
//! are doing, switches for render features and the old match tools (speed, reveal map,
//! fog perspective; single player only). F9 (or Ctrl+F3, the old binding) toggles it.

use canopy_render::{FrameReport, Quality};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use winit::{event::WindowEvent, window::Window};

/// What the overlay shows this frame.
#[derive(Default)]
pub struct Stats {
    pub fps: f32,
    pub frame_ms: f32,
    pub frame_max_ms: f32,
    pub report: FrameReport,
    /// The latest sampled frame's GPU time, submit to idle (trustworthy; D34).
    pub gpu_frame_ms: Option<f32>,
    pub live_ms: f32,
    pub ui_ms: f32,
    pub tick: u32,
    /// Mean step, view and present cost of the snapshots at hand, ms.
    pub tick_cost: [f32; 3],
    pub slowdowns: u32,
    pub decided: bool,
    pub late_frames: u32,
    pub units: u32,
    pub buildings: u32,
    pub selected: usize,
    pub ai: Option<Arc<Vec<canopy_sim::ai::Summary>>>,
    pub sent: Vec<String>,
    /// A networked match: speed and vision follow the server (old `remote`).
    pub networked: bool,
    /// The match's players (slot, name) for the fog perspective.
    pub players: Vec<(u8, String)>,
}

/// Frame times between the overlay's samples (twice a second).
pub struct FrameMeter {
    frames: u32,
    sum: f32,
    max: f32,
    since: Instant,
    /// Late frames counted at the last sample.
    late_before: u32,
}

impl FrameMeter {
    pub fn new(now: Instant) -> Self {
        Self {
            frames: 0,
            sum: 0.0,
            max: 0.0,
            since: now,
            late_before: 0,
        }
    }

    /// Counts a frame of `dt_ms`; twice a second it writes the rate, the mean and the
    /// longest frame into `stats` and logs them with the frames shown late (`late`, a
    /// running count).
    pub fn frame(&mut self, stats: &mut Stats, dt_ms: f32, now: Instant, late: u32) {
        self.frames += 1;
        self.sum += dt_ms;
        self.max = self.max.max(dt_ms);
        if now - self.since < Duration::from_millis(500) {
            return;
        }
        let frames = self.frames.max(1) as f32;
        stats.fps = 1000.0 * frames / self.sum.max(1.0);
        stats.frame_ms = self.sum / frames;
        stats.frame_max_ms = self.max;
        tracing::debug!(
            fps = stats.fps.round(),
            frame_max_ms = self.max.round(),
            late = late - self.late_before,
            "frame"
        );
        *self = Self {
            late_before: late,
            ..Self::new(now)
        };
    }
}

/// The old performance window's match tools: speed, reveal map, fog perspective.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MatchTools {
    /// Simulation speed (one of `sim::SPEEDS`).
    pub speed: f32,
    /// Show everything (visual only: commands and the HUD keep the player's view).
    pub reveal: bool,
    /// Whose fog the picture shows when not revealed; `None` for an observer's own view.
    pub perspective: Option<u8>,
    /// Show the power network on the ground (D66), as while placing a building that
    /// needs it. Visual only, so it works in network matches too.
    pub network: bool,
}

/// What the overlay changed this frame.
#[derive(Debug, Default)]
pub struct Changes {
    pub quality: Option<Quality>,
    /// The AI section is open (the simulation then computes summaries).
    pub wants_ai: bool,
    pub tools: Option<MatchTools>,
}

pub struct Debug {
    pub open: bool,
    ctx: egui::Context,
    state: egui_winit::State,
    renderer: egui_wgpu::Renderer,
    jobs: Vec<egui::ClippedPrimitive>,
    screen: egui_wgpu::ScreenDescriptor,
}

impl Debug {
    /// An overlay drawing into `format` targets (the non-sRGB view of the surface).
    pub fn new(window: &Window, device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let ctx = egui::Context::default();
        let state = egui_winit::State::new(
            ctx.clone(),
            egui::ViewportId::ROOT,
            window,
            Some(window.scale_factor() as f32),
            None,
            None,
        );
        let renderer =
            egui_wgpu::Renderer::new(device, format, egui_wgpu::RendererOptions::default());
        Self {
            open: false,
            ctx,
            state,
            renderer,
            jobs: Vec::new(),
            screen: egui_wgpu::ScreenDescriptor {
                size_in_pixels: [1, 1],
                pixels_per_point: 1.0,
            },
        }
    }

    /// Feeds a window event; returns whether egui wants it (only while open).
    pub fn event(&mut self, window: &Window, event: &WindowEvent) -> bool {
        if !self.open {
            return false;
        }
        self.state.on_window_event(window, event).consumed
    }

    /// Builds the overlay for this frame; returns what its switches changed.
    pub fn run(
        &mut self,
        window: &Window,
        gpu: &canopy_render::Gpu,
        stats: &Stats,
        quality: Quality,
        tools: MatchTools,
    ) -> Changes {
        self.jobs.clear();
        if !self.open {
            return Changes::default();
        }
        let input = self.state.take_egui_input(window);
        let mut changed = None;
        let mut wants_ai = false;
        let mut new_tools = None;
        let output = self.ctx.run_ui(input, |ui| {
            let ctx = ui.ctx().clone();
            egui::Window::new("Debug (F9)")
                .default_pos([12.0, 120.0])
                .default_width(360.0)
                .show(&ctx, |ui| {
                    ui.heading(format!("{:.0} fps", stats.fps));
                    ui.label(match stats.gpu_frame_ms {
                        Some(ms) => format!("GPU {ms:.2} ms a frame (sampled)"),
                        None => "GPU –".to_owned(),
                    });
                    ui.label(format!(
                        "frame {:.2} ms (max {:.1}) · render CPU {:.2} ms · live {:.2} ms · ui {:.2} ms",
                        stats.frame_ms, stats.frame_max_ms, stats.report.cpu_total_ms, stats.live_ms, stats.ui_ms
                    ));
                    ui.label(format!(
                        "draws {} · actors {} visible {} · shadow casters {}",
                        stats.report.draws,
                        stats.report.actors.instances,
                        stats.report.actors.visible,
                        stats.report.actors.shadow_casters
                    ));
                    egui::CollapsingHeader::new("Passes").default_open(true).show(ui, |ui| {
                        egui::Grid::new("passes").striped(true).show(ui, |ui| {
                            ui.label("pass");
                            ui.label("CPU ms");
                            // Pass timestamps attribute work to neighbouring passes on
                            // Apple GPUs (D34): hints only; `just bench-render` isolates
                            // passes properly.
                            ui.label("GPU ms (hint)");
                            ui.end_row();
                            for (i, name) in stats.report.passes.iter().enumerate() {
                                ui.label(*name);
                                ui.label(format!("{:.3}", stats.report.cpu_ms.get(i).copied().unwrap_or(0.0)));
                                ui.label(
                                    stats
                                        .report
                                        .gpu_ms
                                        .as_ref()
                                        .and_then(|g| g.get(i))
                                        .map_or("–".to_owned(), |ms| format!("{ms:.3}")),
                                );
                                ui.end_row();
                            }
                        });
                    });
                    egui::CollapsingHeader::new("Simulation").default_open(true).show(ui, |ui| {
                        let [step, view, present] = stats.tick_cost;
                        ui.label(format!(
                            "tick {} · step {step:.2} ms · view {view:.2} ms · present {present:.2} ms",
                            stats.tick
                        ));
                        ui.label(format!(
                            "slowdowns {} · late frames {} · units {} · buildings {} · selected {}{}",
                            stats.slowdowns,
                            stats.late_frames,
                            stats.units,
                            stats.buildings,
                            stats.selected,
                            if stats.decided { " · decided" } else { "" }
                        ));
                    });
                    egui::CollapsingHeader::new("Match").default_open(true).show(ui, |ui| {
                        let mut t = tools;
                        ui.add_enabled_ui(!stats.networked, |ui| {
                            egui::ComboBox::from_label("Match speed")
                                .selected_text(format!("{}×", t.speed))
                                .show_ui(ui, |ui| {
                                    for speed in crate::sim::SPEEDS {
                                        ui.selectable_value(&mut t.speed, speed, format!("{speed}×"));
                                    }
                                });
                            ui.checkbox(&mut t.reveal, "Reveal map (visual only)");
                            ui.add_enabled_ui(!t.reveal, |ui| {
                                let name = |p: Option<u8>| match p {
                                    None => "Observer".to_owned(),
                                    Some(slot) => stats
                                        .players
                                        .iter()
                                        .find(|(s, _)| *s == slot)
                                        .map_or(format!("Player {}", slot + 1), |(_, n)| {
                                            format!("Player {} · {n}", slot + 1)
                                        }),
                                };
                                egui::ComboBox::from_label("Fog perspective")
                                    .selected_text(name(t.perspective))
                                    .show_ui(ui, |ui| {
                                        for &(slot, _) in &stats.players {
                                            ui.selectable_value(
                                                &mut t.perspective,
                                                Some(slot),
                                                name(Some(slot)),
                                            );
                                        }
                                    });
                            });
                        });
                        ui.checkbox(&mut t.network, "Show power network");
                        ui.small(if stats.networked {
                            "Network matches use synchronized speed and player vision."
                        } else {
                            "AI vision is unchanged. Uncheck Reveal map to use the selected perspective."
                        });
                        if t != tools {
                            new_tools = Some(t);
                        }
                    });
                    egui::CollapsingHeader::new("Render features").default_open(true).show(ui, |ui| {
                        let mut q = quality;
                        ui.checkbox(&mut q.bloom, "Bloom");
                        ui.add(
                            egui::Slider::new(&mut q.render_scale, canopy_render::quality::MIN_RENDER_SCALE..=1.0)
                                .text("Render scale"),
                        );
                        if q != quality {
                            changed = Some(q);
                        }
                    });
                    let ai = egui::CollapsingHeader::new("Computer players").show(ui, |ui| {
                        match &stats.ai {
                            None => {
                                ui.label("waiting for the simulation…");
                            }
                            Some(list) => {
                                for s in list.iter() {
                                    ui.label(format!(
                                        "P{} · {} · workers {} army {} · hero {} · {}",
                                        s.player + 1,
                                        s.operation,
                                        s.plan.workers,
                                        s.plan.army,
                                        s.plan.hero_level,
                                        s.plan.reason
                                    ));
                                    for t in s.trace.iter().rev().take(4) {
                                        ui.small(format!(
                                            "  {} {} {}{}",
                                            t.tick,
                                            t.action,
                                            t.reason,
                                            match t.accepted {
                                                Some(false) => " (refused)",
                                                _ => "",
                                            }
                                        ));
                                    }
                                }
                            }
                        }
                    });
                    wants_ai = ai.body_returned.is_some();
                    egui::CollapsingHeader::new("Commands sent").show(ui, |ui| {
                        for line in stats.sent.iter().rev().take(12) {
                            ui.small(line);
                        }
                    });
                });
        });
        let egui::FullOutput {
            platform_output,
            mut textures_delta,
            shapes,
            pixels_per_point,
            ..
        } = output;
        self.state.handle_platform_output(window, platform_output);
        let size = window.inner_size();
        self.screen = egui_wgpu::ScreenDescriptor {
            size_in_pixels: [size.width.max(1), size.height.max(1)],
            pixels_per_point,
        };
        self.jobs = self.ctx.tessellate(shapes, pixels_per_point);
        // Every delta must be taken (epaint checks on drop).
        let set: Vec<_> = textures_delta.set.drain().collect();
        for (id, deltas) in &set {
            for delta in deltas {
                self.renderer
                    .update_texture(&gpu.device, &gpu.queue, *id, delta);
            }
        }
        let mut encoder = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("egui upload"),
            });
        let extra = self.renderer.update_buffers(
            &gpu.device,
            &gpu.queue,
            &mut encoder,
            &self.jobs,
            &self.screen,
        );
        gpu.queue
            .submit(extra.into_iter().chain([encoder.finish()]));
        for id in std::mem::take(&mut textures_delta.free) {
            self.renderer.free_texture(&id);
        }
        Changes {
            quality: changed,
            wants_ai,
            tools: new_tools,
        }
    }

    /// Records the overlay into `view` (call after the frame and the HUD).
    pub fn paint(&self, encoder: &mut wgpu::CommandEncoder, view: &wgpu::TextureView) {
        if self.jobs.is_empty() {
            return;
        }
        let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("debug"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        let mut pass = pass.forget_lifetime();
        self.renderer.render(&mut pass, &self.jobs, &self.screen);
    }
}
