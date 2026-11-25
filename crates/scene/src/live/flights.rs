//! Missiles and shells between launch and impact: their effect's model layers fly from
//! the shooter's projectile socket (or a little above its floor) to the target along the
//! effect's arc; each plays its shooter's launch effect as it leaves and, a missile, its
//! impact effect where it lands (old `ProjectileEffects`).

use super::{
    Actor, Part, cells, key,
    presenter::{Frame, Stage},
    units::Units,
};
use crate::effects::Play;
use canopy_content::{Content, effects::Layer as EffectLayer};
use canopy_sim::{
    catalog::Def,
    combat::{Missile, Shell, projectiles::Aim},
    entity::{EntityId, Milli},
};
use glam::{EulerRot, Quat, Vec3};
use std::collections::{BTreeMap, BTreeSet};

/// Missiles start this far above the shooter's floor without a socket.
const LAUNCH_HEIGHT: f32 = 0.75;
/// Height above the target's floor where missiles land; shells land on the ground.
const MISSILE_IMPACT_HEIGHT: f32 = 0.5;
const SHELL_IMPACT_HEIGHT: f32 = 0.1;

/// A projectile effect's model layer as drawn.
#[derive(Debug, Clone)]
struct Layer {
    model: u32,
    arc: f32,
    local: Quat,
    size: f32,
    offset: Vec3,
}

/// One missile or shell of the view.
struct Flight<'a> {
    part: Part,
    id: u32,
    /// The ability cast a missile carries.
    cast: Option<u32>,
    source: EntityId,
    /// A missile's target.
    target: Option<EntityId>,
    definition: Def,
    origin: &'a Aim,
    destination: &'a Aim,
    launched: u32,
    impact: u32,
}

impl<'a> Flight<'a> {
    fn missile(m: &'a Missile) -> Self {
        Self {
            part: Part::Missile,
            id: m.id,
            cast: m.enhancement.as_ref().map(|e| e.cast),
            source: m.source,
            target: Some(m.target),
            definition: m.definition,
            origin: &m.origin,
            destination: &m.destination,
            launched: m.launched,
            impact: m.impact,
        }
    }

    fn shell(s: &'a Shell) -> Self {
        Self {
            part: Part::Shell,
            id: s.id,
            cast: None,
            source: s.source,
            target: None,
            definition: s.definition,
            origin: &s.origin,
            destination: &s.target,
            launched: s.launched,
            impact: s.impact,
        }
    }

    /// Where it lands: a little above the target's floor, a shell on the ground.
    fn end(&self, stage: &Stage<'_>) -> Vec3 {
        let lift = if self.part == Part::Shell {
            SHELL_IMPACT_HEIGHT
        } else {
            MISSILE_IMPACT_HEIGHT
        };
        aim_point(stage, self.destination, lift)
    }
}

/// `aim`'s point `lift` above its floor and elevation.
fn aim_point(stage: &Stage<'_>, aim: &Aim, lift: f32) -> Vec3 {
    let position: Milli = aim.position;
    let (x, z) = cells(position);
    Vec3::new(
        x as f32,
        stage.shared.floors.floor(position, aim.surface.as_deref())
            + lift
            + aim.elevation_cm as f32 / 100.0,
        z as f32,
    )
}

/// A weapon effect to play this tick.
struct WeaponCue {
    effect: usize,
    from: Vec3,
    at: Vec3,
    /// Flight ticks of a launch; an impact has none.
    launch: Option<f64>,
    target: Option<u32>,
    /// The flight's id (its seed) and the tick the effect starts.
    id: u32,
    tick: u32,
}

/// The flights in view and the effects their weapons played.
#[derive(Default)]
pub(super) struct Flights {
    /// Where each flight left from, with its launch tick.
    origins: BTreeMap<(Part, u32), (u32, Vec3)>,
    /// Weapon flights whose launch effect played (with their launch tick).
    fired: BTreeMap<(Part, u32), u32>,
    /// Missiles whose impact effect played (with their launch tick).
    struck: BTreeMap<u32, u32>,
    /// Projectile effects' model layers, by effect.
    projectiles: BTreeMap<String, Vec<Layer>>,
    /// Weapon missiles carrying an ability cast this tick: position and direction.
    missile_poses: BTreeMap<u32, (Vec3, Vec3)>,
}

impl Flights {
    pub fn reset(&mut self) {
        self.origins.clear();
        self.missile_poses.clear();
    }

    /// Where the missiles carrying ability casts are this tick, by cast.
    pub fn missile_poses(&self) -> &BTreeMap<u32, (Vec3, Vec3)> {
        &self.missile_poses
    }

    /// The model layers of projectile effect `effect`, loaded once.
    pub fn projectile_layers(&mut self, stage: &mut Stage<'_>, effect: &str) {
        self.layers(stage, effect);
    }

    fn layers(&mut self, stage: &mut Stage<'_>, effect: &str) -> Vec<Layer> {
        if let Some(layers) = self.projectiles.get(effect) {
            return layers.clone();
        }
        let content = stage.shared.content.clone();
        let mut layers = Vec::new();
        if let Some(effect_def) = content.effects.iter().find(|e| e.id.as_str() == effect) {
            for layer in effect_def.layers.iter().filter(|l| l.enabled) {
                if let Some(drawn) = layer_of(stage, &content, layer) {
                    layers.push(drawn);
                }
            }
        }
        self.projectiles.insert(effect.to_owned(), layers.clone());
        layers
    }

    /// The flights between launch and impact this tick, their layers posed along the arc.
    pub fn present(&mut self, stage: &mut Stage<'_>, frame: &mut Frame<'_>, units: &Units) {
        let (view, tick) = (frame.view, frame.tick);
        let content = stage.shared.content.clone();
        let mut live: BTreeSet<(Part, u32)> = BTreeSet::new();
        self.missile_poses.clear();
        let flights: Vec<Flight> = view
            .battle
            .missiles
            .iter()
            .map(Flight::missile)
            .chain(view.battle.shells.iter().map(Flight::shell))
            .filter(|f| tick >= f.launched && tick < f.impact)
            .collect();
        for f in flights {
            let d = frame.catalog.get(f.definition);
            let Some(asset) = content.look(d.id.as_str()) else {
                continue;
            };
            let Some(effect) = asset.projectile.clone() else {
                continue;
            };
            let layers = self.layers(stage, effect.as_str());
            if layers.is_empty() {
                continue;
            }
            live.insert((f.part, f.id));
            let cached = self
                .origins
                .get(&(f.part, f.id))
                .filter(|(l, _)| *l == f.launched)
                .map(|o| o.1);
            let start = match cached {
                Some(p) => p,
                None => {
                    // Only a fresh launch samples the shooter's socket; late sightings use the
                    // recorded origin.
                    let socket = (tick <= f.launched + 1)
                        .then(|| {
                            units.socket(
                                stage.models,
                                f.source,
                                asset.projectile_socket.as_deref(),
                                view,
                            )
                        })
                        .flatten();
                    let p = socket.unwrap_or_else(|| aim_point(stage, f.origin, LAUNCH_HEIGHT));
                    self.origins.insert((f.part, f.id), (f.launched, p));
                    p
                }
            };
            let end = f.end(stage);
            let t = ((tick - f.launched) as f32 / (f.impact - f.launched).max(1) as f32).max(0.0);
            let arc = layers[0].arc;
            let position = start.lerp(end, t) + Vec3::Y * 4.0 * arc * t * (1.0 - t);
            let mut tangent = end - start;
            tangent.y += 4.0 * arc * (1.0 - 2.0 * t);
            let tangent = tangent.try_normalize().unwrap_or(Vec3::Y);
            let rotation = Quat::from_rotation_arc(Vec3::Y, tangent);
            if let Some(cast) = f.cast {
                self.missile_poses.insert(cast, (position, tangent));
            }
            let scale = d.model_scale.unwrap_or(1.0) as f32;
            for (i, layer) in layers.iter().enumerate() {
                frame.actors.push(Actor::new(
                    key(f.part, i as u8, f.id),
                    layer.model,
                    position + layer.offset,
                    rotation * layer.local,
                    Vec3::splat(scale * layer.size),
                ));
            }
            match f.part {
                Part::Shell => frame.counts.shells += 1,
                _ => frame.counts.missiles += 1,
            }
        }
        self.origins.retain(|k, _| live.contains(k));
    }

    /// Launch and impact effects of weapons (`presentation.launchEffect`, `impactEffect`):
    /// each missile or shell plays its shooter's launch effect once as it leaves, and each
    /// missile its impact effect once where it lands (shell impacts play with the shells).
    pub fn weapon_effects(&mut self, stage: &mut Stage<'_>, frame: &Frame<'_>, units: &Units) {
        let (view, tick) = (frame.view, frame.tick);
        let content = stage.shared.content.clone();
        let flights = view
            .battle
            .missiles
            .iter()
            .map(Flight::missile)
            .chain(view.battle.shells.iter().map(Flight::shell));
        let mut live: BTreeSet<(Part, u32)> = BTreeSet::new();
        let mut cues: Vec<WeaponCue> = Vec::new();
        for f in flights {
            let (part, id, launched, impact) = (f.part, f.id, f.launched, f.impact);
            live.insert((part, id));
            let Some(look) = content.look(frame.catalog.id(f.definition).as_str()) else {
                continue;
            };
            let end = f.end(stage);
            if let Some(effect) = look
                .launch_effect
                .as_ref()
                .and_then(|e| stage.effects.find(e.as_str()))
                && tick >= launched
                && tick <= launched + 2
                && self.fired.get(&(part, id)) != Some(&launched)
            {
                self.fired.insert((part, id), launched);
                let start = self
                    .origins
                    .get(&(part, id))
                    .filter(|(l, _)| *l == launched)
                    .map(|o| o.1)
                    .or_else(|| {
                        units.socket(
                            stage.models,
                            f.source,
                            look.projectile_socket.as_deref(),
                            view,
                        )
                    })
                    .unwrap_or_else(|| aim_point(stage, f.origin, LAUNCH_HEIGHT));
                cues.push(WeaponCue {
                    effect,
                    from: start,
                    at: end,
                    launch: Some(f64::from(impact.saturating_sub(launched).max(1))),
                    target: f.target.map(|t| t.0),
                    id,
                    tick: launched,
                });
            }
            if part == Part::Missile
                && tick >= impact
                && self.struck.get(&id) != Some(&launched)
                && let Some(effect) = look
                    .impact_effect
                    .as_ref()
                    .and_then(|e| stage.effects.find(e.as_str()))
            {
                self.struck.insert(id, launched);
                cues.push(WeaponCue {
                    effect,
                    from: end,
                    at: end,
                    launch: None,
                    target: None,
                    id,
                    tick: impact,
                });
            }
            if part == Part::Missile
                && tick >= impact
                && tick <= impact + 2
                && let Some(sounds) = look.sounds.as_deref()
            {
                crate::sounds::of_moment(
                    stage.sounds,
                    sounds,
                    canopy_content::sounds::Moment::Impact,
                    [end.x, end.z],
                );
            }
        }
        for cue in cues {
            let play = Play {
                effect: cue.effect,
                tick: f64::from(cue.tick),
                seed: cue.id.wrapping_mul(0x9e37_79b1) ^ cue.tick,
                at: cue.at,
                from: Some(cue.from),
            };
            match cue.launch {
                Some(flight) => stage.effects.play_flight(play, flight, cue.target),
                None => stage.effects.play(play),
            };
        }
        self.fired.retain(|k, _| live.contains(k));
        self.struck
            .retain(|k, _| live.contains(&(Part::Missile, *k)));
    }
}

/// A projectile effect layer's model as drawn: the model its Mesh draws, turned and sized
/// as the layer says, where its Shape places it, arcing as it travels; its model loaded.
fn layer_of(stage: &mut Stage<'_>, content: &Content, layer: &EffectLayer) -> Option<Layer> {
    let track = canopy_fx::track::track(&layer.graph).ok()??;
    let (asset, index, rotation) = track.outputs.iter().find_map(|o| match o {
        canopy_fx::track::Output::Mesh {
            model,
            index,
            rotation,
            ..
        } => Some((model.as_str(), *index, *rotation)),
        _ => None,
    })?;
    let path = content.asset_file(asset, canopy_content::assets::FileRole::Geometry, index)?;
    let offset = layer.offset.as_ref().map_or(Vec3::ZERO, |o| {
        Vec3::new(o.x as f32, o.y as f32, o.z as f32)
    }) + Vec3::from_array(track.offset);
    let size = match track.size {
        canopy_fx::track::Scalar::Fixed(size) => size,
        _ => 1.0,
    };
    Some(Layer {
        model: stage.models.index(stage.shared.pack.as_deref(), &path),
        arc: layer
            .travel
            .as_ref()
            .and_then(|t| t.arc_height)
            .unwrap_or(0.0) as f32,
        local: Quat::from_euler(EulerRot::XYZ, rotation[0], rotation[1], rotation[2]),
        size,
        offset,
    })
}
