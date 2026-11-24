//! Units as they are drawn: on their floor (deck or ground), flyers at their flight height
//! and over a void at its rim, lookout occupants on the building's firing side and lift.
//! Animation follows [`crate::animation`]; workers face their work and carry goods at
//! their back socket; a hit tilts the body briefly; melee swings leave blade ribbons; a
//! hero gaining a level shines. A unit that leaves the view is handed to
//! [`super::corpses`] when it died in sight.

use super::{
    Actor, Part, TELEPORT_DISTANCE, affine_point, affine_rotation, cells, key,
    presenter::{Frame, Posed, Shown, Stage},
    selection,
};
use crate::{
    animation::{
        CONTACT, CastTimeline, TICK_SECONDS, UnitAnimation, UnitInputs, attack_phase, states,
    },
    effects::{BladeSample, EffectDirector, Play},
    state_effects::{Doing, Mount, StateCues, ease_activity, unit_in_state},
};
use canopy_content::game::{Socket, StateEffect, WorkAnimation};
use canopy_sim::{entity::EntityId, mission::cinema::Animation, view::View};
use glam::{Quat, Vec3};
use std::{collections::BTreeMap, sync::Arc};

/// The socket carried goods hang from (old `socket_back` convention).
const CARGO_SOCKET: &str = "socket_back";
/// Carried goods are shown at this fraction of their model (old cargo scale).
const CARGO_SCALE: f32 = 0.7;
/// The blade sockets melee ribbons follow (old convention).
const BLADE_BASE: &str = "socket_blade_base";
const BLADE_TIP: &str = "socket_blade_tip";
/// The part of a swing that leaves a ribbon (old `MeleeTrails`: phase 0.43–0.69).
const BLADE_PHASE: (f32, f32) = (0.43, 0.69);
/// Blade samples per tick (the old ribbons sampled every frame).
const BLADE_SUBSTEPS: u32 = 4;
/// Smoothing of a unit's measured ground speed per tick.
const SPEED_SMOOTHING: f32 = 0.35;

/// A unit as last presented: its animation, effects and where it stood, for the next tick
/// and for its death.
#[derive(Debug, Clone)]
pub(super) struct Tracked {
    asset: String,
    pub model: u32,
    pub animation: Option<UnitAnimation>,
    pub actor: Actor,
    /// The flight floor while airborne.
    pub floor: Option<f32>,
    garrison: Option<EntityId>,
    pub seen: u32,
    /// Its state effects, and the activity of its active glow (D65); the asset's effects
    /// and sockets, kept for its death clip's events.
    cues: StateCues,
    activity: f32,
    pub effects: Option<Arc<[StateEffect]>>,
    pub sockets: Option<Arc<[Socket]>>,
    /// Where it stood when last presented (tick, cells), and its smoothed ground speed
    /// (metres per second) while moving: stride-matched gaits.
    ground: Option<(u32, f64, f64)>,
    speed: Option<f32>,
}

/// The units in view and the heroes' levels.
#[derive(Default)]
pub(super) struct Units {
    tracked: BTreeMap<EntityId, Tracked>,
    /// Each hero's level as last shown.
    levels: BTreeMap<EntityId, u32>,
    /// The level-up effects following their hero: its cues, until this tick.
    rising: Vec<(EntityId, Vec<u32>, u32)>,
}

impl Units {
    pub fn reset(&mut self) {
        self.tracked.clear();
        self.levels.clear();
        self.rising.clear();
    }

    /// Presents unit `s` this tick, its actor standing at `actor.position` facing
    /// `rotation_y`; its carried goods join the frame's actors.
    pub fn present(
        &mut self,
        stage: &mut Stage<'_>,
        frame: &mut Frame<'_>,
        s: &Shown<'_>,
        actor: &mut Actor,
        mut rotation_y: f32,
        scripted: &BTreeMap<EntityId, &Animation>,
    ) {
        let (e, id, tick, info) = (s.e, s.e.id(), frame.tick, &s.info);
        let mut position = actor.position;
        frame.counts.units += 1;
        frame.seen.push(id);
        let combat = e.combat.as_ref();
        let magic = e.magic.as_ref();
        if combat.is_some_and(|c| c.attack.is_some()) {
            frame.fighting.push([position.x, position.z]);
        }
        let flight = magic.and_then(|m| m.flight).map(|cm| cm as f32 / 100.0);
        let mut floor = position.y;
        if let Some(f) = flight {
            // Over a void a flyer keeps to its ledges' rim, and falls in.
            let (keep, rest) = stage.shared.over_void(position, floor);
            position.y = keep + f;
            floor = rest;
        }
        let garrison = combat.and_then(|c| c.garrison);
        if let Some(host) = garrison.and_then(|h| frame.view.entity(h)) {
            let host_def = frame.catalog.get(host.definition());
            if let Some(g) = &host_def.garrison {
                let host_scale = stage.shared.appearance.get(&host.id()).map_or(1.0, |a| a.1);
                let radius = (g.lookout_radius.unwrap_or(0.0) * host_scale) as f32;
                position.x += rotation_y.sin() * radius;
                position.z += rotation_y.cos() * radius;
                position.y += g.height as f32;
            }
        }
        let tracked = self.tracked.entry(id).or_insert_with(|| Tracked {
            asset: String::new(),
            model: s.model,
            animation: None,
            actor: *actor,
            floor: None,
            garrison,
            seen: tick,
            cues: StateCues::default(),
            activity: 0.0,
            ground: None,
            speed: None,
            effects: None,
            sockets: None,
        });
        if tracked.asset != s.asset_id || tracked.model != s.model {
            tracked.asset = s.asset_id.to_string();
            tracked.effects = s.asset.effects.as_deref().map(Arc::from);
            tracked.sockets = s.asset.sockets.as_deref().map(Arc::from);
            tracked.model = s.model;
            tracked.animation = UnitAnimation::new(info);
            tracked.cues.stop(stage.effects);
            actor.snap = true;
        }
        let moving = e.motion.is_some_and(|m| m.moving);
        tracked.pace(cells(e.public.position), moving, tick);
        if tracked.garrison != garrison {
            actor.snap = true;
            tracked.garrison = garrison;
        }
        let work = e.work.as_ref();
        let cast = magic.and_then(|m| m.casting.as_ref()).and_then(|c| {
            let ability = stage
                .shared
                .content
                .abilities
                .abilities
                .get(usize::from(c.ability.0))?;
            Some((
                c.ability.0,
                &ability.presentation.animations,
                CastTimeline {
                    start: c.start_tick,
                    release: c.resolve_tick,
                    finish: c.finish_tick,
                    channel_end: c.channel_end,
                },
            ))
        });
        let mut events: Vec<String> = Vec::new();
        let work_state = work.and_then(|w| w.pose).map(|p| {
            (
                match p.animation {
                    WorkAnimation::Build => "build",
                    WorkAnimation::Chop => "chop",
                },
                p.cycle,
                p.target,
            )
        });
        if let Some(animation) = &mut tracked.animation {
            let inputs = UnitInputs {
                tick,
                moving,
                strolling: e.motion.is_some_and(|m| m.strolling),
                charging: combat.is_some_and(|c| c.charging),
                attack: combat
                    .and_then(|c| c.attack.as_ref())
                    .map(|a| (a.started, a.impact, a.ends)),
                hp: e.public.hp,
                cast,
                carrying: work.is_some_and(|w| w.cargo.is_some()),
                work: work_state.map(|(s, c, _)| (s, c)),
                works: s.asset.character,
                cast_contact: s.asset.cast_contact.map(|c| c as f32),
                speed: tracked.speed.map(|v| v / s.scale.max(1e-3)),
                scripted: scripted
                    .get(&id)
                    .map(|a| (a.name.as_str(), a.start, a.looping)),
            };
            let mut decision = animation.step(info, &inputs);
            events = std::mem::take(&mut decision.events);
            if decision.face_work
                && let Some((_, _, target)) = work_state
            {
                let (tx, tz) = cells(target);
                let (x, z) = cells(e.public.position);
                rotation_y = ((tx - x) as f32).atan2((tz - z) as f32);
            }
            actor.poses = animation.animator.poses(info);
            let recoil = animation.recoil(tick);
            actor.rotation =
                Quat::from_rotation_y(rotation_y) * Quat::from_rotation_x(-0.10 * recoil);
            position += Quat::from_rotation_y(rotation_y) * Vec3::new(0.0, 0.0, -0.045 * recoil);
        } else {
            actor.rotation = Quat::from_rotation_y(rotation_y);
        }
        actor.position = position;
        if let Some(animation) = &tracked.animation {
            frame.posed.push((
                id.0,
                Posed {
                    info: stage.models.shared(s.model),
                    clip: Some(animation.animator.current()),
                    position,
                    rotation: actor.rotation,
                    scale: actor.scale,
                },
            ));
            if let Some(attack) = combat.and_then(|c| c.attack.as_ref()) {
                blades(stage.effects, s, actor, animation, attack, tick);
            }
        }
        // A unit works while it moves, fights, casts or works: its active glow and its
        // state and event effects (D65).
        let charging = combat.is_some_and(|c| c.charging);
        let working = moving
            || charging
            || combat.is_some_and(|c| c.attack.is_some())
            || cast.is_some()
            || work_state.is_some();
        tracked.activity = ease_activity(tracked.activity, working);
        actor.activity = tracked.activity;
        let state = tracked
            .animation
            .as_ref()
            .map_or(states::IDLE, |a| a.animator.state());
        let in_state = unit_in_state(state, moving || charging, cast.is_some());
        if let Some(sounds) = s.asset.sounds.as_deref() {
            crate::sounds::of_state(
                stage.sounds,
                sounds,
                id.0,
                true,
                &in_state,
                &events,
                position,
            );
        }
        // A hero gaining a level shines (rules `levelUp`), the light following it.
        if s.d.is_hero()
            && let Some(level) = combat.map(|c| c.stats.level)
            && self
                .levels
                .insert(id, level)
                .is_some_and(|before| level > before)
        {
            frame.leveled.push((id, position));
        }
        for (_, cues, _) in self.rising.iter().filter(|(hero, _, _)| *hero == id) {
            for &cue in cues {
                frame.moves.insert(cue, position);
            }
        }
        if let Some(effects) = s.asset.effects.as_deref() {
            let clip = tracked
                .animation
                .as_ref()
                .map_or((0, 0.0), |a| a.animator.current());
            tracked.cues.update(
                stage.effects,
                effects,
                id.0,
                tick,
                &Doing {
                    shown: true,
                    in_state: &in_state,
                    events: &events,
                },
                &Mount::of(info, s.asset.sockets.as_deref(), clip, actor),
                &mut frame.moves,
            );
        }
        actor.body = Some(selection(s));
        tracked.floor = flight.map(|_| floor);
        tracked.seen = tick;
        tracked.actor = *actor;
        let current = tracked.animation.as_ref().map(|a| a.animator.current());
        if let Some(goods) = cargo(stage, s, actor, current) {
            frame.actors.push(goods);
        }
    }

    /// The units no longer in view (`seen`, in id order), their effects stopped: the
    /// dead among them become corpses.
    pub fn leave(
        &mut self,
        effects: &mut EffectDirector,
        seen: &[EntityId],
    ) -> Vec<(EntityId, Tracked)> {
        let gone: Vec<EntityId> = self
            .tracked
            .keys()
            .copied()
            .filter(|id| seen.binary_search(id).is_err())
            .collect();
        gone.into_iter()
            .map(|id| {
                let mut tracked = self.tracked.remove(&id).expect("listed");
                tracked.cues.stop(effects);
                (id, tracked)
            })
            .collect()
    }

    /// Plays the level-up effect (and sound) on a hero at `at`.
    pub fn level_up(&mut self, stage: &mut Stage<'_>, hero: EntityId, at: Vec3, tick: u32) {
        let content = &stage.shared.content;
        let Some(rule) = content.rules.level_up.as_ref() else {
            return;
        };
        if let Some(effect) = stage.effects.find(rule.effect.as_str()) {
            let cues = stage.effects.play(Play {
                effect,
                tick: f64::from(tick),
                seed: hero.0.wrapping_mul(0x9e37_79b1) ^ tick,
                at,
                from: None,
                radius: None,
            });
            let length = content
                .effects
                .iter()
                .find(|e| e.id == rule.effect)
                .map_or(64, |e| e.duration_ticks);
            self.rising.push((hero, cues, tick + length));
        }
        if let Some(sound) = &rule.sound {
            stage.sounds.push(crate::sounds::SoundCue {
                sound: sound.to_string(),
                at: [at.x, at.z],
                hold: None,
            });
        }
    }

    /// Forgets the level-up effects that have ended by `tick`.
    pub fn settle(&mut self, tick: u32) {
        self.rising.retain(|(_, _, until)| *until > tick);
    }

    /// World position of a shooter's projectile socket in its current pose.
    pub fn socket(
        &self,
        models: &crate::models::ModelCatalog,
        source: EntityId,
        socket: Option<&str>,
        view: &View,
    ) -> Option<Vec3> {
        let socket = socket?;
        view.entity(source)?;
        let tracked = self.tracked.get(&source)?;
        let info = models.get(tracked.model);
        let (clip, time) = tracked.animation.as_ref()?.animator.current();
        let m = info.socket(socket, clip, time)?;
        let a = &tracked.actor;
        Some(a.position + a.rotation * (affine_point(&m, Vec3::ZERO) * a.scale))
    }
}

impl Tracked {
    /// The ground speed from the last presented position (stride matching), now that it
    /// stands at `(x, z)` (cells).
    fn pace(&mut self, (x, z): (f64, f64), moving: bool, tick: u32) {
        self.speed = match self.ground {
            Some((t, px, pz)) if moving && t < tick && tick - t <= 4 => {
                let step = ((x - px).powi(2) + (z - pz).powi(2)).sqrt() as f32 / (tick - t) as f32;
                let raw = step / TICK_SECONDS;
                if step > TELEPORT_DISTANCE {
                    self.speed
                } else {
                    Some(self.speed.map_or(raw, |s| s + (raw - s) * SPEED_SMOOTHING))
                }
            }
            _ if moving => self.speed,
            _ => None,
        };
        self.ground = Some((tick, x, z));
    }
}

/// Melee blade ribbons through the middle of a swing in its attack clip, sampled
/// [`BLADE_SUBSTEPS`] times a tick between the blade sockets.
fn blades(
    effects: &mut EffectDirector,
    s: &Shown<'_>,
    actor: &Actor,
    animation: &UnitAnimation,
    attack: &canopy_sim::combat::view::AttackView,
    tick: u32,
) {
    let info = &s.info;
    let Some(state) = info.state(states::ATTACK) else {
        return;
    };
    if animation.animator.state() != states::ATTACK
        || !info.sockets.iter().any(|s| s == BLADE_BASE)
        || !info.sockets.iter().any(|s| s == BLADE_TIP)
    {
        return;
    }
    let contact = state.contact.unwrap_or(CONTACT);
    let duration = info.duration(state.clip);
    for k in (0..BLADE_SUBSTEPS).rev() {
        let at = tick as f32 - k as f32 / BLADE_SUBSTEPS as f32;
        let phase = attack_phase(at, attack.started, attack.impact, attack.ends, contact);
        if phase < BLADE_PHASE.0 || phase > BLADE_PHASE.1 {
            continue;
        }
        let time = phase.min(0.999_999) * duration;
        let world = |socket| {
            info.socket(socket, state.clip, time).map(|m| {
                actor.position + actor.rotation * (affine_point(&m, Vec3::ZERO) * actor.scale)
            })
        };
        if let (Some(base), Some(tip)) = (world(BLADE_BASE), world(BLADE_TIP)) {
            effects.blade(
                s.e.id().0,
                attack.started,
                BladeSample {
                    tick: f64::from(at),
                    base,
                    tip,
                },
            );
        }
    }
}

/// The goods a worker carries at its back socket (or the old fixed offset): a fruit
/// kind's own chunk (D167), else the item's model.
fn cargo(
    stage: &mut Stage<'_>,
    s: &Shown<'_>,
    actor: &Actor,
    current: Option<(u16, f32)>,
) -> Option<Actor> {
    let content = &stage.shared.content;
    let cargo = s.e.work.as_ref()?.cargo.as_ref()?;
    let item = content.definition(cargo.item.as_str())?;
    let item_asset = cargo
        .model
        .as_ref()
        .and_then(|m| content.asset(m.as_str()))
        .or_else(|| content.look(item.id.as_str()))?;
    let item_file = item_asset.file.clone()?;
    let item_scale = CARGO_SCALE * item_asset.scale.unwrap_or(1.0) as f32;
    let item_model = stage.models.index(stage.shared.pack.as_deref(), &item_file);
    let info = &s.info;
    let socket = current.and_then(|(clip, time)| info.socket(CARGO_SOCKET, clip, time));
    let rest = info
        .clips
        .first()
        .and_then(|_| info.socket(CARGO_SOCKET, 0, 0.0));
    let (offset, turn) = match (socket, rest) {
        (Some(now), Some(rest)) => (
            affine_point(&now, Vec3::ZERO) * s.scale,
            affine_rotation(&now) * affine_rotation(&rest).inverse(),
        ),
        _ => (Vec3::new(0.0, 0.52, 0.24) * s.visual, Quat::IDENTITY),
    };
    let world_scale = if socket.is_some() { s.scale } else { s.visual };
    let mut goods = Actor::new(
        key(Part::Cargo, 0, s.e.id().0),
        item_model,
        actor.position + actor.rotation * offset,
        actor.rotation * turn,
        Vec3::splat(world_scale * item_scale),
    );
    goods.snap = actor.snap;
    goods.opacity = actor.opacity;
    Some(goods)
}
