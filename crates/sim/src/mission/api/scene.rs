//! Scenes and their statements (docs/scripting.md "Scenes"), and what scenes use: cinematic
//! mode, the scripted camera, saved cameras and shot presets, fades, effects and lights at
//! points.
//!
//! A scene is a function of the script's `Scenes` table, started with `Scene.Play`. Every
//! run calls it from the top. Each call it makes to the API, other than a query, is a
//! numbered statement: the statements done in earlier runs are passed over (they answer
//! nothing), the next one is done, and a wait whose time has not come ends the run there
//! ([`SUSPEND`]). When the function returns, the scene is over. A skip does every remaining
//! statement at once, as its [`Step`] says: waits pass, walks end where they lead, turns are
//! made, lines are dropped, cameras cut and fades jump to their end, so the world stands as
//! if the scene had played.

use super::{Api, Arg, Args, Reply, alive, cell, milli, none, one, round};
use crate::entity::Milli;
use crate::mission::{
    TICKS_PER_SECOND,
    cinema::{
        self, Fade, MAX_ANIMATIONS, MAX_POINT_EFFECTS, MAX_POINT_LIGHTS, MAX_SCENE_MOVES, OPAQUE,
        PointEffect, PointLight, Pose, Preset, PresetKind, SceneMove, ScenePlay, Shot, Side,
    },
    effect::MissionEffect,
    entity_by_placement,
    sandbox::{SUSPEND, Scalar},
    spec::{Function, Step},
    state::{Camera, Scene},
};
use canopy_content::game::Kind as DefKind;

/// The least time a scene waits for a walk before it gives up on it.
const STUCK_TICKS: u32 = 3 * TICKS_PER_SECOND;
/// Non-looping animations are forgotten this long after they started, ticks.
const ANIMATION_MEMORY: u32 = 30 * TICKS_PER_SECOND;
/// A one-shot effect at a point is kept this long past its own length (its particles'
/// tails), ticks.
const EFFECT_TAIL: u32 = 10 * TICKS_PER_SECOND;

impl Api<'_> {
    /// The scene to call after the events, once a skip has placed its walks.
    pub(super) fn scene_due(&mut self) -> Option<String> {
        let play = self.draft.cinema.scene.as_mut()?;
        let name = play.name.clone();
        if play.skipping {
            // Walks still under way end where they lead before anything else of the
            // scene is done at once.
            for SceneMove {
                placement,
                destination,
                ..
            } in std::mem::take(&mut play.moves)
            {
                self.effects.push(MissionEffect::Place {
                    placement,
                    destination,
                    walking: true,
                });
            }
        }
        self.cursor = Some(0);
        Some(name)
    }

    pub(super) fn skipping(&self) -> bool {
        self.cursor.is_some() && self.draft.cinema.scene.as_ref().is_some_and(|s| s.skipping)
    }

    /// A call the scene makes that is not a query, played as its step says.
    pub(super) fn statement(&mut self, function: &Function, args: &Args) -> Reply {
        match function.step {
            Step::Read => self.counted(function, args),
            Step::Change => self.step(|api, skipping| {
                if skipping {
                    api.counted(function, args)
                } else {
                    api.walked(function, args)
                }
            }),
            Step::Show => self.step(|api, skipping| {
                if skipping {
                    none()
                } else {
                    api.walked(function, args)
                }
            }),
            Step::Move => self.step(|api, skipping| {
                if skipping {
                    api.instant(function, args)
                } else {
                    api.walked(function, args)
                }
            }),
            Step::Line => {
                let reply = self.step(|api, skipping| {
                    if skipping {
                        none()
                    } else {
                        api.counted(function, args)
                    }
                })?;
                self.wait_step(|api| Ok(!api.dialogue_busy()))?;
                Ok(reply)
            }
            // A wait's implementation answers whether it is over.
            Step::Wait => self.wait_step(|api| {
                let reply = (function.call)(api, args)?;
                Ok(matches!(reply.first(), Some(Scalar::Boolean(true))))
            }),
        }
    }

    /// The next statement index; done before when below the scene's count.
    fn next_statement(&mut self) -> (bool, bool) {
        let cursor = self.cursor.as_mut().expect("in the scene");
        let index = *cursor;
        *cursor += 1;
        let play = self.draft.cinema.scene.as_ref().expect("a scene in play");
        (index < play.done, play.skipping)
    }

    fn done(&mut self) {
        let tick = self.state.tick;
        if let Some(play) = self.draft.cinema.scene.as_mut() {
            play.done += 1;
            play.since = tick;
        }
    }

    fn step(&mut self, act: impl FnOnce(&mut Self, bool) -> Reply) -> Reply {
        let (before, skipping) = self.next_statement();
        if before {
            return none();
        }
        let reply = act(self, skipping)?;
        self.done();
        Ok(reply)
    }

    fn wait_step(&mut self, ready: impl FnOnce(&mut Self) -> Result<bool, String>) -> Reply {
        let (before, skipping) = self.next_statement();
        if before {
            return none();
        }
        // Arguments are checked even when the wait is skipped.
        if !ready(self)? && !skipping {
            return Err(SUSPEND.into());
        }
        self.done();
        none()
    }

    /// A statement done now; a walk is remembered for a skip.
    fn walked(&mut self, function: &Function, args: &Args) -> Reply {
        let effects = self.effects.len();
        let reply = self.counted(function, args)?;
        if let Some(MissionEffect::Move {
            placement,
            destination,
            ..
        }) = self.effects[effects..].last()
        {
            let (placement, destination) = (placement.clone(), *destination);
            let from =
                entity_by_placement(self.state, &placement).map_or(destination, |e| e.position);
            if let Some(play) = self.draft.cinema.scene.as_mut() {
                play.moves.retain(|m| m.placement != placement);
                play.moves.push(SceneMove {
                    placement,
                    destination,
                    from,
                });
                if play.moves.len() > MAX_SCENE_MOVES {
                    play.moves.remove(0);
                }
            }
        }
        Ok(reply)
    }

    /// A walk or turn a skip makes at once: the unit stands there, facing there.
    fn instant(&mut self, function: &Function, args: &Args) -> Reply {
        let effects = self.effects.len();
        let reply = self.counted(function, args)?;
        if let Some(effect) = self.effects.get_mut(effects) {
            *effect = match effect.clone() {
                MissionEffect::Move {
                    placement,
                    destination,
                    ..
                } => MissionEffect::Place {
                    placement,
                    destination,
                    walking: false,
                },
                MissionEffect::Face { placement } => {
                    let index = self
                        .draft
                        .facing
                        .iter()
                        .position(|f| f.placement == placement);
                    match index.map(|i| self.draft.facing.remove(i)) {
                        Some(facing) => MissionEffect::Turn {
                            placement,
                            target: facing.target,
                        },
                        None => MissionEffect::Face { placement },
                    }
                }
                other => other,
            };
        }
        Ok(reply)
    }

    /// The scene's function returned: the scene is over. A skipped scene finishes its
    /// turns and drops its line (its walks ended when the skip began).
    pub(in crate::mission) fn scene_ended(&mut self) {
        let tick = self.state.tick;
        let Some(play) = self.draft.cinema.scene.take() else {
            return;
        };
        if !play.skipping {
            return;
        }
        for facing in std::mem::take(&mut self.draft.facing) {
            self.effects.push(MissionEffect::Turn {
                placement: facing.placement,
                target: facing.target,
            });
        }
        self.draft.dialogue = None;
        self.draft.cinema.animations.retain(|a| a.looping);
        self.draft.cinema.skipped = Some(tick);
    }

    /// Animations of the living, the newest [`MAX_ANIMATIONS`]; effects and lights at
    /// points that are over.
    pub(in crate::mission) fn tidy_cinema(&mut self) {
        let tick = self.state.tick;
        let state = self.state;
        let cinema = &mut self.draft.cinema;
        cinema.animations.retain(|a| {
            (a.looping || tick.saturating_sub(a.start) < ANIMATION_MEMORY)
                && entity_by_placement(state, &a.placement).is_none_or(alive)
        });
        let extra = cinema.animations.len().saturating_sub(MAX_ANIMATIONS);
        cinema.animations.drain(..extra);
        cinema
            .effects
            .retain(|e| e.until.is_none_or(|until| tick < until));
        cinema
            .lights
            .retain(|l| l.to > 0 || tick < l.start.saturating_add(l.ticks));
        cinema
            .cues
            .retain(|c| tick < c.start.saturating_add(cinema::CUE_TICKS));
        let extra = cinema.cues.len().saturating_sub(cinema::MAX_CUES);
        cinema.cues.drain(..extra);
    }

    /// Seconds as ticks (nil: none); a skip makes everything instant.
    fn blend(&self, seconds: Arg) -> Result<u32, String> {
        let value = seconds.opt().map(Arg::number).transpose()?.unwrap_or(0.0);
        Ok(if self.skipping() {
            0
        } else {
            round(value * f64::from(TICKS_PER_SECOND)) as u32
        })
    }

    fn cameras(&self) -> impl Iterator<Item = &canopy_content::map::MapCamera> {
        self.script.mission.cameras.iter().flatten()
    }

    /// Where the view looks now: the current pose's pan, else its saved camera's target,
    /// else where its preset's first actor stands (or its region).
    fn looked_at(&self) -> Option<Milli> {
        let pose = &self.draft.cinema.shot.as_ref()?.to;
        if let Some(preset) = &pose.preset {
            let actor = preset
                .actors
                .first()
                .and_then(|p| entity_by_placement(self.state, p))
                .map(|e| e.position);
            return actor.or(preset.region.map(|(centre, _)| centre));
        }
        pose.target.or_else(|| {
            let id = pose.camera.as_deref()?;
            let camera = self.cameras().find(|c| c.id == id)?;
            Some(milli(camera.x, camera.y))
        })
    }

    fn shoot(&mut self, to: Pose, ticks: u32) -> Reply {
        let from = self
            .draft
            .cinema
            .shot
            .as_ref()
            .map(|s| s.to.clone())
            .unwrap_or_default();
        self.draft.cinema.shot = Some(Shot {
            from,
            to,
            start: self.state.tick,
            ticks,
        });
        none()
    }
}

pub fn play(api: &mut Api, a: &Args) -> Reply {
    let name = a.get(0).text()?.to_string();
    let skippable = a
        .get(1)
        .field("skippable")
        .opt()
        .map(Arg::flag)
        .transpose()?
        .unwrap_or(true);
    if api.draft.cinema.scene.is_some() {
        return Err("A scene is already playing".into());
    }
    api.draft.cinema.scene = Some(ScenePlay {
        name,
        done: 0,
        since: api.state.tick,
        skippable,
        skipping: false,
        moves: Vec::new(),
    });
    none()
}

pub fn get_playing(api: &mut Api, _: &Args) -> Reply {
    one(api
        .draft
        .cinema
        .scene
        .as_ref()
        .map_or(Scalar::Nil, |s| Scalar::String(s.name.clone())))
}

pub fn set_cinematic(api: &mut Api, a: &Args) -> Reply {
    api.draft.cinema.on = a.get(0).flag()?;
    none()
}

pub fn wait(api: &mut Api, a: &Args) -> Reply {
    let ticks = round(a.get(0).number()? * f64::from(TICKS_PER_SECOND)) as u32;
    let since = api.draft.cinema.scene.as_ref().map_or(0, |s| s.since);
    one(Scalar::Boolean(
        api.state.tick.saturating_sub(since) >= ticks,
    ))
}

/// Over once the unit has no order, or when its walk cannot go on: a crowd held still in
/// its way or a base built round it ends the wait once it has had time enough (twice the
/// straight walk at the unit's speed, and three seconds), so a scene never hangs.
pub fn wait_arrived(api: &mut Api, a: &Args) -> Reply {
    let name = a.get(0).unit()?;
    let named = api.named(name)?;
    // An order given this run reaches the unit only when the run ends.
    let ordered = api.effects.iter().any(|e| {
        matches!(e, MissionEffect::Move { placement, .. }
            | MissionEffect::Follow { placement, .. }
            | MissionEffect::Attack { placement, .. } if placement == name)
    });
    if ordered {
        return one(Scalar::Boolean(false));
    }
    let speed = named
        .definition
        .behaviors
        .movement
        .as_ref()
        .map_or(0.0, |m| m.speed);
    let play = api.draft.cinema.scene.as_ref();
    let since = play.map_or(0, |s| s.since);
    let walk = play
        .and_then(|s| s.moves.iter().find(|m| m.placement == name))
        .filter(|_| speed > 0.0)
        .map_or(0.0, |m| {
            let dx = f64::from(m.destination.x - m.from.x) / 1000.0;
            let dy = f64::from(m.destination.y - m.from.y) / 1000.0;
            (dx * dx + dy * dy).sqrt() / speed * f64::from(2 * TICKS_PER_SECOND)
        });
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let patience = STUCK_TICKS.saturating_add(walk.min(f64::from(u32::MAX)) as u32);
    let over = api.state.tick.saturating_sub(since) >= patience
        || api
            .entity(name)?
            .filter(|e| e.unit.is_some() && alive(e))
            .is_none_or(|e| !api.systems.has_order(e));
    one(Scalar::Boolean(over))
}

pub fn wait_facing(api: &mut Api, a: &Args) -> Reply {
    let over = match a.get(0).opt() {
        None => api.draft.facing.is_empty(),
        Some(unit) => {
            let name = unit.unit()?;
            api.named(name)?;
            !api.draft.facing.iter().any(|f| f.placement == name)
        }
    };
    one(Scalar::Boolean(over))
}

pub fn wait_line(api: &mut Api, _: &Args) -> Reply {
    one(Scalar::Boolean(!api.dialogue_busy()))
}

/// A scripted camera scene at a point: player commands are refused while it is set.
pub fn begin(api: &mut Api, a: &Args) -> Reply {
    api.draft.scene = Some(Scene {
        position: milli(a.get(0).number()?, a.get(1).number()?),
        camera: None,
    });
    none()
}

/// A scripted camera scene on a unit, the view looking at it.
pub fn follow(api: &mut Api, a: &Args) -> Reply {
    let name = a.get(0).unit()?;
    let named = api.named(name)?;
    if named.definition.kind != DefKind::Unit {
        return Err("Only a unit is followed".into());
    }
    let position = match named.entity {
        Some(entity) => {
            let (x, y) = cell(entity);
            milli(x, y)
        }
        None => milli(named.position.0, named.position.1),
    };
    api.draft.scene = Some(Scene {
        position,
        camera: Some(Camera {
            entity: name.to_string(),
        }),
    });
    none()
}

pub fn end(api: &mut Api, _: &Args) -> Reply {
    api.draft.scene = None;
    none()
}

pub fn camera_to(api: &mut Api, a: &Args) -> Reply {
    let id = a.get(0).text()?;
    if !api.cameras().any(|c| c.id == id) {
        return Err(format!("Unknown camera: {id}"));
    }
    let pose = Pose {
        camera: Some(id.to_string()),
        ..Pose::default()
    };
    let ticks = api.blend(a.get(1))?;
    api.shoot(pose, ticks)
}

/// A preset on its subjects: one unit for a single shot, two for an over-the-shoulder or
/// a two shot, a unit or a region for a wide one.
pub fn camera_shot(api: &mut Api, a: &Args) -> Reply {
    let kind = PresetKind::parse(&a.get(0).text()?.to_lowercase())
        .ok_or("kind must be Enum.Shot (Single, Over, Two, Wide)")?;
    let subjects: Vec<Arg> = a.get(1).items()?.collect();
    let unit = |subject: Arg| -> Result<String, String> {
        let name = subject
            .unit()
            .map_err(|_| "This shot frames units, not regions".to_string())?;
        if api.named(name)?.definition.kind != DefKind::Unit {
            return Err(format!("A shot frames units: {name}"));
        }
        Ok(name.to_string())
    };
    let count = match kind {
        PresetKind::Over | PresetKind::Two => 2,
        PresetKind::Single | PresetKind::Wide => 1,
    };
    if subjects.len() != count {
        return Err(format!(
            "A {} shot frames {count} subject{}",
            a.get(0).text()?,
            if count == 1 { "" } else { "s" }
        ));
    }
    let (actors, region) = match kind {
        PresetKind::Single => (vec![unit(subjects[0])?], None),
        PresetKind::Over | PresetKind::Two => {
            let pair = vec![unit(subjects[0])?, unit(subjects[1])?];
            if pair[0] == pair[1] {
                return Err("A shot of two frames two units".into());
            }
            (pair, None)
        }
        PresetKind::Wide => match subjects[0].region() {
            Ok(id) => {
                let r = api
                    .script
                    .region(id)
                    .ok_or_else(|| format!("Unknown region: {id}"))?;
                let radius = round(r.radius * f64::from(Milli::CELL)).max(0) as u32;
                (
                    Vec::new(),
                    Some((milli(f64::from(r.x), f64::from(r.y)), radius)),
                )
            }
            Err(_) => (vec![unit(subjects[0])?], None),
        },
    };
    let options = a.get(2);
    let thousandths = |name: &str| -> Result<Option<i32>, String> {
        let value = options.field(name).opt().map(Arg::number).transpose()?;
        Ok(value.map(|v| round(v * 1000.0)))
    };
    let side = match options.field("side").opt().map(Arg::text).transpose()? {
        None => None,
        Some("Left") => Some(Side::Left),
        Some(_) => Some(Side::Right),
    };
    let preset = Preset {
        kind,
        actors,
        region,
        side,
        distance: thousandths("distance")?.map(|v| v as u32),
        height: thousandths("height")?,
        fov: thousandths("fov")?.map(|v| v as u32),
        roll: thousandths("roll")?,
    };
    let ticks = api.blend(options.field("seconds"))?;
    api.shoot(
        Pose {
            preset: Some(preset),
            ..Pose::default()
        },
        ticks,
    )
}

/// The saved camera in the shot looks at another point.
pub fn camera_pan(api: &mut Api, a: &Args) -> Reply {
    let target = milli(a.get(0).number()?, a.get(1).number()?);
    let ticks = api.blend(a.get(2))?;
    let camera = api
        .draft
        .cinema
        .shot
        .as_ref()
        .and_then(|s| s.to.camera.clone())
        .ok_or("Pans a saved camera: cut to one with Camera.To first")?;
    api.shoot(
        Pose {
            camera: Some(camera),
            target: Some(target),
            preset: None,
        },
        ticks,
    )
}

/// Back to the game's camera, looking where the shot looked unless given a point.
pub fn camera_reset(api: &mut Api, a: &Args) -> Reply {
    let ticks = api.blend(a.get(0))?;
    let target = match (a.get(1).opt(), a.get(2).opt()) {
        (None, None) => api.looked_at(),
        (Some(x), Some(y)) => Some(milli(x.number()?, y.number()?)),
        _ => return Err("x and y go together".into()),
    };
    if api.draft.cinema.shot.is_none() && target.is_none() {
        return none();
    }
    api.shoot(
        Pose {
            target,
            ..Pose::default()
        },
        ticks,
    )
}

pub fn camera_fade_out(api: &mut Api, a: &Args) -> Reply {
    fade(api, a, OPAQUE)
}

pub fn camera_fade_in(api: &mut Api, a: &Args) -> Reply {
    fade(api, a, 0)
}

/// A fade from where the last one stands, in its colour unless given one.
fn fade(api: &mut Api, a: &Args, to: u16) -> Reply {
    let tick = api.state.tick;
    let ticks = api.blend(a.get(0))?;
    let current = api.draft.cinema.fade.as_ref();
    let color = match a.get(1).opt() {
        None => current.map_or([0; 3], |f| f.color),
        Some(name) => {
            cinema::color(name.text()?).ok_or("Fade colour must be black, white or #rrggbb")?
        }
    };
    let from = current.map_or(0, |f| f.at(tick));
    api.draft.cinema.fade = Some(Fade {
        from,
        to,
        color,
        start: tick,
        ticks,
    });
    none()
}

/// An effect at a point under a key (a new one of the key replaces it): for its seconds,
/// else for its own length (a looping one until stopped). A burst a skip passes over is
/// not seen.
pub fn effect_play(api: &mut Api, a: &Args) -> Reply {
    let tick = api.state.tick;
    let key = a.get(0).text()?.to_string();
    let id = a.get(1).text()?;
    let effect = api
        .catalog
        .content
        .effects
        .iter()
        .find(|e| e.id.as_str() == id)
        .ok_or_else(|| format!("Unknown effect: {id}"))?;
    let position = milli(a.get(2).number()?, a.get(3).number()?);
    let until = match a.get(4).opt() {
        None if !effect.looping && api.skipping() => return none(),
        None if effect.looping => None,
        None => Some(tick + effect.duration_ticks + EFFECT_TAIL),
        Some(seconds) => Some(tick + round(seconds.number()? * f64::from(TICKS_PER_SECOND)) as u32),
    };
    let list = &mut api.draft.cinema.effects;
    list.retain(|e| e.key != key);
    list.push(PointEffect {
        key,
        effect: effect.id.to_string(),
        position,
        start: tick,
        until,
    });
    let extra = list.len().saturating_sub(MAX_POINT_EFFECTS);
    list.drain(..extra);
    none()
}

/// A point light under a key: one already shining ramps on from where it stands.
pub fn effect_light(api: &mut Api, a: &Args) -> Reply {
    let tick = api.state.tick;
    let key = a.get(0).text()?.to_string();
    let position = milli(a.get(1).number()?, a.get(2).number()?);
    let color = cinema::color(a.get(3).text()?).ok_or("Light colour must be white or #rrggbb")?;
    let thousandths = |value: f64| (value * 1000.0).round() as u32;
    let to = thousandths(a.get(4).number()?);
    let radius = thousandths(a.get(5).number()?);
    let options = a.get(6);
    let ticks = api.blend(options.field("seconds"))?;
    let height = options
        .field("height")
        .opt()
        .map(Arg::number)
        .transpose()?
        .map_or(2000, thousandths);
    let list = &mut api.draft.cinema.lights;
    let from = list.iter().find(|l| l.key == key).map_or(0, |l| l.at(tick));
    list.retain(|l| l.key != key);
    list.push(PointLight {
        key,
        position,
        height,
        color,
        radius,
        from,
        to,
        start: tick,
        ticks,
    });
    let extra = list.len().saturating_sub(MAX_POINT_LIGHTS);
    list.drain(..extra);
    none()
}

pub fn effect_stop(api: &mut Api, a: &Args) -> Reply {
    let key = a.get(0).text()?;
    api.draft.cinema.effects.retain(|e| e.key != key);
    api.draft.cinema.lights.retain(|l| l.key != key);
    none()
}
