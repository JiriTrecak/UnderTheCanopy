//! The editor's viewports: the panes a workbench draws a scene into, what each asks for
//! this frame and what it showed last. The shell holds [`Viewports`] (what to draw in, last
//! pictures and errors out); the editor holds [`Stages`], one renderer per pane made when
//! it first shows, so moving between workbenches never loads a world again. A new pane is
//! a [`Pane`] variant.

use crate::stage::{EncounterShot, Readback, SceneShot, Shot, Stage};
use canopy_render::Gpu;

/// A viewport with a stage of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pane {
    /// The open element's model (the inspector's preview).
    Model,
    /// A map's scene (and the atmosphere workbench's panes).
    Scene,
    /// The map editor's second pane: its generated world beside the blocks.
    Generated,
    /// The stages: an ability's or effect's encounter, the Combat Lab's run.
    Encounter,
}

impl Pane {
    pub const ALL: [Pane; 4] = [Pane::Model, Pane::Scene, Pane::Generated, Pane::Encounter];

    fn index(self) -> usize {
        self as usize
    }
}

/// What a pane draws.
#[derive(Clone)]
pub enum Draw {
    Model(Shot),
    Scene(SceneShot),
    Encounter(EncounterShot),
}

impl Draw {
    fn draw(&self, stage: &mut Stage, gpu: &Gpu, egui: &mut egui_wgpu::Renderer) {
        match self {
            Draw::Model(shot) => stage.draw(gpu, egui, shot),
            Draw::Scene(shot) => stage.draw_scene(gpu, egui, shot),
            Draw::Encounter(shot) => stage.draw_encounter(gpu, egui, shot),
        }
    }
}

/// The shell's side: what each pane draws this frame, and the pictures and errors of the
/// last.
#[derive(Default)]
pub struct Viewports {
    draws: [Option<Draw>; 4],
    pictures: [Option<egui::TextureId>; 4],
    errors: [Option<String>; 4],
    /// The scene's extra panes' last pictures and its first pane read back (the
    /// atmosphere workbench's A/B, scopes and eyedropper).
    pub pane_pictures: Vec<egui::TextureId>,
    pub readback: Option<Readback>,
    /// The encounter drawn this frame plays: its take or run steps in the interface's
    /// frames instead of being drawn again between them.
    pub playing: bool,
}

impl Viewports {
    /// Asks `pane` to draw `draw` this frame.
    pub fn ask(&mut self, pane: Pane, draw: Draw) {
        self.draws[pane.index()] = Some(draw);
    }

    /// What `pane` showed last frame.
    pub fn picture(&self, pane: Pane) -> Option<egui::TextureId> {
        self.pictures[pane.index()]
    }

    /// Why a stage could not be made, if one could not.
    pub fn error(&self) -> Option<&str> {
        self.errors.iter().flatten().next().map(String::as_str)
    }
}

/// What a frame's viewports drew.
#[derive(Debug, Default, Clone, Copy)]
pub struct Drawn {
    /// A viewport shows that moves with time (water, wind, a clip, a paused stage): the
    /// window draws it again between the interface's frames.
    pub again: bool,
    /// An encounter plays: it steps in the interface's frames, which must keep coming.
    pub playing: bool,
}

/// The editor's side: a stage per pane, and what each drew last.
#[derive(Default)]
pub struct Stages {
    stages: [Option<Result<Stage, String>>; 4],
    /// Drawn again while the interface stands still ([`Stages::redraw`]): every pane's
    /// last drawing but a playing encounter's.
    again: [Option<Draw>; 4],
}

impl Stages {
    /// Hands the shell last frame's pictures and errors.
    pub fn show(&mut self, viewports: &mut Viewports) {
        for pane in Pane::ALL {
            let stage = &self.stages[pane.index()];
            viewports.pictures[pane.index()] = match stage {
                Some(Ok(stage)) => stage.texture(),
                _ => None,
            };
            viewports.errors[pane.index()] = match stage {
                Some(Err(error)) => Some(error.clone()),
                _ => None,
            };
        }
        if let Some(Ok(stage)) = &mut self.stages[Pane::Scene.index()] {
            viewports.pane_pictures = stage.pane_textures();
            if let Some(readback) = stage.readback.take() {
                viewports.readback = Some(readback);
            }
        }
    }

    /// Draws what each pane asked for this frame, making its stage when it first shows.
    pub fn draw(
        &mut self,
        viewports: &mut Viewports,
        gpu: &Gpu,
        egui: &mut egui_wgpu::Renderer,
        data: &std::path::Path,
    ) -> Drawn {
        let playing = std::mem::take(&mut viewports.playing);
        let mut drawn = Drawn::default();
        for pane in Pane::ALL {
            let draw = viewports.draws[pane.index()].take();
            let paused = draw.is_some() && !(pane == Pane::Encounter && playing);
            drawn.again |= paused;
            drawn.playing |= draw.is_some() && !paused;
            self.again[pane.index()] = draw.clone().filter(|_| paused);
            if let Some(draw) = draw
                && let Ok(stage) =
                    self.stages[pane.index()].get_or_insert_with(|| Stage::new(gpu, data))
            {
                draw.draw(stage, gpu, egui);
            }
        }
        drawn
    }

    /// Draws every pane's last drawing again, the interface standing still: their
    /// pictures move with time as in a whole frame. Whether one drew.
    pub fn redraw(&mut self, gpu: &Gpu, egui: &mut egui_wgpu::Renderer) -> bool {
        let mut drew = false;
        for pane in Pane::ALL {
            if let (Some(Ok(stage)), Some(draw)) =
                (&mut self.stages[pane.index()], &self.again[pane.index()])
            {
                draw.draw(stage, gpu, egui);
                drew = true;
            }
        }
        drew
    }

    /// Drops every stage (a cook finished: they open the new pack when next shown).
    pub fn reload(&mut self, egui: &mut egui_wgpu::Renderer) {
        for stage in &mut self.stages {
            if let Some(Ok(stage)) = stage.take()
                && let Some(texture) = stage.texture()
            {
                egui.free_texture(&texture);
            }
        }
    }

    /// Whether a map pane's world is uploading on another thread.
    pub fn uploading(&self) -> bool {
        [Pane::Scene, Pane::Generated]
            .into_iter()
            .any(|pane| matches!(&self.stages[pane.index()], Some(Ok(stage)) if stage.uploading()))
    }
}
