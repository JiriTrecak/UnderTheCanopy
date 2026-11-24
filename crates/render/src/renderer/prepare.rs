//! A frame's preparation, before any pass is recorded: the frame's lights, every part's
//! culling and levels of detail, the frame uniforms, the HUD outputs and the post effects'
//! values, written through the frame's uploads. What the passes then need to know of it is
//! the [`FramePlan`].

use super::{Mode, Renderer, report::FrameReport};
use crate::{
    camera::{CameraView, frustum_planes},
    device::Gpu,
    effects::MAX_EFFECT_LIGHTS,
    frame::{self, FrameParams, FrameUniform, PointLight},
    quality::MAX_SCENERY_LIGHTS,
    shadow::{self, CasterCull},
    terrain::gpu::TerrainGpu,
    upload::{Uploads, Writes},
    world_ui::MAX_MARK_LIGHTS,
};
use glam::Vec3;

/// What a frame's passes need to know of its preparation.
pub(super) struct FramePlan {
    /// The sky, which the forward pass clears to.
    pub background: Vec3,
    /// The occlusion's settings and where its result starts in the world data buffer, when
    /// the frame has it.
    pub occlusion: Option<(crate::occlusion::Settings, u32)>,
    /// The water is drawn (the audit may measure without it).
    pub water: bool,
    /// Passes are recorded apart (timed or isolated): none joins the one before it.
    pub apart: bool,
    /// The world UI overlay is drawn in the final pass.
    pub overlay_in_post: bool,
}

/// What a frame shows in each [`Mode`].
pub(super) struct ModeLook {
    /// Light bakes run before the frame.
    pub light_bake: bool,
    /// The sun's shadows, the scenery cutaway, the occlusion, the fog of war, the world
    /// fog, the vignette and the world UI.
    pub shadows: bool,
    pub cutaway: bool,
    pub occlusion: bool,
    pub fog_of_war: bool,
    pub world_fog: bool,
    pub vignette: bool,
    pub world_ui: bool,
    /// The HUD's images and the game UI.
    pub hud: bool,
    /// Models drawn at their levels of detail (else in full).
    pub levels_of_detail: bool,
    /// FXAA and the sharpen after the final pass.
    pub finish: bool,
}

impl Mode {
    pub fn look(self) -> ModeLook {
        let play = self == Mode::Play;
        ModeLook {
            light_bake: play,
            shadows: play,
            cutaway: play,
            occlusion: play,
            fog_of_war: play,
            world_fog: play,
            vignette: play,
            world_ui: play,
            hud: play,
            levels_of_detail: play,
            finish: play,
        }
    }
}

impl Renderer {
    /// Prepares the frame of `camera` at `seconds` (see the module's header).
    pub(super) fn prepare_frame(
        &mut self,
        gpu: &Gpu,
        queue: &Uploads<'_>,
        camera: &CameraView,
        seconds: f32,
        report: &mut FrameReport,
    ) -> FramePlan {
        let _span = tracing::trace_span!("prepare_frame").entered();
        let look = self.mode.look();
        let shadows = self.shadows && look.shadows;
        let device = &gpu.device;
        // The fog of war eases towards the latest sight.
        self.fog.advance(queue, seconds);
        self.fit_occlusion(gpu);
        let lighting = &self.environment.lighting;
        // Unreal's cascades: the far one holds every caster the near one does, so it is what
        // the casters are culled against.
        let cascades = shadow::cascades(
            camera,
            lighting.sun_direction,
            lighting.dynamic_shadow_distance,
            &lighting.cascades,
        );
        let near_shadow_matrix = cascades.near.view_projection;
        let shadow_matrix = cascades.far.view_projection;
        let shadow_texel = cascades.far.texel;
        self.gather_lights(queue, camera, seconds);
        report.reset();
        report.point_lights = self.lights.count;
        report.scenery_lights = self.lights.scenery_shown;
        report
            .passes
            .extend(self.graph.passes().iter().map(|p| p.id.name()));
        let shadow_planes = frustum_planes(shadow_matrix);
        let lighting = &self.environment.lighting;
        if let Some(terrain) = &mut self.world.terrain {
            let stats = terrain.prepare(
                queue,
                camera,
                self.targets.size[1] as f32,
                shadows.then_some(&shadow_planes),
            );
            report.terrain_triangles = stats.triangles;
            report.terrain_chunks = stats.chunks;
            report.foundations = stats.foundations;
            report.triangles.terrain = stats.triangles;
            report.triangles.shadow += stats.shadow_triangles;
            if let Some(grass) = terrain.grass_mut() {
                grass.prepare(
                    queue,
                    camera,
                    self.targets.size[1] as f32,
                    self.quality.grass,
                );
                report.grass_patches = grass.shown;
            }
        }
        let casters = CasterCull::new(
            camera.view_projection,
            shadow_matrix,
            lighting.sun_direction,
            shadow_texel,
            self.world
                .terrain
                .as_ref()
                .map_or(f32::MIN, TerrainGpu::lowest),
        );
        if let Some(details) = &mut self.world.details {
            details.prepare(&camera.frustum());
        }
        // The scenery cutaway follows this frame's units. Its mask is drawn on a worker
        // thread while the cliffs' shadow runs are culled here: two computations on data
        // of their own.
        let subjects: &[_] = if look.cutaway {
            &self.cutaway_subjects
        } else {
            &[]
        };
        let (cutaway, dressing, terrain) = (
            &mut self.cutaway,
            &mut self.world.dressing,
            &mut self.world.terrain,
        );
        let cutaway_changed = crate::encode::alongside(
            || cutaway.update(camera, subjects),
            || {
                if let Some(dressing) = dressing {
                    dressing.prepare(shadows.then_some((&shadow_planes, &casters)));
                }
                if let Some(rocks) = terrain.as_mut().and_then(|t| t.rocks.as_mut()) {
                    rocks.prepare(
                        &camera.frustum(),
                        shadows.then_some((&shadow_planes, &casters)),
                    );
                }
            },
        );
        if let Some(dressing) = &self.world.dressing {
            report.triangles.dressing = dressing.triangles;
            report.triangles.shadow += dressing.shadow_triangles;
        }
        if let Some(rocks) = self.world.terrain.as_ref().and_then(|t| t.rocks.as_ref()) {
            report.triangles.dressing += rocks.triangles;
            report.triangles.shadow += rocks.shadow_triangles;
        }
        if let Some(details) = &self.world.details {
            report.triangles.dressing += details.triangles;
        }
        if let Some(rows) = cutaway_changed {
            crate::cutaway::upload(queue, &self.cutaway_texture, &self.cutaway, rows);
        }
        let data = &self.bindings.data;
        let uniform = FrameUniform::new(&FrameParams {
            camera,
            lighting,
            cascades,
            shadow_texel: 1.0 / self.shadow_resolution as f32,
            shadows,
            without: self.without,
            seconds,
            viewport: self.targets.size,
            point_lights: self.lights.count,
            fog: self.fog.span().filter(|_| look.fog_of_war),
            cutaway: self.cutaway.active,
            world_fog: if look.world_fog {
                lighting.fog
            } else {
                Default::default()
            },
            abyss: data.abyss,
            probes: data.probes,
            ground_light: data.ground,
            occlusion: self
                .occlusion
                .as_ref()
                .and(data.occlusion)
                .map(|(first, size)| (first, size[0])),
            // The square of ground the ground's material picture shows (drawn whole).
            ground_picture: self
                .world
                .terrain
                .as_ref()
                .and_then(TerrainGpu::picture_square)
                .unwrap_or_default(),
        });
        queue.write_buffer(&self.frames.main.0, 0, bytemuck::bytes_of(&uniform));
        queue.write_buffer(
            &self.frames.near.0,
            0,
            bytemuck::bytes_of(&uniform.for_shadow(near_shadow_matrix)),
        );
        queue.write_buffer(
            &self.frames.far.0,
            0,
            bytemuck::bytes_of(&uniform.for_shadow(shadow_matrix)),
        );
        if let Some(statics) = &mut self.world.statics {
            // A sphere's radius over its distance to the share of the view's height it covers
            // (Unreal's screen size: the projection's larger scale), scaled as the preset's
            // allowed error is; full detail without levels of detail.
            let projection = camera.projection;
            let lod_scale = if !look.levels_of_detail || self.quality.lod_pixels <= 0.0 {
                1.0e30
            } else {
                projection.x_axis.x.abs().max(projection.y_axis.y.abs())
                    * crate::quality::DEFAULT_LOD_PIXELS
                    / self.quality.lod_pixels
            };
            statics.prepare(
                queue,
                &crate::statics::CullView {
                    camera: camera.view_projection,
                    sun: shadow_matrix,
                    near_cascade: Some(near_shadow_matrix),
                    casters: &casters,
                    cutaway: self.cutaway.active.then_some(&self.cutaway),
                    cutaway_changed: cutaway_changed.is_some(),
                    eye: camera.eye,
                    lod_scale,
                },
            );
        }
        if let Some(actors) = &mut self.world.actors {
            let portrait = self
                .portrait_subject
                .as_ref()
                .filter(|_| self.portrait.is_some())
                .and_then(|s| crate::portrait::framing(s, actors));
            actors.set_portrait(portrait.as_ref().map(|p| p.0));
            if let (Some((_, camera)), Some((gpu_portrait, _))) = (&portrait, &self.portrait) {
                gpu_portrait.prepare(queue, camera);
            }
            let lod = crate::actors::LodView {
                view: camera.view,
                pixels_per_unit: self.targets.size[1] as f32 / (2.0 * (camera.fov_y * 0.5).tan()),
                max_pixels: if look.levels_of_detail {
                    self.quality.lod_pixels
                } else {
                    0.0
                },
                view_height: self.targets.size[1] as f32,
                shadow_texel,
            };
            actors.prepare(
                device,
                queue,
                camera.view_projection,
                shadows.then_some((shadow_matrix, &casters)),
                Some(&lod),
            );
            report.actors = actors.stats;
            report.triangles.actors = actors.stats.triangles;
            report.triangles.shadow += actors.stats.shadow_triangles;
        }
        self.effects
            .prepare(device, queue, &self.effect_frame, camera);
        // Steps simulate once; drawn again, the frame only draws.
        self.effect_frame.graph.steps.clear();
        self.effect_frame.graph.clear_pool.clear();
        self.effect_frame.graph.clear_parts.clear();
        self.effect_frame_rendered = true;
        if let Some(minimap) = &mut self.minimap {
            minimap.prepare(queue, &self.minimap_frame, self.fog.enabled());
        }
        self.world_ui.prepare(
            queue,
            &self.world_ui_frame,
            self.output_size,
            self.output_format.is_srgb(),
        );
        report.effects = self.effects.stats;
        report.triangles.effects =
            2 * u64::from(self.effects.stats.parts + self.effects.stats.ribbons);
        if let Some(water) = &mut self.world.water {
            report.water = water.prepare(camera);
            report.triangles.water = water.triangles();
        }
        let lighting = &self.environment.lighting;
        if let Some(motes) = &mut self.world.motes {
            motes.prepare(
                queue,
                camera,
                seconds,
                // Snow and rain take the sky light and a little of the sun's, as the scene
                // takes them (the light per unit of colour, before the exposure).
                (lighting.sky + lighting.lower) * 0.5
                    + lighting.sun * (0.25 / std::f32::consts::PI),
            );
        }
        self.post.prepare(
            queue,
            &crate::post::PostFrame {
                camera,
                seconds,
                scene: self.targets.size,
                output: self.output_size,
                output_srgb: self.output_format.is_srgb(),
                bloom: &self.environment.bloom,
                vignette: if look.vignette {
                    lighting.vignette
                } else {
                    0.0
                },
                quality: &self.quality,
                exposure: lighting.exposure,
                fog_of_war: lighting.fog_of_war.filter(|_| self.fog.enabled()),
                finish: lighting.finish,
                fog_side: self.fog.side(),
            },
        );
        let apart = self.isolate_passes
            || (self.pass_timing && self.timer.as_ref().is_some_and(|t| t.measuring()));
        let overlay_in_post = !apart && look.world_ui && self.world_ui.has_overlay();
        if overlay_in_post {
            self.world_ui.prepare_overlay(device, self.output_format);
        }
        let lighting = &self.environment.lighting;
        FramePlan {
            // The sky takes the world fog at its farthest.
            background: if look.world_fog {
                lighting.fog.sky(lighting.background)
            } else {
                lighting.background
            },
            occlusion: match (&self.occlusion, lighting.occlusion, data.occlusion) {
                (Some(_), Some(settings), Some((first, _))) => Some((settings, first)),
                _ => None,
            },
            water: self.without & crate::audit::NO_WATER == 0 && self.world.water.is_some(),
            apart,
            overlay_in_post,
        }
    }

    /// Unreal's screen-space ambient occlusion: its targets at the scene's size and its
    /// place in the world data buffer, made (or dropped) when either changes.
    fn fit_occlusion(&mut self, gpu: &Gpu) {
        let device = &gpu.device;
        let occlusion_size = self
            .environment
            .lighting
            .occlusion
            .filter(|_| self.graph.has(crate::graph::PassId::Occlusion))
            .map(|_| self.targets.size);
        let moved = self.bindings.data.set_occlusion(device, occlusion_size);
        // (Unreal's quality above 70 builds the quarter level too)
        let three_levels = self
            .environment
            .lighting
            .occlusion
            .is_some_and(|o| o.quality > 70.0);
        if moved
            || self.occlusion.as_ref().map(|o| o.size) != occlusion_size
            || self
                .occlusion
                .as_ref()
                .is_some_and(|o| o.three_levels != three_levels)
        {
            self.occlusion = occlusion_size.map(|size| {
                crate::occlusion::OcclusionGpu::new(
                    device,
                    size,
                    &self.bindings.data.buffer,
                    three_levels,
                )
            });
            self.rebind_frame(gpu);
        }
    }

    /// The frame's point lights: the scenery's in view (they follow the camera and may
    /// flicker: gathered every frame), then the marks' and the effects'; uploaded when they
    /// changed.
    fn gather_lights(&mut self, queue: &Uploads<'_>, camera: &CameraView, seconds: f32) {
        let l = &mut self.lights;
        if !l.dirty && self.world.map_lights.is_empty() {
            return;
        }
        let mut lights = std::mem::take(&mut l.gathered);
        lights.clear();
        if !self.world.map_lights.is_empty() {
            let budget = self.quality.scenery_lights.min(MAX_SCENERY_LIGHTS) as usize;
            crate::scenery_lights::select(
                &self.world.map_lights,
                &frustum_planes(camera.view_projection),
                camera.target,
                budget,
                seconds,
                &mut l.scratch,
                &mut lights,
            );
        }
        l.scenery_shown = lights.len() as u32;
        lights.extend(
            self.world_ui_frame
                .lights
                .iter()
                .take(MAX_MARK_LIGHTS)
                .copied(),
        );
        lights.extend(
            self.effect_frame
                .lights
                .iter()
                .take(MAX_EFFECT_LIGHTS)
                .copied(),
        );
        // The same lights as the buffer holds (heroes standing still) need no upload;
        // lights that only changed colour (flickering) need only the list.
        let placed_alike = |old: &Vec<PointLight>| {
            old.len() == lights.len()
                && old
                    .iter()
                    .zip(&lights)
                    .all(|(a, b)| a.position == b.position && a.range == b.range)
        };
        let buffer = &self.bindings.lights;
        match &l.uploaded {
            Some(old) if *old == lights => {}
            Some(old) if placed_alike(old) => {
                queue.write_buffer(buffer, 0, bytemuck::cast_slice(&lights));
            }
            _ => queue.write_buffer(buffer, 0, &frame::light_buffer_contents(&lights)),
        }
        l.count = lights.len() as u32;
        l.dirty = false;
        l.gathered = l.uploaded.replace(lights).unwrap_or_default();
    }
}
