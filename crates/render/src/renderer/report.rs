//! What a frame reports: its passes' CPU and GPU times, draws, triangles and counts, for the
//! benchmark, captures and the debug overlay.

use crate::water::gpu::WaterStats;

/// Measurements of one frame.
#[derive(Debug, Clone, Default)]
pub struct FrameReport {
    /// Frame-graph pass names, in order.
    pub passes: Vec<&'static str>,
    /// CPU time recording each pass, ms.
    pub cpu_ms: Vec<f32>,
    /// GPU time of each pass from the latest measured frame, ms.
    /// Pass timestamps attribute work to neighbouring passes on Apple GPUs (D34): use
    /// these for relative hints only, and [`FrameReport::gpu_frame_ms`] for budgets.
    pub gpu_ms: Option<Vec<f32>>,
    /// The GPU time of a sampled frame ([`super::Renderer::sample_gpu_time`]), ms, on the frame
    /// its result arrives: with timestamp queries from the start of the frame's first
    /// pass to the end of its last, a few frames late and never waited for; without them
    /// from submit to idle on the sampled frame itself (the queue drained first, then the
    /// frame waited for: one stall).
    pub gpu_frame_ms: Option<f32>,
    /// CPU time of the whole `render` call, ms.
    pub cpu_total_ms: f32,
    pub draws: u32,
    pub terrain_triangles: u64,
    pub terrain_chunks: u32,
    /// Building foundations drawn (D44).
    pub foundations: u32,
    /// Patches of grass in view (D127, 8 × 8 cells each).
    pub grass_patches: u32,
    /// Live models of the frame.
    pub actors: crate::actors::ActorStats,
    /// Effects of the frame.
    pub effects: crate::effects::EffectStats,
    /// Point lights of the frame, and the scenery's among them (D118).
    pub point_lights: u32,
    pub scenery_lights: u32,
    pub water: WaterStats,
    /// Triangles submitted, by kind (statics only when read back by a benchmark).
    pub triangles: Triangles,
    /// Submit-to-idle time of each pass recorded alone ([`super::Renderer::isolate_passes`]),
    /// ms; empty otherwise.
    pub isolated_ms: Vec<f32>,
}

impl FrameReport {
    /// Empties the report for a new frame, keeping its lists' room.
    pub(super) fn reset(&mut self) {
        let mut passes = std::mem::take(&mut self.passes);
        let mut cpu_ms = std::mem::take(&mut self.cpu_ms);
        let mut isolated_ms = std::mem::take(&mut self.isolated_ms);
        let gpu_ms = self.gpu_ms.take();
        passes.clear();
        cpu_ms.clear();
        isolated_ms.clear();
        *self = Self {
            passes,
            cpu_ms,
            isolated_ms,
            gpu_ms,
            ..Self::default()
        };
    }
}

/// Triangles a frame submits. Statics are culled on the GPU, so their counts are known
/// only when a benchmark reads the indirect arguments back.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize)]
pub struct Triangles {
    pub terrain: u64,
    pub statics: u64,
    pub actors: u64,
    pub water: u64,
    /// The map's cliffs, rocks and stones (dressing).
    pub dressing: u64,
    /// Particles and ribbons (two per quad).
    pub effects: u64,
    /// Everything drawn into the sun's shadow map.
    pub shadow: u64,
}

impl Triangles {
    /// Triangles of the camera view (the forward pass).
    pub fn forward(&self) -> u64 {
        self.terrain + self.statics + self.actors + self.water + self.dressing + self.effects
    }
}
