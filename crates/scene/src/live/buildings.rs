//! Buildings as they are drawn: while under construction the race's scaffold rises from
//! the ground until the reveal point, then retracts, with dust puffing off it (old
//! `ConstructionScaffold`); built, they rest, work and spawn (D65), a tower's turret
//! turning to what its crew shoots at (D68); damaged ones in sight burn (D46,
//! [`crate::damage`]). A deposit under a building placed on it is drawn as that building
//! once it shows (D62).

use super::{
    Actor, Part, key,
    presenter::{Frame, Posed, Shown, Stage},
    selection,
};
use crate::{
    animation::{BuildingAnimation, building_states},
    damage::{Damaged, Fires},
    effects::{EffectDirector, Play},
    models::ModelInfo,
    obstruction::Hull,
    state_effects::{Doing, Mount, StateCues, building_in_state, ease_activity},
};
use canopy_content::game::{ConstructionPresentation, Creation, NetworkRole};
use canopy_sim::{catalog::Catalog, entity::EntityId, view::View};
use glam::{EulerRot, Vec3};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

/// Radians a turret turns per tick (about 7 a second).
const TURRET_TURN: f32 = 0.18;

/// A built building's animation and the state effects it is playing (D65).
#[derive(Debug, Clone)]
struct Track {
    model: u32,
    animation: Option<BuildingAnimation>,
    cues: StateCues,
    /// Eases towards 1 while it works and back to 0 at rest.
    activity: f32,
    seen: u32,
    /// A turret's bearing in model space (radians).
    aim: f32,
}

/// What a tower's crew does this tick.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Tower {
    /// A shot left this tick.
    fired: bool,
    /// Where its target stands (cells).
    target: Option<[f32; 2]>,
}

/// Construction dust of one building (old `ConstructionScaffold` dust timing).
#[derive(Debug, Clone, Default)]
struct Dust {
    progress: Option<f64>,
    last: f64,
    next: f64,
    cues: Vec<u32>,
}

/// The buildings in view, their construction dust and their fires.
pub(super) struct Buildings {
    tracks: BTreeMap<EntityId, Track>,
    dust: BTreeMap<EntityId, Dust>,
    /// Construction dust effect and interval by building definition.
    dust_effects: BTreeMap<String, (usize, u32)>,
    /// Fires of damaged buildings.
    fires: Fires,
    /// Solid meshes of burning buildings' models, by model (fire spots sit on them).
    hulls: BTreeMap<u32, Option<Arc<Hull>>>,
}

/// Towers fight through their crew (D68): what each lookout's crew aims at, and whether
/// it fired this tick, for the tower's attack clip and turret.
pub(super) fn towers(view: &View) -> BTreeMap<EntityId, Tower> {
    let mut towers: BTreeMap<EntityId, Tower> = BTreeMap::new();
    for a in &view.entities {
        let Some(combat) = a.combat.as_ref() else {
            continue;
        };
        let (Some(host), Some(attack)) = (combat.garrison, combat.attack.as_ref()) else {
            continue;
        };
        let target = attack
            .target
            .and_then(|t| view.entity(t))
            .map(|t| super::cells(t.public.position));
        let tower = towers.entry(host).or_default();
        tower.fired |= attack.impact == view.tick;
        if tower.target.is_none() {
            tower.target = target.map(|(x, z)| [x as f32, z as f32]);
        }
    }
    towers
}

/// The deposits drawn as the buildings placed on them (D62): every deposit under such a
/// building, unless the building still rises under its scaffold.
pub(super) fn covered(
    construction: &BTreeMap<String, ConstructionPresentation>,
    view: &View,
    catalog: &Catalog,
) -> BTreeSet<EntityId> {
    let mut covered = view.covered(catalog);
    if covered.is_empty() {
        return covered;
    }
    let rising: BTreeSet<(i32, i32)> = view
        .entities
        .iter()
        .filter_map(|e| {
            let d = catalog.get(e.definition());
            d.placement_on.as_ref()?;
            let progress = e.public.construction?;
            let style = construction.get(d.id.as_str())?;
            let total = match &d.creation {
                Some(Creation::Construct { work_ticks, .. }) if *work_ticks > 0 => *work_ticks,
                _ => return None,
            };
            let (_, revealed) = construction_pose(f64::from(progress) / f64::from(total), style);
            (!revealed).then_some((e.public.position.x, e.public.position.y))
        })
        .collect();
    covered.retain(|id| {
        view.entity(*id)
            .is_none_or(|e| !rising.contains(&(e.public.position.x, e.public.position.y)))
    });
    covered
}

/// The scaffold's rise and the building's reveal at construction `progress` (old
/// `constructionPose`).
fn construction_pose(progress: f64, c: &ConstructionPresentation) -> (f64, bool) {
    let p = if progress.is_finite() {
        progress.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let rise = if p < c.reveal_at {
        p / c.reveal_at
    } else {
        (1.0 - (p - c.reveal_at) / (c.retract_until - c.reveal_at)).max(0.0)
    };
    (rise, p >= c.reveal_at)
}

/// Old dust randomness: a hash of the building and tick, never the simulation's stream.
fn dust_random(seed: u32, salt: u32) -> f32 {
    let mut n = seed ^ (salt + 1).wrapping_mul(0x85eb_ca6b);
    n = (n ^ (n >> 16)).wrapping_mul(0x7feb_352d);
    n = (n ^ (n >> 15)).wrapping_mul(0x846c_a68b);
    (f64::from(n ^ (n >> 16)) / 4_294_967_296.0) as f32
}

impl Buildings {
    /// The buildings of a match whose races build with `construction` styles, their dust
    /// played from `effects`.
    pub fn new(content: &canopy_content::Content, effects: &EffectDirector) -> Self {
        let mut dust_effects = BTreeMap::new();
        for race in content.rules.races.values() {
            if let Some(style) = &race.construction
                && let Some(effect) = effects.find(style.dust_effect.as_str())
            {
                for id in &race.roster {
                    dust_effects.insert(id.to_string(), (effect, style.dust_interval_ticks));
                }
            }
        }
        Self {
            tracks: BTreeMap::new(),
            dust: BTreeMap::new(),
            dust_effects,
            fires: Fires::default(),
            hulls: BTreeMap::new(),
        }
    }

    pub fn reset(&mut self) {
        self.tracks.clear();
        self.dust.clear();
        self.fires = Fires::default();
    }

    /// Presents building `s` this tick; its scaffold joins the frame's actors. Whether
    /// the building itself shows (a scaffold may still hide it).
    pub fn present(
        &mut self,
        stage: &mut Stage<'_>,
        frame: &mut Frame<'_>,
        s: &Shown<'_>,
        actor: &mut Actor,
        tower: Option<Tower>,
    ) -> bool {
        let (e, d, id, tick, info) = (s.e, s.d, s.e.id(), frame.tick, &s.info);
        frame.counts.buildings += 1;
        let mut show_body = true;
        if let Some(progress) = e.public.construction
            && let Some(style) = stage.shared.construction.get(d.id.as_str())
        {
            let total = match &d.creation {
                Some(Creation::Construct { work_ticks, .. }) => *work_ticks,
                _ => 0,
            };
            let p = if total > 0 {
                f64::from(progress) / f64::from(total)
            } else {
                1.0
            };
            let (rise, revealed) = construction_pose(p, style);
            show_body = revealed;
            frame.sites.insert(id);
            self.construction_dust(stage.effects, s, style, (p, rise), actor, tick);
            if rise > 0.0
                && let Some(scaffold) = stage.asset_model(style.scaffold.as_str())
            {
                let scaffold = Self::scaffold(
                    &stage.models.shared(scaffold),
                    scaffold,
                    s,
                    style,
                    rise,
                    actor,
                );
                frame.actors.push(scaffold);
            }
        }
        actor.body = Some(selection(s));
        if e.public.construction.is_none() && !info.missing {
            // A network node pressurises the network while it powers it (D66).
            let node = d
                .network
                .as_ref()
                .is_some_and(|n| n.role == NetworkRole::Node);
            self.animate(stage, frame, s, node, tower, actor);
        }
        // Built buildings in sight burn when damaged (deposits and mines do not).
        let max_hp = e
            .combat
            .as_ref()
            .map(|c| c.stats.max_hp)
            .filter(|&m| m > 0)
            .or_else(|| d.body.as_ref().map(|b| b.max_hp));
        if e.public.construction.is_none()
            && e.public.resource.is_none()
            && !e.remembered
            && let (Some(hp), Some(max_hp)) = (e.public.hp, max_hp)
            && hp > 0
            && max_hp > 0
            && !info.missing
        {
            frame.damaged.push(Damaged {
                entity: id.0,
                model: s.model,
                health: hp as f32 / max_hp as f32,
                position: actor.position,
                rotation: actor.rotation,
                scale: s.scale,
            });
        }
        show_body
    }

    /// The race's scaffold (`model`, described by `scaffold`) fitted round the building's
    /// bounds and padding, sunk by how much of it has not yet risen.
    fn scaffold(
        scaffold: &ModelInfo,
        model: u32,
        s: &Shown<'_>,
        style: &ConstructionPresentation,
        rise: f64,
        actor: &Actor,
    ) -> Actor {
        let bmin = Vec3::from_array(s.info.rest_min) * s.scale;
        let bmax = Vec3::from_array(s.info.rest_max) * s.scale;
        let pad = style.padding as f32 * 2.0;
        let size = (bmax - bmin) + Vec3::splat(pad);
        let centre = (bmin + bmax) * 0.5;
        let smin = Vec3::from_array(scaffold.rest_min);
        let smax = Vec3::from_array(scaffold.rest_max);
        let source = (smax - smin).max(Vec3::splat(0.001));
        let fit = size / source;
        let origin = (smin + smax) * 0.5;
        let ground = bmin.y.min(0.0);
        let buried = size.y * (1.0 - rise as f32);
        let local = Vec3::new(
            centre.x - origin.x * fit.x,
            ground - buried - smin.y * fit.y,
            centre.z - origin.z * fit.z,
        );
        let mut a = Actor::new(
            key(Part::Scaffold, 0, s.e.id().0),
            model,
            actor.position + actor.rotation * local,
            actor.rotation,
            fit,
        );
        a.color = actor.color;
        a
    }

    /// A built building at work (D65): its rest, work and spawn clips from what anyone
    /// sees of it (busy, finished cycles), its sockets for effects, the looping effects of
    /// its current state and the one-shot effects of the clip events it crossed. A
    /// building without clips still rests or works for its effects and glow (a deposit's
    /// `always` motes). A remembered building rests: what it does out of sight is not
    /// shown.
    fn animate(
        &mut self,
        stage: &mut Stage<'_>,
        frame: &mut Frame<'_>,
        s: &Shown<'_>,
        node: bool,
        tower: Option<Tower>,
        actor: &mut Actor,
    ) {
        use building_states::{IDLE, WORK};
        let (e, id, tick, info) = (s.e, s.e.id(), frame.tick, &s.info);
        let work = e.work.as_ref();
        let shown = !e.remembered;
        // A network node works for as long as it powers its disc: it is complete and stands
        // inside the network (its gauge pressurises and its stack vents, D66).
        let unpowered = work.is_some_and(|w| w.unpowered);
        let busy = shown && (work.is_some_and(|w| w.busy) || (node && !unpowered));
        let cycles = work.map_or(0, |w| w.cycles);
        let track = self.tracks.entry(id).or_insert_with(|| Track {
            model: s.model,
            animation: BuildingAnimation::new(info),
            cues: StateCues::default(),
            activity: 0.0,
            seen: tick,
            aim: 0.0,
        });
        if track.model != s.model {
            track.cues.stop(stage.effects);
            track.model = s.model;
            track.animation = BuildingAnimation::new(info);
        }
        track.seen = tick;
        // A tower's turret turns towards what its crew shoots at, at a machine's pace, and
        // holds its bearing when the fight ends.
        let fired = shown && tower.is_some_and(|t| t.fired);
        if info.turret.is_some() {
            if let Some([tx, tz]) = tower.and_then(|t| t.target).filter(|_| shown) {
                let to = actor.position;
                let world = (tx - to.x).atan2(tz - to.z);
                let (yaw, _, _) = actor.rotation.to_euler(EulerRot::YXZ);
                let turn = (world - yaw - track.aim + std::f32::consts::PI)
                    .rem_euclid(std::f32::consts::TAU)
                    - std::f32::consts::PI;
                track.aim += turn.clamp(-TURRET_TURN, TURRET_TURN);
            }
            actor.aim = Some(track.aim);
        }
        let (events, clip) = match &mut track.animation {
            Some(animation) => {
                let events = animation.step(info, busy, cycles, fired);
                actor.poses = animation.animator.poses(info);
                (events, Some(animation.animator.current()))
            }
            None => (Vec::new(), None),
        };
        let state = track
            .animation
            .as_ref()
            .map_or(if busy { WORK } else { IDLE }, |a| a.animator.state());
        // Machinery spins up and winds down over about half a second.
        track.activity = ease_activity(track.activity, state != IDLE);
        actor.activity = track.activity;
        if let Some(clip) = clip {
            frame.posed.push((
                id.0,
                Posed {
                    info: info.clone(),
                    clip: Some(clip),
                    position: actor.position,
                    rotation: actor.rotation,
                    scale: actor.scale,
                },
            ));
        }
        let in_state = building_in_state(state);
        if let Some(sounds) = s.asset.sounds.as_deref() {
            crate::sounds::of_state(
                stage.sounds,
                sounds,
                id.0,
                shown,
                &in_state,
                &events,
                actor.position,
            );
        }
        let Some(effects) = s.asset.effects.as_deref() else {
            return;
        };
        track.cues.update(
            stage.effects,
            effects,
            id.0,
            tick,
            &Doing {
                shown,
                in_state: &in_state,
                events: &events,
            },
            &Mount::of(
                info,
                s.asset.sockets.as_deref(),
                clip.unwrap_or((0, 0.0)),
                actor,
            ),
            &mut frame.moves,
        );
    }

    /// Construction dust on a rising scaffold (old `ConstructionScaffold.update`): three
    /// puffs at once — two on the roof, one on a side — every interval while work advances
    /// in sight.
    fn construction_dust(
        &mut self,
        effects: &mut EffectDirector,
        s: &Shown<'_>,
        style: &ConstructionPresentation,
        (progress, rise): (f64, f64),
        actor: &Actor,
        tick: u32,
    ) {
        let Some(&(effect, interval)) = self.dust_effects.get(s.d.id.as_str()) else {
            return;
        };
        let id = s.e.id();
        let now = f64::from(tick);
        let visible = !s.e.remembered;
        let dust = self.dust.entry(id).or_default();
        if !visible || progress >= 1.0 || now < dust.last {
            effects.stop(&std::mem::take(&mut dust.cues));
        }
        if visible
            && dust.progress.is_some_and(|before| progress > before)
            && progress < 1.0
            && now >= dust.next
        {
            let bmin = Vec3::from_array(s.info.rest_min) * s.scale;
            let bmax = Vec3::from_array(s.info.rest_max) * s.scale;
            let size = (bmax - bmin) + Vec3::splat(style.padding as f32 * 2.0);
            let centre = (bmin + bmax) * 0.5;
            let ground = bmin.y.min(0.0);
            let buried = size.y * (1.0 - rise as f32);
            let shown = size.y * rise as f32;
            let seed = id.0.wrapping_mul(0x9e37_79b1) ^ tick;
            let random = |salt| dust_random(seed, salt);
            let (x, z) = (size.x * 0.5, size.z * 0.5);
            for i in 0..3u32 {
                let mut local = Vec3::new(
                    (random(i * 5) * 2.0 - 1.0) * x,
                    size.y + 0.15,
                    (random(i * 5 + 1) * 2.0 - 1.0) * z,
                );
                if i == 2 {
                    let edge = (random(i * 5 + 2) * 4.0).floor() as u32;
                    if edge < 2 {
                        local.x = if edge == 0 { -1.0 } else { 1.0 } * (x + 0.35);
                    } else {
                        local.z = if edge == 2 { -1.0 } else { 1.0 } * (z + 0.35);
                    }
                    local.y = buried + (shown * random(i * 5 + 3)).max(0.15);
                }
                let root = Vec3::new(centre.x, ground - buried, centre.z) + local;
                dust.cues.extend(effects.play(Play {
                    effect,
                    tick: now,
                    seed: seed.wrapping_add((i + 1).wrapping_mul(7919)),
                    at: actor.position + actor.rotation * root,
                    from: None,
                    radius: None,
                }));
            }
            dust.last = now;
            dust.next = now + f64::from(interval) * f64::from(0.7 + random(31) * 0.6);
        }
        dust.progress = Some(progress);
    }

    /// The buildings no longer in view stop their effects.
    pub fn leave(&mut self, effects: &mut EffectDirector, tick: u32) {
        let stale: Vec<EntityId> = self
            .tracks
            .iter()
            .filter(|(_, b)| b.seen != tick)
            .map(|(&id, _)| id)
            .collect();
        for id in stale {
            let mut track = self.tracks.remove(&id).expect("listed");
            track.cues.stop(effects);
        }
    }

    /// The tick's fires on the damaged buildings, and the dust of the buildings no longer
    /// under construction (not in `sites`) stopped.
    pub fn finish(
        &mut self,
        stage: &mut Stage<'_>,
        damaged: &[Damaged],
        sites: &BTreeSet<EntityId>,
    ) {
        let fires = {
            let (models, pack, hulls) = (
                &*stage.models,
                stage.shared.pack.as_deref(),
                &mut self.hulls,
            );
            self.fires.update(damaged, |model| {
                let info = models.get(model);
                let hull = hulls
                    .entry(model)
                    .or_insert_with(|| pack.and_then(|p| Hull::of(p, &info.name)).map(Arc::new))
                    .clone();
                (
                    Vec3::from_array(info.rest_min),
                    Vec3::from_array(info.rest_max),
                    hull,
                )
            })
        };
        stage.effects.burn(fires);
        let effects = &mut *stage.effects;
        self.dust.retain(|id, dust| {
            let keep = sites.contains(id);
            if !keep {
                effects.stop(&dust.cues);
            }
            keep
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scaffolds_rise_then_retract_after_the_reveal() {
        let style = ConstructionPresentation {
            scaffold: canopy_content::Id::new("s").unwrap(),
            padding: 0.4,
            reveal_at: 0.9,
            retract_until: 0.95,
            dust_effect: canopy_content::Id::new("d").unwrap(),
            dust_interval_ticks: 8,
        };
        assert_eq!(construction_pose(0.0, &style), (0.0, false));
        let (rise, shown) = construction_pose(0.45, &style);
        assert!((rise - 0.5).abs() < 1e-9 && !shown);
        assert_eq!(construction_pose(0.9, &style), (1.0, true));
        let (rise, shown) = construction_pose(0.925, &style);
        assert!((rise - 0.5).abs() < 1e-9 && shown);
        assert_eq!(construction_pose(1.0, &style), (0.0, true));
        assert_eq!(construction_pose(f64::NAN, &style), (0.0, false));
    }
}
