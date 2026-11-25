//! Recording a frame: the frame graph's passes in order, one recorder a pass
//! ([`crate::graph::PassId`]), each into the encoder of its [`crate::graph::Encoder`] group,
//! with its GPU timestamps and CPU time.

use super::{
    Renderer,
    prepare::FramePlan,
    report::FrameReport,
    world::{DrawCtx, Stage},
};
use crate::{
    camera::CameraView,
    device::Gpu,
    graph::{Encoder, PassId},
    targets::FAR_DEPTH,
    upload::Uploads,
};
use std::time::Instant;

/// What every recorder of a frame reads besides the renderer.
pub(super) struct PassFrame<'a> {
    pub gpu: &'a Gpu,
    pub camera: &'a CameraView,
    pub output: &'a wgpu::TextureView,
    pub plan: &'a FramePlan,
    /// The pass rides in the one before it ([`crate::graph::Pass::joins_previous`]).
    pub joined: bool,
    /// The pass after it rides in it.
    pub joins_next: bool,
}

/// A pass's GPU timestamps, when the frame is measured.
#[derive(Clone)]
pub(super) struct Stamps<'a> {
    render: Option<wgpu::RenderPassTimestampWrites<'a>>,
    compute: Option<wgpu::ComputePassTimestampWrites<'a>>,
    /// Passes are timed apart: a pass records even when it has nothing to draw.
    timed: bool,
}

impl Renderer {
    /// Records the frame graph's passes after the uploads' copies (in their encoder, outside
    /// benchmarks: writes from here on go to the queue, which submits them first too);
    /// returns the last encoder, which takes the timestamps' resolve and the caller's
    /// commands.
    pub(super) fn record_passes(
        &mut self,
        gpu: &Gpu,
        uploads: &Uploads<'_>,
        camera: &CameraView,
        output: &wgpu::TextureView,
        plan: &FramePlan,
        report: &mut FrameReport,
    ) -> wgpu::CommandEncoder {
        let device = &gpu.device;
        let new_encoder = || {
            device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("frame"),
            })
        };
        let mut encoder = (!self.isolate_passes)
            .then(|| uploads.take_encoder())
            .flatten()
            .unwrap_or_else(new_encoder);
        let passes = self.graph.passes().to_vec();
        for (index, pass) in passes.iter().enumerate() {
            // A pass of another encoder group starts a new encoder: the one recorded goes to
            // a worker at once, but the scene's, which the render thread finishes at the end.
            let previous = index.checked_sub(1).map(|i| passes[i].encoder);
            if !self.isolate_passes && previous.is_some_and(|p| p != pass.encoder) {
                let recorded = std::mem::replace(&mut encoder, new_encoder());
                if previous == Some(Encoder::Scene) {
                    self.finisher.keep(recorded);
                } else {
                    self.finisher.send(recorded);
                }
            }
            let pass_start = Instant::now();
            let _span = tracing::trace_span!("pass", name = pass.id.name()).entered();
            let frame = PassFrame {
                gpu,
                camera,
                output,
                plan,
                joined: pass.joins_previous && !plan.apart,
                joins_next: passes
                    .get(index + 1)
                    .is_some_and(|next| next.joins_previous && !plan.apart),
            };
            let timer = self.timer.take();
            let stamps = Stamps {
                render: timer.as_ref().and_then(|t| t.render_writes(index)),
                compute: timer.as_ref().and_then(|t| t.compute_writes(index)),
                timed: self.pass_timing && timer.as_ref().is_some_and(|t| t.measuring()),
            };
            if !frame.joined {
                self.record_pass(pass.id, &mut encoder, &frame, stamps, report);
            }
            self.timer = timer;
            report
                .cpu_ms
                .push(pass_start.elapsed().as_secs_f32() * 1000.0);
            if self.isolate_passes {
                let recorded = std::mem::replace(&mut encoder, new_encoder());
                let submitted = Instant::now();
                gpu.queue
                    .submit(uploads.take().into_iter().chain([recorded.finish()]));
                let _ = device.poll(wgpu::PollType::wait_indefinitely());
                report
                    .isolated_ms
                    .push(submitted.elapsed().as_secs_f32() * 1000.0);
            }
        }
        encoder
    }

    fn record_pass(
        &mut self,
        id: PassId,
        encoder: &mut wgpu::CommandEncoder,
        frame: &PassFrame<'_>,
        stamps: Stamps<'_>,
        report: &mut FrameReport,
    ) {
        match id {
            PassId::Cull => self.record_cull(encoder, frame, stamps),
            PassId::Skin => self.record_skin(encoder, stamps),
            PassId::Shadow => report.draws += self.record_shadow(encoder, stamps),
            PassId::OcclusionPrepass => {
                report.draws += self.record_occlusion_prepass(encoder, frame, stamps)
            }
            PassId::Occlusion => self.record_occlusion(encoder, frame, stamps),
            PassId::Forward => report.draws += self.record_forward(encoder, frame, stamps),
            PassId::SceneCopy => self.record_scene_copy(encoder),
            PassId::Water => report.draws += self.record_water(encoder, frame, stamps),
            PassId::Simulate => self.effects.graphs.simulate(encoder),
            PassId::Distortion => self.record_distortion(encoder),
            PassId::Effects => report.draws += self.record_effects(encoder, frame, stamps),
            PassId::Bloom => {
                report.draws += self
                    .post
                    .encode_bloom(encoder, &self.frames.main.1, stamps.render)
            }
            PassId::Sight => report.draws += self.record_sight(encoder, stamps),
            PassId::Post => report.draws += self.record_post(encoder, frame, stamps),
            PassId::WorldUi => report.draws += self.record_world_ui(encoder, frame, stamps),
            PassId::Minimap => {
                if let Some(minimap) = &self.minimap {
                    report.draws += minimap.encode(encoder, stamps.render);
                }
            }
            PassId::Portrait => report.draws += self.record_portrait(encoder, stamps),
            PassId::Ui => report.draws += self.record_ui(encoder, frame, stamps),
        }
    }

    /// The placed models culled for both views and the grass's blades in view (D127); the
    /// skinning in the same compute pass when it joins (the two dispatches share nothing).
    fn record_cull(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        frame: &PassFrame<'_>,
        stamps: Stamps<'_>,
    ) {
        if let Some(statics) = &self.world.statics {
            statics.clear(encoder);
        }
        let mut compute = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some(PassId::Cull.name()),
            timestamp_writes: stamps.compute,
        });
        if let Some(statics) = &self.world.statics {
            statics.cull(&mut compute, self.repeatable);
        }
        if let Some(grass) = self.world.terrain.as_ref().and_then(|t| t.grass()) {
            grass.place(&mut compute, self.repeatable);
        }
        if frame.joins_next
            && let Some(actors) = &self.world.actors
        {
            actors.skin(&mut compute);
        }
    }

    fn record_skin(&self, encoder: &mut wgpu::CommandEncoder, stamps: Stamps<'_>) {
        let mut compute = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some(PassId::Skin.name()),
            timestamp_writes: stamps.compute,
        });
        if let Some(actors) = &self.world.actors {
            actors.skin(&mut compute);
        }
    }

    /// A pass a layer: Unreal's near and far cascades (the same casters into both).
    fn record_shadow(&self, encoder: &mut wgpu::CommandEncoder, stamps: Stamps<'_>) -> u32 {
        let mut draws = 0;
        let mut stamps = stamps.render;
        let shadows = self.shadows && self.mode.look().shadows;
        let groups = [&self.frames.near.1, &self.frames.far.1];
        for (layer_index, (layer, group)) in self.shadow_layers.iter().zip(groups).enumerate() {
            let mut rp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some(PassId::Shadow.name()),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: layer,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: stamps.take(),
                occlusion_query_set: None,
                multiview_mask: None,
            });
            if shadows {
                let ctx = DrawCtx {
                    near_cascade: layer_index == 0,
                    ..self.draw_ctx(group)
                };
                draws += self.world.draw(Stage::Shadow, &mut rp, &ctx);
            }
        }
        draws
    }

    /// Unreal's ambient occlusion's prepass: the scene's normals and depth (its own depth,
    /// which the forward pass keeps, so the ground and the models are shaded once a pixel).
    fn record_occlusion_prepass(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        frame: &PassFrame<'_>,
        stamps: Stamps<'_>,
    ) -> u32 {
        let (Some(occlusion), Some(_)) = (&self.occlusion, &frame.plan.occlusion) else {
            return 0;
        };
        let mut pre = occlusion.prepass(encoder, &self.targets.depth, stamps.render);
        self.world.draw(
            Stage::Occlusion,
            &mut pre,
            &self.draw_ctx(&self.frames.main.1),
        )
    }

    /// The occlusion's steps; the forward pass's lighting reads the result.
    fn record_occlusion(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        frame: &PassFrame<'_>,
        stamps: Stamps<'_>,
    ) {
        if let (Some(occlusion), Some((settings, first))) = (&self.occlusion, frame.plan.occlusion)
        {
            occlusion.compute(
                encoder,
                &frame.gpu.queue,
                frame.camera,
                &settings,
                first,
                stamps.compute,
            );
        }
    }

    /// The opaque scene; without a water pass, what is drawn over the water too.
    fn record_forward(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        frame: &PassFrame<'_>,
        stamps: Stamps<'_>,
    ) -> u32 {
        let background = frame.plan.background;
        let water_pass = self.graph.has(PassId::Water);
        let prepassed = self.graph.has(PassId::OcclusionPrepass) && frame.plan.occlusion.is_some();
        let cleared = |color: wgpu::Color| wgpu::Operations {
            load: wgpu::LoadOp::Clear(color),
            store: wgpu::StoreOp::Store,
        };
        let mut rp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some(PassId::Forward.name()),
            color_attachments: &[
                Some(wgpu::RenderPassColorAttachment {
                    view: &self.targets.color,
                    depth_slice: None,
                    resolve_target: None,
                    ops: cleared(wgpu::Color {
                        r: f64::from(background.x),
                        g: f64::from(background.y),
                        b: f64::from(background.z),
                        a: 1.0,
                    }),
                }),
                Some(wgpu::RenderPassColorAttachment {
                    view: &self.targets.linear,
                    depth_slice: None,
                    resolve_target: None,
                    ops: cleared(wgpu::Color {
                        r: FAR_DEPTH,
                        g: 0.0,
                        b: 0.0,
                        a: 0.0,
                    }),
                }),
            ],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &self.targets.depth,
                depth_ops: Some(wgpu::Operations {
                    load: if prepassed {
                        wgpu::LoadOp::Load
                    } else {
                        wgpu::LoadOp::Clear(0.0)
                    },
                    store: if water_pass {
                        wgpu::StoreOp::Store
                    } else {
                        wgpu::StoreOp::Discard
                    },
                }),
                stencil_ops: None,
            }),
            timestamp_writes: stamps.render,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        let ctx = self.draw_ctx(&self.frames.main.1);
        let mut draws = self.world.draw(Stage::Prepass, &mut rp, &ctx);
        draws += self.world.draw(Stage::Opaque, &mut rp, &ctx);
        if !water_pass {
            draws += self.draw_over_water(&mut rp, &ctx);
        }
        draws
    }

    /// What is drawn over the water: blended models, the world UI on the ground, the
    /// weather.
    fn draw_over_water(&self, rp: &mut wgpu::RenderPass<'_>, ctx: &DrawCtx<'_>) -> u32 {
        self.world.draw(Stage::Blended, rp, ctx)
            + self.world_ui.draw_ground(rp, ctx.frame)
            + self.world.draw(Stage::Weather, rp, ctx)
    }

    /// The scene's colour and linear depth as the opaque pass left them, for the water and
    /// the drops (D227), which look through them.
    fn record_scene_copy(&self, encoder: &mut wgpu::CommandEncoder) {
        let size = self.targets.color_texture.size();
        encoder.copy_texture_to_texture(
            self.targets.color_texture.as_image_copy(),
            self.targets.scene_copy_texture.as_image_copy(),
            size,
        );
        encoder.copy_texture_to_texture(
            self.targets.linear_texture.as_image_copy(),
            self.targets.linear_copy_texture.as_image_copy(),
            size,
        );
    }

    /// The water (Unreal's Single Layer Water), reading the copied scene and its depth, and
    /// what is drawn over it.
    fn record_water(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        frame: &PassFrame<'_>,
        stamps: Stamps<'_>,
    ) -> u32 {
        let kept = wgpu::Operations {
            load: wgpu::LoadOp::Load,
            store: wgpu::StoreOp::Store,
        };
        let mut rp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some(PassId::Water.name()),
            color_attachments: &[
                Some(wgpu::RenderPassColorAttachment {
                    view: &self.targets.color,
                    depth_slice: None,
                    resolve_target: None,
                    ops: kept,
                }),
                Some(wgpu::RenderPassColorAttachment {
                    view: &self.targets.linear,
                    depth_slice: None,
                    resolve_target: None,
                    ops: kept,
                }),
            ],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &self.targets.depth,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Discard,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: stamps.render,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        let ctx = self.draw_ctx(&self.frames.main.1);
        let mut draws = 0;
        if frame.plan.water {
            draws += self.world.draw(Stage::Water, &mut rp, &ctx);
        }
        draws + self.draw_over_water(&mut rp, &ctx)
    }

    /// Distortion bends a copy of the scene taken before any effect draws.
    fn record_distortion(&self, encoder: &mut wgpu::CommandEncoder) {
        if self.effects.graphs.has_distortion() {
            encoder.copy_texture_to_texture(
                self.targets.color_texture.as_image_copy(),
                self.targets.scene_copy_texture.as_image_copy(),
                self.targets.color_texture.size(),
            );
        }
    }

    /// Particles, decals and ribbons over the resolved scene, reading its depth (soft
    /// particles); nothing to load or store when no effect shows.
    fn record_effects(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        frame: &PassFrame<'_>,
        stamps: Stamps<'_>,
    ) -> u32 {
        if !self.effects.has_draws() && !stamps.timed {
            return 0;
        }
        let mut rp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some(PassId::Effects.name()),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &self.targets.color,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: stamps.render,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        // The forward pass kept the depth under the water when it drew any.
        self.effects
            .draw(&mut rp, &self.frames.main.1, frame.plan.water)
    }

    /// The fog of war's sight, blurred, when the viewer has a fog of war.
    fn record_sight(&self, encoder: &mut wgpu::CommandEncoder, stamps: Stamps<'_>) -> u32 {
        if !self.fog.enabled() {
            return 0;
        }
        self.post
            .encode_sight(encoder, &self.frames.main.1, stamps.render);
        1
    }

    /// The final pass, with the world UI overlay in it when that joins it.
    fn record_post(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        frame: &PassFrame<'_>,
        stamps: Stamps<'_>,
    ) -> u32 {
        let world_ui = &self.world_ui;
        let overlay = frame.plan.overlay_in_post;
        self.post.encode_final(
            encoder,
            &self.frames.main.1,
            frame.output,
            stamps.render,
            |rp| {
                if overlay {
                    world_ui.draw_overlay(rp)
                } else {
                    0
                }
            },
        )
    }

    /// The world UI overlay in a pass of its own (passes recorded apart).
    fn record_world_ui(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        frame: &PassFrame<'_>,
        stamps: Stamps<'_>,
    ) -> u32 {
        if !self.mode.look().world_ui || !(self.world_ui.has_overlay() || stamps.timed) {
            return 0;
        }
        self.world_ui.encode_overlay(
            &frame.gpu.device,
            encoder,
            frame.output,
            self.output_format,
            stamps.render,
        )
    }

    fn record_portrait(&self, encoder: &mut wgpu::CommandEncoder, stamps: Stamps<'_>) -> u32 {
        match (&self.portrait, &self.world.actors) {
            (Some((portrait, group)), Some(actors)) if actors.has_portrait() => {
                portrait.encode(encoder, stamps.render, |rp| actors.draw_portrait(rp, group))
            }
            _ => 0,
        }
    }

    /// The game UI over the finished frame; without one only a timed frame records the
    /// (empty) pass. The minimap's overview leaves the UI's list and target for the next
    /// frame.
    fn record_ui(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        frame: &PassFrame<'_>,
        stamps: Stamps<'_>,
    ) -> u32 {
        let hud = self.mode.look().hud;
        match self.ui.as_mut().filter(|_| hud) {
            Some(ui) => ui.encode(encoder, frame.output, stamps.render),
            None if !stamps.timed => 0,
            None => {
                drop(encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some(PassId::Ui.name()),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: frame.output,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: stamps.render,
                    occlusion_query_set: None,
                    multiview_mask: None,
                }));
                0
            }
        }
    }

    /// What the world's parts draw with in the main view.
    fn draw_ctx<'a>(&self, frame: &'a wgpu::BindGroup) -> DrawCtx<'a> {
        DrawCtx {
            frame,
            cutaway: self.cutaway.active,
            shadow_ceiling: self.environment.lighting.shadow_ceiling,
            near_cascade: false,
        }
    }
}
