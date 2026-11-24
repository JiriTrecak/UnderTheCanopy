//! What rises over the world for the viewer: goods arriving in their own stock ("+N"
//! where they arrived), a deny's jeer, a map script's floating text, and the effects and
//! lights a mission holds at points.

use super::{
    Body, POP_TICKS, Pop,
    corpses::Corpses,
    presenter::{Shared, Stage},
};
use crate::effects::{Play, ScriptedLight};
use crate::world_ui::linear;
use canopy_sim::{entity::EntityId, view::View};
use glam::Vec3;
use std::collections::BTreeMap;

/// A delivery's text colour for an item that declares none (`#rrggbb`).
const POP_INK: u32 = 0xf2dfb1;
/// The colour of a deny's jeer (sRGB).
const DENY_INK: u32 = 0xff786e;

/// The floating texts still rising and the mission's point effects.
#[derive(Default)]
pub(super) struct Overhead {
    /// Texts still rising (`Presentation::pops`).
    pops: Vec<Pop>,
    /// The newest map script text cue shown (`FloatingText.Show`).
    script_text: Option<u32>,
    /// Effects a mission plays at points (`Effect.Play`), by key: the play's start tick
    /// and its cues.
    point_effects: BTreeMap<String, (u32, Vec<u32>)>,
}

impl Overhead {
    /// Forgets the texts rising and the point effects playing; the script texts shown
    /// stay shown.
    pub fn reset(&mut self) {
        self.pops.clear();
        self.point_effects.clear();
    }

    pub fn pops(&self) -> &[Pop] {
        &self.pops
    }

    /// Starts the effects a mission plays at points and stops those it ended
    /// (`Effect.Play`). A play keeps its start tick, so one seen late (a loaded save)
    /// shows where it would be by now.
    pub fn point_effects(&mut self, stage: &mut Stage<'_>, view: &View) {
        let wanted: BTreeMap<&str, &canopy_sim::mission::cinema::PointEffect> = view
            .mission
            .iter()
            .flat_map(|m| m.cinema.effects.iter())
            .map(|e| (e.key.as_str(), e))
            .collect();
        let effects = &mut *stage.effects;
        self.point_effects.retain(|key, (start, cues)| {
            let keep = wanted.get(key.as_str()).is_some_and(|e| e.start == *start);
            if !keep {
                effects.stop(cues);
            }
            keep
        });
        for (key, e) in wanted {
            if self.point_effects.contains_key(key) {
                continue;
            }
            let Some(effect) = stage.effects.find(&e.effect) else {
                continue;
            };
            let at = stage.shared.floors.ground(e.position);
            let cues = stage.effects.play(Play {
                effect,
                tick: f64::from(e.start),
                seed: e.start ^ (e.position.x as u32).wrapping_mul(0x9e37_79b9),
                at,
                from: None,
                radius: None,
            });
            self.point_effects.insert(key.to_string(), (e.start, cues));
        }
    }

    /// Goods that reached a player's own stock this tick rise as "+N" where they arrived
    /// (above the worker who carried them in, or above the building whose income they
    /// are), in the item's colour; a unit denied (D221) where the viewer saw it fall
    /// jeers over its body. Only a player's own, and only what they see: an observer is
    /// shown none.
    pub fn deliveries(
        &mut self,
        shared: &Shared,
        view: &View,
        bodies: &[Body],
        corpses: &Corpses,
        tick: u32,
    ) {
        self.pops
            .retain(|p| p.tick <= tick && tick < p.tick + POP_TICKS);
        let Some(owner) = view.owner else {
            return;
        };
        let body = |id: EntityId| {
            bodies
                .iter()
                .find(|b| b.id == id.0 && !b.remembered && b.hp.is_none_or(|hp| hp > 0))
        };
        for d in view.deliveries.iter().filter(|d| d.owner == owner) {
            // A bounty rises where its payer fell.
            let at = d
                .carrier
                .and_then(body)
                .or_else(|| body(d.store))
                .map(|b| b.position + Vec3::Y * (b.height + 0.2))
                .or_else(|| {
                    corpses
                        .get(d.store)
                        .map(|c| c.actor.position + Vec3::Y * 0.75)
                });
            let Some(position) = at else {
                continue;
            };
            let color = shared
                .item_colors
                .get(d.item.as_str())
                .copied()
                .unwrap_or_else(|| linear(POP_INK));
            self.pops.push(Pop {
                position,
                text: format!("+{}", d.amount),
                color,
                tick,
                size: 1.0,
            });
        }
        for d in &view.denies {
            let Some(corpse) = corpses.get(d.unit) else {
                continue;
            };
            self.pops.push(Pop {
                position: corpse.actor.position + Vec3::Y * 1.1,
                text: shared.content.text.text("play.denied").to_string(),
                color: linear(DENY_INK),
                tick,
                size: 0.7,
            });
        }
    }

    /// Text the map script raised over points for this viewer (`FloatingText.Show`), each
    /// once; the first view passes over what rose more than two seconds before.
    pub fn script_texts(&mut self, shared: &Shared, view: &View, tick: u32) {
        use canopy_sim::mission::cinema::CueKind;
        let Some(m) = &view.mission else {
            return;
        };
        let seen = self.script_text.unwrap_or_else(|| {
            m.cinema
                .cues
                .iter()
                .filter(|c| c.start + 80 < view.tick)
                .map(|c| c.id)
                .max()
                .unwrap_or(0)
        });
        let mut newest = seen;
        for cue in m.cinema.cues.iter().filter(|c| c.id > seen) {
            newest = newest.max(cue.id);
            let CueKind::Text { at, text, color } = &cue.kind else {
                continue;
            };
            self.pops.push(Pop {
                position: shared.floors.ground(*at) + Vec3::Y * 1.5,
                text: shared.content.text.say(text),
                color: color.map(canopy_colour::srgb8_to_linear),
                tick,
                size: 1.0,
            });
        }
        self.script_text = Some(newest);
    }
}

/// The lights a mission holds at points (`Effect.Light`).
pub(super) fn point_lights(shared: &Shared, view: &View) -> Vec<ScriptedLight> {
    view.mission
        .iter()
        .flat_map(|m| m.cinema.lights.iter())
        .map(|l| ScriptedLight {
            position: shared.floors.ground(l.position) + Vec3::Y * (l.height as f32 / 1000.0),
            color: l.color.map(canopy_colour::srgb8_to_linear),
            range: l.radius as f32 / 1000.0,
            from: l.from as f32 / 1000.0,
            to: l.to as f32 / 1000.0,
            start: f64::from(l.start),
            ticks: f64::from(l.ticks),
        })
        .collect()
}
