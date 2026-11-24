//! Deaths: a unit that dies in sight plays its death clip where it fell (flyers drop to
//! the floor), its clip's events playing their effects; a moment in, physics takes the
//! body over (D114), thrown by the blow that killed it, and it lies a while, then sinks.
//! Fallen heroes stay hidden until revived.

use super::{
    Part, cells, key,
    presenter::{Frame, Stage},
    units::Tracked,
};
use crate::{
    animation::{TICK_SECONDS, UnitAnimation, states},
    ragdoll::{HANDOVER_TICKS, PUSH, RagdollPose, Ragdolls},
    state_effects::{Doing, Mount, StateCues},
};
use canopy_content::game::{Socket, StateEffect};
use canopy_sim::{World, entity::EntityId, view::View};
use glam::Vec3;
use std::{collections::BTreeMap, sync::Arc};

/// Ticks a death stays on screen (old corpse `remaining: 2` seconds).
const CORPSE_TICKS: u32 = 80;
/// Ticks a body that fell as a ragdoll (D114) stays: it lies a while, then sinks into the
/// ground over the last [`SINK_TICKS`].
const FALLEN_TICKS: u32 = 240;
const SINK_TICKS: u32 = 48;
/// A flyer's corpse falls `15 t²` metres after `t` seconds (old corpse fall).
const CORPSE_FALL: f32 = 7.5;

#[derive(Debug, Clone)]
pub(super) struct Corpse {
    pub actor: super::Actor,
    animation: Option<UnitAnimation>,
    died: u32,
    fall: Option<(f32, f32)>,
    /// The asset's effects and sockets: events of the death clip play them (a machine's
    /// crash).
    effects: Option<Arc<[StateEffect]>>,
    sockets: Option<Arc<[Socket]>>,
    cues: StateCues,
    /// Physics took the body over (or it never will: no ragdoll, or too many falling).
    handed: bool,
    /// How the lethal blow throws it (D114), when known: world units per second.
    push: Option<Vec3>,
}

/// The dead in view and the bodies falling.
#[derive(Default)]
pub(super) struct Corpses {
    corpses: BTreeMap<EntityId, Corpse>,
    ragdolls: Ragdolls,
}

impl Corpses {
    pub fn reset(&mut self) {
        self.corpses.clear();
        self.ragdolls.clear();
    }

    /// Lets the falling bodies take the next tick's step now ([`Ragdolls::step_ahead`]).
    pub fn step_ahead(&mut self) {
        self.ragdolls.step_ahead();
    }

    /// The corpse of unit `id`, while it lies in view.
    pub fn get(&self, id: EntityId) -> Option<&Corpse> {
        self.corpses.get(&id)
    }

    /// The units that left the view this tick: those that died in sight while last seen
    /// a tick ago become corpses; the rest vanish.
    pub fn receive(
        &mut self,
        stage: &Stage<'_>,
        world: &World,
        view: &View,
        departed: Vec<(EntityId, Tracked)>,
    ) {
        let tick = view.tick;
        for (id, tracked) in departed {
            let died = view.deaths.iter().any(|c| c.sighting.id == id);
            if !died || tracked.seen + 1 < tick {
                continue;
            }
            let mut animation = tracked.animation;
            if let Some(a) = &mut animation {
                a.die(stage.models.get(tracked.model));
            }
            let push = lethal_push(stage, world, view, id, tracked.actor.position);
            let mut actor = tracked.actor;
            actor.key = key(Part::Corpse, 0, id.0);
            actor.snap = false;
            self.corpses.insert(
                id,
                Corpse {
                    actor,
                    animation,
                    died: tick,
                    fall: tracked.floor.map(|f| (tracked.actor.position.y, f)),
                    effects: tracked.effects,
                    sockets: tracked.sockets,
                    cues: StateCues::default(),
                    handed: false,
                    push,
                },
            );
        }
    }

    /// The corpses this tick, after `elapsed` ticks of falling: each plays on in its death
    /// clip or lies where physics took it. Returns the falling bodies' poses by actor key.
    pub fn present(
        &mut self,
        stage: &mut Stage<'_>,
        frame: &mut Frame<'_>,
        elapsed: u32,
    ) -> Vec<(u64, RagdollPose)> {
        let tick = frame.tick;
        self.ragdolls.step(elapsed);
        let (effects, ragdolls) = (&mut *stage.effects, &mut self.ragdolls);
        self.corpses.retain(|id, c| {
            let fell = ragdolls.contains(id.0);
            let keep = tick < c.died + if fell { FALLEN_TICKS } else { CORPSE_TICKS };
            if !keep {
                c.cues.stop(effects);
                ragdolls.remove(id.0);
            }
            keep
        });
        let mut poses = Vec::new();
        for (id, c) in &mut self.corpses {
            let info = stage.models.shared(c.actor.model);
            let mut events = Vec::new();
            if tick > c.died
                && let Some(a) = &mut c.animation
            {
                let before = a.animator.current();
                a.animator.update(&info, TICK_SECONDS);
                if a.animator.state() == states::DEATH {
                    events = crate::animation::crossed(
                        &info,
                        states::DEATH,
                        before,
                        a.animator.current(),
                    );
                }
            }
            if let Some(effects) = c.effects.as_deref()
                && !events.is_empty()
            {
                // The death clip's events play their effects (a machine's crash).
                let _span = tracing::trace_span!("death_events").entered();
                let clip = c
                    .animation
                    .as_ref()
                    .map_or((0, 0.0), |a| a.animator.current());
                c.cues.update(
                    stage.effects,
                    effects,
                    id.0,
                    tick,
                    &Doing {
                        shown: true,
                        in_state: &|_| false,
                        events: &events,
                    },
                    &Mount::of(&info, c.sockets.as_deref(), clip, &c.actor),
                    &mut frame.moves,
                );
            }
            if let Some(a) = &c.animation {
                c.actor.poses = a.animator.poses(&info);
            }
            // A moment into its death clip the body falls under physics (D114), pushed
            // back from what it faced: what killed it.
            if !c.handed && tick >= c.died + HANDOVER_TICKS {
                c.handed = true;
                if let (Some(ragdoll), Some(a)) = (&info.ragdoll, &c.animation) {
                    if !self.ragdolls.has_ground() {
                        let (vertices, ground, origin) = stage.shared.fall_ground();
                        self.ragdolls.set_ground(vertices, &ground, origin);
                    }
                    let (_, time) = a.animator.current();
                    // Without a known blow, back from what it faced: what killed it.
                    let push = c.push.unwrap_or_else(|| {
                        let facing = c.actor.rotation * Vec3::Z;
                        -Vec3::new(facing.x, 0.0, facing.z).normalize_or_zero() * PUSH
                    });
                    self.ragdolls.spawn(
                        id.0,
                        ragdoll,
                        (c.actor.scale, c.actor.rotation, c.actor.position),
                        time,
                        push,
                        id.0,
                    );
                }
            }
            let sink = (tick.saturating_sub(c.died + FALLEN_TICKS - SINK_TICKS) as f32
                / SINK_TICKS as f32)
                .min(1.0)
                * info.height()
                * c.actor.scale.y;
            if let Some(pose) = self.ragdolls.pose(id.0, sink) {
                c.actor.position = pose.position;
                c.actor.rotation = pose.rotation;
                poses.push((c.actor.key, pose));
            } else if let Some((from, floor)) = c.fall {
                let t = (tick - c.died) as f32 * TICK_SECONDS;
                c.actor.position.y = (from - CORPSE_FALL * t * t).max(floor);
            }
            frame.actors.push(c.actor);
            frame.counts.corpses += 1;
        }
        poses.sort_by_key(|(key, _)| *key);
        poses
    }
}

/// How the lethal blow throws body `id` standing at `at` (D114), with the ability's or
/// the striker's push: a blast outward from its centre (a body at the centre, along the
/// flight), a spell's single blow along its flight from where it came to where it
/// landed, a weapon's away from its wielder. None when no blow is known.
fn lethal_push(
    stage: &Stage<'_>,
    world: &World,
    view: &View,
    id: EntityId,
    at: Vec3,
) -> Option<Vec3> {
    use canopy_sim::abilities::EventKind;
    let content = &stage.shared.content;
    let death = world.events().deaths().filter(|f| f.entity == id).last()?;
    let source = death.source?;
    let across = |from: Vec3, to: Vec3| {
        let d = Vec3::new(to.x - from.x, 0.0, to.z - from.z);
        (d.length() > 0.05).then(|| d.normalize())
    };
    let milli = |x: i32, z: i32| Vec3::new(x as f32 / 1000.0, 0.0, z as f32 / 1000.0);
    let force = |push: Option<f64>| push.map_or(PUSH, |p| p as f32);
    if let Some(e) = view.spells.events.iter().rev().find(|e| {
        e.kind == EventKind::Damaged
            && e.target == Some(id)
            && e.caster == source
            && e.tick + 4 >= death.tick
    }) {
        let push = force(
            content
                .abilities
                .abilities
                .get(usize::from(e.ability.0))
                .and_then(|a| a.presentation.push),
        );
        let origin = milli(e.origin.x, e.origin.y);
        let flight = across(origin, milli(e.point.x, e.point.y));
        // A body right at a blast's centre has no outward: it goes along the flight.
        let blast = e.centre.and_then(|c| across(milli(c.x, c.y), at));
        return blast
            .or(flight)
            .or_else(|| across(origin, at))
            .map(|d| d * push);
    }
    let striker = world.state().entities.get(source)?;
    let (x, z) = cells(striker.position);
    let push = force(
        content
            .definition(world.catalog().get(striker.definition).id.as_str())
            .and_then(|d| d.presentation.as_ref())
            .and_then(|p| p.push),
    );
    across(Vec3::new(x as f32, 0.0, z as f32), at).map(|d| d * push)
}
