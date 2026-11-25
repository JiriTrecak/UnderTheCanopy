//! When the light bake (D186, [`crate::bake`]) runs, and how the renderer draws it.
//!
//! [`BakeSchedule`] is the policy: a world is baked before its first frame; a sun that
//! changed bakes again once it has rested; the editor's bakes ([`BakeSchedule::sliced`])
//! keep the light a world had while its own is drawn a batch of directions a frame, and keep
//! the newest bakes by key so an undo shows its light at once. The renderer's part is only
//! drawing: the static scene's depth from the bake's views ([`Stage::Sky`]) and the bounce.

use super::{
    Renderer,
    world::{DrawCtx, Stage},
};
use crate::{
    bake::{BakeGpu, GroundSource, LightBake, Plan},
    device::Gpu,
    frame::FrameUniform,
};
use anyhow::Result;
use glam::Vec3;
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

/// How many bakes the editor keeps by their key (each a few megabytes).
const KEPT_BAKES: usize = 3;

/// How long an edited world keeps the light it had before its own bake starts: the edits
/// of a stroke or a quick series bake once, after the last.
const EDIT_REST: Duration = Duration::from_millis(350);

/// How long a changed sun rests before our bake follows it (D186).
const SUN_REST: Duration = Duration::from_millis(400);

/// The light bake's state for the installed world.
#[derive(Default)]
pub(super) struct BakeSchedule {
    /// The installed world's ground and what its bake depends on.
    source: Option<Arc<GroundSource>>,
    key: u64,
    /// Its bake is still to be made.
    pending: bool,
    /// A bake lights the world, made under this sun (its bounce follows the sun).
    baked_sun: Option<[Vec3; 2]>,
    /// Not before then (a sun or an edit resting).
    after: Option<Instant>,
    /// The bake under way over frames ([`Self::sliced`]).
    job: Option<BakeJob>,
    /// The latest bakes by their key ([`Self::sliced`]).
    kept: Vec<(u64, Arc<LightBake>)>,
    /// The editor's bakes: a world made again after an edit shows at once with the light it
    /// had (or the light kept for its key), and its own bake follows a moment after the
    /// last edit, a batch of directions a frame, so no frame waits for the whole of it.
    pub sliced: bool,
}

/// What the schedule asks of the frame about to be drawn.
pub(super) enum BakeStep {
    /// Nothing.
    None,
    /// The whole bake now (a world's first, before its first frame).
    Whole,
    /// One slice of a bake spread over frames.
    Slice,
}

impl BakeSchedule {
    /// A new world is installed: it is to be baked (when it has ground). The editor's world
    /// made again shows the bake kept for its key, else the light the last world had while
    /// its own follows; returns that bake to light it with, and whether it is the world's own.
    pub fn on_install(
        &mut self,
        bake: Option<(Arc<GroundSource>, u64)>,
        sun: [Vec3; 2],
    ) -> Option<(Arc<LightBake>, bool)> {
        let last = self.kept.last().map(|(_, b)| b.clone());
        self.forget_world();
        let (source, key) = bake?;
        self.source = Some(source);
        self.key = key;
        self.pending = true;
        if !self.sliced {
            return None;
        }
        let key = self.key_under(sun)?;
        match (self.kept.iter().position(|(k, _)| *k == key), last) {
            (Some(i), _) => {
                let entry = self.kept.remove(i);
                let bake = entry.1.clone();
                self.kept.push(entry);
                Some((bake, true))
            }
            (None, Some(bake)) => {
                self.baked_sun = Some(sun);
                self.after = Some(Instant::now() + EDIT_REST);
                Some((bake, false))
            }
            (None, None) => None,
        }
    }

    /// The world is dropped.
    pub fn forget_world(&mut self) {
        self.source = None;
        self.pending = false;
        self.baked_sun = None;
        self.after = None;
        self.job = None;
    }

    /// The sun is now `sun`: a bake made under another one bakes again once it has rested
    /// (an atmosphere's sun dragged in the editor bakes once, at the end).
    pub fn on_sun(&mut self, sun: [Vec3; 2]) {
        if self.baked_sun.is_some_and(|s| s != sun) {
            self.pending = true;
            self.after = Some(Instant::now() + SUN_REST);
        }
    }

    /// A bake made under `sun` lights the world now.
    pub fn on_baked(&mut self, sun: [Vec3; 2]) {
        self.baked_sun = Some(sun);
        self.after = None;
        self.pending = false;
    }

    /// The bake could not be made: the world keeps the light it has.
    pub fn on_failed(&mut self) {
        self.pending = false;
    }

    /// What the next frame does about the bake.
    pub fn step(&self) -> BakeStep {
        if !self.pending || self.after.is_some_and(|after| Instant::now() < after) {
            return BakeStep::None;
        }
        if self.sliced && (self.baked_sun.is_some() || self.job.is_some()) {
            BakeStep::Slice
        } else {
            BakeStep::Whole
        }
    }

    pub fn pending(&self) -> bool {
        self.pending
    }

    pub fn source(&self) -> Option<&Arc<GroundSource>> {
        self.source.as_ref()
    }

    /// The installed world's bake key under `sun` ([`Renderer::light_bake_key`]).
    pub fn key_under(&self, sun: [Vec3; 2]) -> Option<u64> {
        self.source.as_ref()?;
        let mut key = self.key;
        for v in sun.iter().flat_map(|v| v.to_array()) {
            key = (key ^ u64::from(v.to_bits())).wrapping_mul(0x0100_0000_01b3);
        }
        Some(key)
    }

    /// Keeps `bake` under `key` ([`Self::sliced`]): a world made again the same (an undo, a
    /// mode switched back) takes it at once.
    pub fn keep(&mut self, key: Option<u64>, bake: LightBake) {
        let (true, Some(key)) = (self.sliced, key) else {
            return;
        };
        self.kept.retain(|(k, _)| *k != key);
        self.kept.push((key, Arc::new(bake)));
        if self.kept.len() > KEPT_BAKES {
            self.kept.remove(0);
        }
    }

    /// Forgets the kept bakes: another map follows.
    pub fn forget_kept(&mut self) {
        self.kept.clear();
    }
}

/// A light bake spread over frames: its plan, its GPU half, the frames its directions are
/// drawn with, how many batches it has and how far it is.
pub(super) struct BakeJob {
    plan: Plan,
    baker: BakeGpu,
    frames: Vec<(wgpu::Buffer, wgpu::BindGroup)>,
    batches: usize,
    next: usize,
    bounced: bool,
}

impl Renderer {
    /// The sun as the bake sees it: its direction and irradiance.
    pub(super) fn bake_sun(&self) -> [Vec3; 2] {
        let l = &self.environment.lighting;
        [l.sun_direction, l.sun]
    }

    /// Runs what the schedule asks before a frame.
    pub(super) fn run_light_bake(&mut self, gpu: &Gpu) {
        match self.light_bakes.step() {
            BakeStep::None => {}
            BakeStep::Whole => {
                if let Some(bake) = self.bake_light(gpu) {
                    let key = self.light_bake_key();
                    self.light_bakes.keep(key, bake);
                }
            }
            BakeStep::Slice => self.bake_slice(gpu),
        }
    }

    /// The light bake's drawing (D186): the static scene's depth from every sky direction,
    /// a batch of maps at a time, each read by every ground texel and probe.
    pub(super) fn draw_bake(&mut self, gpu: &Gpu, source: &GroundSource) -> Result<LightBake> {
        let _span = tracing::info_span!("light_bake").entered();
        let clock = Instant::now();
        let job = self.bake_begin(gpu, source);
        for index in 0..job.batches {
            self.bake_batch(gpu, &job, index, index == 0);
        }
        let encoded_ms = clock.elapsed().as_secs_f32() * 1000.0;
        // (the sky's part measured apart: the GPU's work waited for)
        let started = Instant::now();
        gpu.device.poll(wgpu::PollType::wait_indefinitely())?;
        let sky_ms = started.elapsed().as_secs_f32() * 1000.0;
        let started = Instant::now();
        self.bake_bounce(gpu, &job, false);
        gpu.device.poll(wgpu::PollType::wait_indefinitely())?;
        tracing::info!(
            plan_and_encode_ms = encoded_ms,
            sky_wait_ms = sky_ms,
            bounce_ms = started.elapsed().as_secs_f32() * 1000.0,
            "light bake parts"
        );
        let [ground, probes, ground_bounce, probe_bounce] =
            job.baker.read(&gpu.device, &gpu.queue)?;
        Ok(job
            .plan
            .finish(&ground, &probes, &ground_bounce, &probe_bounce))
    }

    /// A bake's plan, its GPU half and the frames its directions are drawn with.
    fn bake_begin(&mut self, gpu: &Gpu, source: &GroundSource) -> BakeJob {
        let device = &gpu.device;
        let lighting = &self.environment.lighting;
        let plan = Plan::new(source, lighting.sun_direction, lighting.sun);
        let baker = BakeGpu::new(device, &gpu.queue, &plan);
        let frames: Vec<(wgpu::Buffer, wgpu::BindGroup)> = baker
            .layers
            .iter()
            .map(|_| {
                let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("light bake frame"),
                    size: std::mem::size_of::<FrameUniform>() as u64,
                    usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                let group =
                    self.bindings
                        .group(device, "light bake frame", &buffer, None, &self.fog.view);
                (buffer, group)
            })
            .collect();
        BakeJob {
            batches: plan.batches().count(),
            plan,
            baker,
            frames,
            next: 0,
            bounced: false,
        }
    }

    /// The static scene made ready to be drawn whole for a bake: no culling; the ground at
    /// full detail, placed models at their coarsest level (measured on the study's Canyon:
    /// the sky seen differs by 0.0006 on average from their full detail, at a ninth of the
    /// drawing).
    fn bake_prepare(&mut self, gpu: &Gpu, plan: &Plan) {
        let queue = &gpu.queue;
        let all = crate::bake::ALL_PLANES;
        let casters = crate::bake::all_casters();
        let overhead = plan.overhead();
        if let Some(terrain) = &mut self.world.terrain {
            terrain.prepare_bake(queue);
        }
        if let Some(dressing) = &mut self.world.dressing {
            dressing.prepare(Some((&all, &casters)));
        }
        if let Some(statics) = &mut self.world.statics {
            statics.prepare(
                queue,
                &crate::statics::CullView {
                    camera: overhead,
                    sun: overhead,
                    near_cascade: None,
                    casters: &casters,
                    cutaway: None,
                    cutaway_changed: false,
                    eye: plan.lo,
                    lod_scale: 0.0,
                },
            );
        }
    }

    /// The static scene's depth into `view` from the frame `group` holds.
    fn bake_draw(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        view: &wgpu::TextureView,
        group: &wgpu::BindGroup,
    ) {
        let mut rp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("light bake depth"),
            color_attachments: &[],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        let ctx = DrawCtx {
            frame: group,
            cutaway: false,
            shadow_ceiling: self.environment.lighting.shadow_ceiling,
            near_cascade: false,
        };
        self.world.draw(Stage::Sky, &mut rp, &ctx);
    }

    /// The placed models culled for a bake as prepared: all of them.
    fn bake_cull(&self, encoder: &mut wgpu::CommandEncoder) {
        if let Some(statics) = &self.world.statics {
            statics.clear(encoder);
            let mut compute = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("light bake cull"),
                timestamp_writes: None,
            });
            statics.cull(&mut compute, self.repeatable);
        }
    }

    /// What a bake frame holds: a cascade's frame with the shadow ceiling.
    fn bake_frame(&self) -> FrameUniform {
        FrameUniform {
            shadow: [0.0, self.environment.lighting.shadow_ceiling, 0.0, 0.0],
            ..bytemuck::Zeroable::zeroed()
        }
    }

    /// Batch `index` of the bake's directions drawn and counted, submitted (not waited
    /// for). `prepare`: the scene is made ready for the bake first (the first batch; every
    /// batch of a bake spread over frames, as the frames between prepare it for their own
    /// views).
    fn bake_batch(&mut self, gpu: &Gpu, job: &BakeJob, index: usize, prepare: bool) {
        let _span = tracing::trace_span!("light_bake_batch").entered();
        let queue = &gpu.queue;
        if prepare {
            self.bake_prepare(gpu, &job.plan);
        }
        let first = index * crate::bake::BATCH;
        let count = crate::bake::BATCH.min(job.plan.directions.len() - first);
        let base = self.bake_frame();
        for (i, view) in job.plan.views[first..first + count].iter().enumerate() {
            queue.write_buffer(
                &job.frames[i].0,
                0,
                bytemuck::bytes_of(&base.for_shadow(*view)),
            );
        }
        job.baker.set_batch(queue, &job.plan, first, count);
        let mut encoder = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("light bake"),
            });
        if prepare {
            self.bake_cull(&mut encoder);
        }
        for (layer, (_, group)) in job.baker.layers.iter().zip(&job.frames).take(count) {
            self.bake_draw(&mut encoder, layer, group);
        }
        job.baker.read_maps(&mut encoder);
        queue.submit([encoder.finish()]);
    }

    /// The bake's bounce: the scene from straight above and along the sun, the ground's
    /// albedo; submitted (not waited for).
    fn bake_bounce(&mut self, gpu: &Gpu, job: &BakeJob, prepare: bool) {
        let _span = tracing::trace_span!("light_bake_bounce").entered();
        if prepare {
            self.bake_prepare(gpu, &job.plan);
        }
        let queue = &gpu.queue;
        let base = self.bake_frame();
        for (i, view) in [job.plan.zenith, job.plan.sun_view].iter().enumerate() {
            queue.write_buffer(
                &job.frames[i].0,
                0,
                bytemuck::bytes_of(&base.for_shadow(*view)),
            );
        }
        let mut encoder = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("light bake bounce"),
            });
        if prepare {
            self.bake_cull(&mut encoder);
        }
        self.bake_draw(&mut encoder, &job.baker.zenith, &job.frames[0].1);
        self.bake_draw(&mut encoder, &job.baker.sun, &job.frames[1].1);
        if let Some(terrain) = &self.world.terrain {
            terrain.draw_albedo(&mut encoder, &job.baker.albedo);
        }
        job.baker.bounce(&mut encoder);
        queue.submit([encoder.finish()]);
    }

    /// One step of a bake spread over frames (the editor's, [`BakeSchedule::sliced`]): the
    /// plan, then a batch of directions a frame, the bounce, and the reading back, which
    /// lights the world with it. While it runs the world keeps the light it has.
    fn bake_slice(&mut self, gpu: &Gpu) {
        let _span = tracing::info_span!("light_bake_slice").entered();
        let Some(source) = self.light_bakes.source().cloned() else {
            self.light_bakes.on_failed();
            return;
        };
        let Some(mut job) = self.light_bakes.job.take() else {
            self.light_bakes.job = Some(self.bake_begin(gpu, &source));
            return;
        };
        if job.next < job.batches {
            self.bake_batch(gpu, &job, job.next, true);
            job.next += 1;
            self.light_bakes.job = Some(job);
            return;
        }
        if !job.bounced {
            self.bake_bounce(gpu, &job, true);
            job.bounced = true;
            self.light_bakes.job = Some(job);
            return;
        }
        match job.baker.read(&gpu.device, &gpu.queue) {
            Ok([ground, probes, ground_bounce, probe_bounce]) => {
                let bake = job
                    .plan
                    .finish(&ground, &probes, &ground_bounce, &probe_bounce);
                self.set_light_bake(gpu, &bake);
                let key = self.light_bake_key();
                self.light_bakes.keep(key, bake);
            }
            Err(error) => {
                tracing::warn!(%error, "light bake failed");
                self.light_bakes.on_failed();
            }
        }
    }
}
