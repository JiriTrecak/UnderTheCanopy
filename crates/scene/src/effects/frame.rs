//! The render thread's side of effects: every cue of the two presentations around the
//! render time, at that exact time, as effect graph instances ([`super::graphs`]) the GPU
//! simulates and draws, and the lights and models the CPU plays of them.
//!
//! Positions of following and travelling cues blend between the two snapshots; a cue's
//! age is the time since it started, so the picture is the same at any frame rate.
//!
//! The scenery's looping effects (D118) come after the cues: those whose spot the camera
//! sees, the nearest to the eye first, at most the quality's budget
//! ([`EffectEvaluator::set_scenery_view`]); each starts a moment before it came into view
//! and stops showing off screen.

use super::{CueView, EffectSnapshot, Flight, ROOT_LIFT, seconds_ticks, tick_seconds};
use canopy_assets::EffectTable;
use canopy_render::{
    actors::{ActorInstance, MAX_POSES, Pose},
    effects::{EffectFrame, MAX_EFFECT_LIGHTS},
    frame::PointLight,
};
use glam::{EulerRot, Mat4, Quat, Vec3, Vec4};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

/// Pieces of scenery playing their looping effects at once until a view sets its own
/// budget (the default quality's).
pub const DEFAULT_SCENERY_EFFECTS: usize = canopy_render::quality::MAX_SCENERY_EFFECTS as usize;
/// How far a scenery effect may show from its spot, metres: its spot is culled with this
/// radius (flames and smoke above a torch or brazier).
pub const SCENERY_EFFECT_RADIUS: f32 = 8.0;
/// Cue ids of scenery effects: `SCENERY_CUES + spot · 64 + layer`, far above the
/// director's.
const SCENERY_CUES: u32 = 0x8000_0000;
/// Seconds a scenery effect has played when it comes into view.
pub const SCENERY_WARM_SECONDS: f32 = 0.6;

/// Where a cue is in its life at render tick `tick`, or `None` when it shows nothing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CueTime {
    /// How far a travelling layer has come (0–1 of its travel).
    pub t: f32,
    /// Seconds since the cue started.
    pub age: f32,
    /// It plays on past its effect's duration (a sustained layer, a status).
    pub persistent: bool,
}

/// The time of `cue` at `tick`: nothing before it starts, after its finite end or while
/// hidden; a layer that neither loops, sustains nor flies shows until its effect's
/// duration and its particles' lives are over.
pub fn cue_time(table: &EffectTable, cue: &CueView, tick: f64) -> Option<CueTime> {
    let effect = table.effects.get(usize::from(cue.effect))?;
    let layer = effect.layers.get(usize::from(cue.layer))?;
    if tick < cue.start || cue.finite_end.is_some_and(|end| tick >= end) || cue.hidden {
        return None;
    }
    let elapsed = tick - cue.start;
    let persistent = layer.sustain || cue.status_lifetime;
    let lifetime = cue.duration.max(seconds_ticks(effect.duration)) + tail_ticks(layer);
    if !persistent && !effect.looping && cue.flight.is_none() && elapsed >= lifetime {
        return None;
    }
    Some(CueTime {
        t: (elapsed / cue.duration.max(1e-6)).clamp(0.0, 1.0) as f32,
        age: tick_seconds(elapsed) as f32,
        persistent,
    })
}

/// Ticks a layer keeps showing after its effect ends: its longest particle's life.
pub fn tail_ticks(layer: &canopy_assets::EffectLayer) -> f64 {
    let track = layer.track.as_ref().map_or(0.0, |t| t.max_life());
    seconds_ticks(layer.max_life.max(track).min(30.0))
}

/// A model clip's pose at `seconds`, looping or clamped (old `EffectModel.sample`).
fn model_pose(clip: Option<(u16, f32)>, seconds: f32, speed: f32, looping: bool) -> (u8, Pose) {
    let Some((clip, duration)) = clip else {
        return (0, Pose::default());
    };
    let time = (seconds * speed).max(0.0);
    let time = if looping && duration > 0.0 {
        time % duration
    } else {
        time.min(duration)
    };
    (
        1,
        Pose {
            clip,
            time,
            weight: 1.0,
        },
    )
}

/// Which effects of the table are loaded (their textures wanted) and the graph instances
/// of the live cues.
pub struct EffectEvaluator {
    table: Arc<EffectTable>,
    textures: Vec<String>,
    /// Each renderer's texture by effect, layer and renderer.
    layer_textures: Vec<Vec<Vec<Option<u32>>>>,
    /// Effect graph instances (D113).
    graphs: super::graphs::GraphRuntime,
    /// Which textures the loaded effects sample.
    wanted: Vec<bool>,
    /// Effects whose textures are wanted, by table index.
    loaded: Vec<bool>,
    /// Loads only a match's reach up front (others are misses).
    reach: bool,
    /// Effects loaded since [`EffectEvaluator::take_grown`].
    grown: bool,
    /// The camera's view planes and how many scenery effects may play
    /// ([`EffectEvaluator::set_scenery_view`]), and the scratch of their selection.
    scenery_view: Option<[Vec4; 6]>,
    scenery_budget: usize,
    scenery_nearest: Vec<(f32, u32)>,
    /// Scenery spots playing, by index, with the tick they started: a spot starts
    /// [`SCENERY_WARM_SECONDS`] before it came into view, so it shows at once without
    /// catching up its whole age.
    scenery_started: BTreeMap<u32, f64>,
}

/// Effects that showed outside the reach they were loaded for (each counted once per
/// evaluator): a miss of the match's reach, which loads it then (and may hitch).
pub fn effects_outside_reach() -> u32 {
    OUTSIDE_REACH.load(std::sync::atomic::Ordering::Relaxed)
}

static OUTSIDE_REACH: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// Blends a cue's positions between two snapshots.
fn blend_cue(a: Option<&CueView>, b: &CueView, t: f32) -> CueView {
    let Some(a) = a else { return b.clone() };
    let mut out = b.clone();
    out.root = a.root.lerp(b.root, t);
    out.rotation = a.rotation.slerp(b.rotation, t);
    out.origin = a.origin.lerp(b.origin, t);
    out.destination = a.destination.lerp(b.destination, t);
    if let (Some(fa), Some(fb)) = (a.flight, b.flight) {
        out.flight = Some(Flight {
            position: fa.position.lerp(fb.position, t),
            direction: fb.direction,
        });
    }
    out
}

impl EffectEvaluator {
    /// Evaluates every effect of `table`, all of them loaded.
    pub fn new(table: Arc<EffectTable>) -> Self {
        Self::reaching(table, None)
    }

    /// Evaluates the effects of `table`; with `reach` (table indices), only those effects'
    /// textures are loaded, and any other effect loads the first time a cue of it shows
    /// ([`EffectEvaluator::take_grown`]), counted by [`effects_outside_reach`]. Textures
    /// keep their places in the order of the whole table, so draws group and order the
    /// same whatever is loaded.
    pub fn reaching(table: Arc<EffectTable>, reach: Option<&BTreeSet<u16>>) -> Self {
        let mut textures: Vec<String> = Vec::new();
        let mut slot = |name: &String| match textures.iter().position(|t| t == name) {
            Some(i) => i as u32,
            None => {
                textures.push(name.clone());
                (textures.len() - 1) as u32
            }
        };
        let layer_textures: Vec<Vec<Vec<Option<u32>>>> = table
            .effects
            .iter()
            .map(|e| {
                e.layers
                    .iter()
                    .map(|l| {
                        l.renderers
                            .iter()
                            .map(|r| r.texture.as_ref().map(&mut slot))
                            .collect()
                    })
                    .collect()
            })
            .collect();
        let count = table.effects.len();
        let mut evaluator = Self {
            wanted: vec![false; textures.len()],
            textures,
            layer_textures,
            graphs: super::graphs::GraphRuntime::new(&table),
            loaded: vec![false; count],
            reach: reach.is_some(),
            grown: false,
            scenery_view: None,
            scenery_budget: DEFAULT_SCENERY_EFFECTS,
            scenery_nearest: Vec::new(),
            scenery_started: BTreeMap::new(),
            table,
        };
        for e in 0..count {
            if reach.is_none_or(|r| r.contains(&(e as u16))) {
                evaluator.load(e);
            }
        }
        evaluator.grown = false;
        evaluator
    }

    /// Loads effect `e`: marks its textures wanted.
    fn load(&mut self, e: usize) {
        if std::mem::replace(&mut self.loaded[e], true) {
            return;
        }
        for &t in self.layer_textures[e].iter().flatten().flatten() {
            self.wanted[t as usize] = true;
        }
        self.grown = true;
    }

    /// Whether effects loaded since the last call (their textures are to be uploaded:
    /// [`EffectEvaluator::wanted_textures`]).
    pub fn take_grown(&mut self) -> bool {
        std::mem::take(&mut self.grown)
    }

    /// Which of [`EffectEvaluator::textures`] the loaded effects sample.
    pub fn wanted_textures(&self) -> &[bool] {
        &self.wanted
    }

    /// The loaded effects (table indices).
    pub fn loaded(&self) -> BTreeSet<u16> {
        (0..self.loaded.len() as u16)
            .filter(|&e| self.loaded[usize::from(e)])
            .collect()
    }

    /// The compiled effect layers in the order the frame's steps refer to them
    /// (`Renderer::load_effect_programs`).
    pub fn graph_programs(&self) -> Vec<&str> {
        self.graphs.programs(&self.table)
    }

    /// The graph programs of `effects` (table indices), to compile ahead of their first
    /// run (`Renderer::prewarm_effect_programs`).
    pub fn graph_programs_of(&self, effects: &BTreeSet<u16>) -> Vec<u32> {
        self.graphs.programs_of(effects)
    }

    /// Texture entries in the order draws refer to them
    /// (`Renderer::load_effect_textures`).
    pub fn textures(&self) -> &[String] {
        &self.textures
    }

    pub fn table(&self) -> &Arc<EffectTable> {
        &self.table
    }

    /// What the next frames' scenery effects (D118) are chosen by: the camera's view
    /// planes (normalised, inside positive; `None` culls nothing) and how many pieces of
    /// scenery may play theirs at once
    /// ([`canopy_render::quality::Quality::scenery_effects`]).
    pub fn set_scenery_view(&mut self, planes: Option<[Vec4; 6]>, budget: u32) {
        self.scenery_view = planes;
        self.scenery_budget = budget as usize;
    }

    /// The scenery effects of `b` on screen at `tick`, nearest to `eye` first, as cues.
    fn scenery(
        &mut self,
        table: &EffectTable,
        spots: &[super::SceneryEffect],
        tick: f64,
        out: &mut EffectFrame,
        models: &mut Vec<ActorInstance>,
        eye: Option<Vec3>,
    ) {
        let _span = tracing::trace_span!("scenery_effects").entered();
        let mut nearest = std::mem::take(&mut self.scenery_nearest);
        nearest.clear();
        for (i, spot) in spots.iter().enumerate() {
            let seen = self.scenery_view.is_none_or(|planes| {
                planes
                    .iter()
                    .all(|p| p.truncate().dot(spot.position) + p.w >= -SCENERY_EFFECT_RADIUS)
            });
            if seen {
                let d = eye.map_or(0.0, |e| e.distance_squared(spot.position));
                nearest.push((d, i as u32));
            }
        }
        let budget = self.scenery_budget;
        let order = |a: &(f32, u32), b: &(f32, u32)| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1));
        if nearest.len() > budget {
            nearest.select_nth_unstable_by(budget, order);
            nearest.truncate(budget);
        }
        nearest.sort_unstable_by(order);
        // Spots that left the view start warm again when they return.
        let warm = seconds_ticks(SCENERY_WARM_SECONDS);
        let mut started = std::mem::take(&mut self.scenery_started);
        started.retain(|i, at| *at <= tick && nearest.iter().any(|n| n.1 == *i));
        for &(_, i) in &nearest {
            let spot = spots[i as usize];
            let Some(effect) = table.effects.get(usize::from(spot.effect)) else {
                continue;
            };
            let begun = *started.entry(i).or_insert(tick - warm);
            for (layer, l) in effect.layers.iter().enumerate().take(64) {
                // Scenery gives its light through its own (budgeted, flickering) `light`
                // and has no live model to carry effect models: those stay the spells'.
                if l.parent.is_some() || l.lights() || l.model().is_some() {
                    continue;
                }
                let cue = CueView {
                    id: SCENERY_CUES + i * 64 + layer as u32,
                    effect: spot.effect,
                    layer: layer as u16,
                    seed: spot.seed,
                    start: begun + seconds_ticks(l.start),
                    finite_end: None,
                    status_lifetime: false,
                    duration: seconds_ticks(effect.duration),
                    root: spot.position + Vec3::from_array(l.offset) + Vec3::Y * ROOT_LIFT,
                    rotation: Quat::IDENTITY,
                    scale: 1.0,
                    hidden: false,
                    origin: spot.position,
                    destination: spot.position,
                    flight: None,
                    team: None,
                    model: None,
                };
                self.cue(table, &cue, tick, out, models);
            }
        }
        self.scenery_nearest = nearest;
        self.scenery_started = started;
    }

    /// Evaluates the cues of `b` (blended from `a` by `t`) at render tick `tick` into
    /// `out`, adding effect models to `models`. `eye` picks the nearest scenery effects.
    #[allow(clippy::too_many_arguments)]
    pub fn frame(
        &mut self,
        a: Option<&EffectSnapshot>,
        b: &EffectSnapshot,
        t: f32,
        tick: f64,
        eye: Option<Vec3>,
        out: &mut EffectFrame,
        models: &mut Vec<ActorInstance>,
    ) {
        let _span = tracing::trace_span!("effects_frame").entered();
        out.clear();
        self.graphs.begin();
        let t = t.clamp(0.0, 1.0);
        // A mission's lights come first: a scene's light never waits for a free slot.
        for light in &b.lights {
            let strength = light.strength(tick);
            if strength > 0.0 && out.lights.len() < MAX_EFFECT_LIGHTS {
                out.lights.push(PointLight {
                    position: light.position.to_array(),
                    range: light.range,
                    color: (Vec3::from_array(light.color) * strength).to_array(),
                    pad: 0.0,
                });
            }
        }
        let older = a.map_or(&[][..], |a| &a.cues[..]);
        let mut j = 0;
        let table = self.table.clone();
        for cue in &b.cues {
            while j < older.len() && older[j].id < cue.id {
                j += 1;
            }
            let blended;
            let cue = match older.get(j).filter(|p| p.id == cue.id) {
                Some(previous) => {
                    blended = blend_cue(Some(previous), cue, t);
                    &blended
                }
                None => cue,
            };
            self.cue(&table, cue, tick, out, models);
        }
        if let Some(spots) = &b.scenery
            && self.scenery_budget > 0
        {
            self.scenery(&table, spots, tick, out, models, eye);
        }
        let layer_textures = &self.layer_textures;
        self.graphs.end(
            &table,
            tick,
            |e, l, r| layer_textures[usize::from(e)][usize::from(l)][r],
            &mut out.graph,
        );
    }

    fn cue(
        &mut self,
        table: &EffectTable,
        cue: &CueView,
        tick: f64,
        out: &mut EffectFrame,
        models: &mut Vec<ActorInstance>,
    ) {
        let Some(time) = cue_time(table, cue, tick) else {
            return;
        };
        let e = usize::from(cue.effect);
        if !self.loaded[e] {
            OUTSIDE_REACH.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            if self.reach {
                tracing::warn!(
                    effect = %table.effects[e].id,
                    "effect outside the match's reach: loaded on first use"
                );
            }
            self.load(e);
        }
        let layer = &table.effects[e].layers[usize::from(cue.layer)];
        let carrier = match (cue.flight, layer.travel) {
            (Some(f), _) => Some(f.position),
            // A travelling layer without a flight runs its straight path, arcing, or falls
            // onto the target.
            (None, Some(travel)) => {
                let k = time.t;
                let from = if travel.drop > 0.0 {
                    cue.destination + Vec3::Y * travel.drop
                } else {
                    cue.origin
                };
                let mut p = from.lerp(cue.destination, k);
                p.y += 4.0 * travel.arc * k * (1.0 - k);
                Some(p)
            }
            _ => None,
        };
        let placed = self.graphs.cue(
            table,
            cue.id,
            cue.effect,
            cue.layer,
            cue.seed,
            f64::from(time.age),
            cue.root,
            cue.rotation,
            super::graphs::CueEnds {
                source: cue.origin,
                target: cue.destination,
                team: cue.team.unwrap_or([1.0; 3]),
                carrier,
                persistent: time.persistent,
                scale: cue.scale,
            },
            &mut out.graph,
        );
        if let (Some(placed), Some(track)) = (placed, &layer.track) {
            track_parts(cue, track, f64::from(time.age), &placed, out, models);
        }
    }
}

/// The lights and models of a layer the CPU plays (`canopy_fx::track`), `age` seconds into
/// its cue.
fn track_parts(
    cue: &CueView,
    track: &canopy_fx::track::Track,
    age: f64,
    placed: &super::graphs::Placed,
    out: &mut EffectFrame,
    models: &mut Vec<ActorInstance>,
) {
    use canopy_fx::track::{Ends, Output};
    let life = f64::from(track.life.max(1e-4));
    // Particles that end with the effect live until it stops, then fade.
    let (span, stopped) = if track.ends_with_effect {
        (age + 1.0, (age - placed.end).max(0.0))
    } else {
        (life, 0.0)
    };
    if track.ends_with_effect && stopped > f64::from(track.fade) {
        return;
    }
    let fading = if track.fade > 0.0 {
        (stopped / f64::from(track.fade)) as f32
    } else {
        0.0
    };
    let ends = Ends {
        carrier: placed.carrier.to_array(),
        born_at: placed.carrier.to_array(),
        source: placed.source.to_array(),
        target: placed.target.to_array(),
        team: placed.team,
        time: age as f32,
    };
    for (_, born) in super::graphs::track_births(&track.spawners, age, span, placed.end) {
        let particle_age = (age - born) as f32;
        let sample = track.sample(particle_age, fading, &ends);
        let position = placed
            .emitter
            .transform_point3(Vec3::from_array(sample.position));
        let size = sample.size * placed.scale;
        let colour = Vec3::new(sample.colour[0], sample.colour[1], sample.colour[2]);
        for output in &track.outputs {
            match output {
                Output::Light { strength } => {
                    let color = colour * sample.colour[3] * strength;
                    if color.max_element() > 0.0 && out.lights.len() < MAX_EFFECT_LIGHTS {
                        out.lights.push(PointLight {
                            position: position.to_array(),
                            range: size,
                            color: color.to_array(),
                            pad: 0.0,
                        });
                    }
                }
                Output::Mesh {
                    rotation,
                    speed,
                    looping,
                    travel,
                    ..
                } => {
                    let Some((model, clip)) = cue.model else {
                        continue;
                    };
                    let turn =
                        Quat::from_euler(EulerRot::XYZ, rotation[0], rotation[1], rotation[2]);
                    let heading = placed
                        .emitter
                        .transform_vector3(Vec3::from_array(sample.heading));
                    let facing = if *travel {
                        let along = heading
                            .try_normalize()
                            .or_else(|| placed.velocity.try_normalize())
                            .unwrap_or_else(|| {
                                (cue.destination - cue.origin).normalize_or(Vec3::Y)
                            });
                        Quat::from_rotation_arc(Vec3::Y, along) * turn
                    } else {
                        cue.rotation * Quat::from_rotation_y(sample.rotation) * turn
                    };
                    let (count, pose) = model_pose(clip, particle_age, *speed, *looping);
                    let mut poses = [Pose::default(); MAX_POSES];
                    poses[0] = pose;
                    models.push(ActorInstance {
                        model,
                        transform: Mat4::from_scale_rotation_translation(
                            Vec3::splat(size),
                            facing,
                            position,
                        ),
                        owner_color: None,
                        opacity: 1.0,
                        poses,
                        pose_count: count,
                        tint: [
                            colour.x,
                            colour.y,
                            colour.z,
                            sample.colour[3].clamp(0.0, 1.0) * 0.999,
                        ],
                        activity: 0.0,
                        aim: None,
                        posed: None,
                    });
                }
                Output::Sound { .. } => {}
            }
        }
    }
}
