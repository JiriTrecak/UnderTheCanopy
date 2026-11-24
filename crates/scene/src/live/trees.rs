//! Trees and scenery objects in the static scene: a tree stays there while it stands;
//! once struck it leaves it and plays its hit, fall and decay clips at 1× from the
//! felling ticks, then disappears. Doodads a map script hides (D204) leave it too.

use super::{
    Actor, HiddenStatics, Part, cells, key,
    presenter::{Frame, Stage},
    yaw,
};
use crate::animation::{Poses, TICK_SECONDS, felling_states};
use canopy_sim::{World, entity::EntityId, vision::Sighting};
use glam::{Quat, Vec3};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

/// The static scene's trees and doodads as the live scene hides them, and the trees
/// being felled.
pub(super) struct Trees {
    /// The static instance index of each tree entity.
    tree_slots: BTreeMap<EntityId, usize>,
    /// The static instance index of each scenery object (D204).
    doodad_slots: BTreeMap<String, usize>,
    /// The doodads hidden as of the last view.
    doodads_hidden: Vec<String>,
    hidden: HiddenStatics,
    felling: BTreeMap<EntityId, Sighting>,
    chunks: Option<Arc<[Arc<[Sighting]>]>>,
    /// The world jumped (a replay seek): the next presentation rebuilds the hidden trees
    /// from the world instead of from the change since the last one.
    jumped: bool,
}

impl Trees {
    /// The trees and doodads of a static scene of `statics` instances.
    pub fn new(
        tree_slots: BTreeMap<EntityId, usize>,
        doodad_slots: BTreeMap<String, usize>,
        statics: usize,
    ) -> Self {
        Self {
            tree_slots,
            doodad_slots,
            doodads_hidden: Vec::new(),
            hidden: HiddenStatics {
                revision: 0,
                bits: Arc::new(vec![0; statics.div_ceil(64)]),
            },
            felling: BTreeMap::new(),
            chunks: None,
            jumped: false,
        }
    }

    /// The world jumped to another moment: what was felled is worked out afresh.
    pub fn reset(&mut self) {
        self.felling.clear();
        self.chunks = None;
        self.jumped = true;
    }

    pub fn hidden(&self) -> &HiddenStatics {
        &self.hidden
    }

    /// After a jump the trees felled since the start are hidden afresh: those gone from
    /// the world, then (in [`Trees::present`]) whatever the view lists as struck or empty.
    pub fn rehide(&mut self, world: &World) {
        if !std::mem::take(&mut self.jumped) {
            return;
        }
        let mut bits = vec![0u64; self.hidden.bits.len()];
        for (&id, &slot) in &self.tree_slots {
            if world.state().entities.get(id).is_none()
                && let Some(word) = bits.get_mut(slot / 64)
            {
                *word |= 1 << (slot % 64);
            }
        }
        self.hidden = HiddenStatics {
            revision: self.hidden.revision + 1,
            bits: Arc::new(bits),
        };
    }

    /// Hides struck trees and hidden doodads from the static scene and plays the
    /// felling of the struck trees.
    pub fn present(&mut self, stage: &mut Stage<'_>, frame: &mut Frame<'_>) {
        self.hide(frame);
        let tick = frame.tick;
        let shared = stage.shared;
        let mut done = Vec::new();
        for (id, s) in &self.felling {
            let d = frame.catalog.get(s.definition);
            let (Some(felling), Some(state)) = (
                &d.felling,
                s.resource.as_ref().and_then(|r| r.felling.as_ref()),
            ) else {
                continue;
            };
            let (asset_id, scale) = shared
                .appearance
                .get(id)
                .map(|(a, s)| (a.clone().unwrap_or_else(|| d.model.to_string()), *s))
                .unwrap_or_else(|| (d.model.to_string(), 1.0));
            let Some(file) = shared
                .content
                .render_of(d, &asset_id)
                .and_then(|a| a.harvest_animation.clone())
            else {
                continue;
            };
            let (clip_name, elapsed) = match state.fall_tick {
                None => (
                    felling_states::HIT,
                    tick.saturating_sub(state.last_hit_tick.unwrap_or(tick)),
                ),
                Some(fall) => {
                    let elapsed = tick.saturating_sub(fall);
                    if elapsed >= felling.fall_ticks + felling.decay_ticks {
                        done.push(*id);
                        continue;
                    }
                    if elapsed >= felling.fall_ticks {
                        (felling_states::DECAY, elapsed - felling.fall_ticks)
                    } else {
                        (felling_states::FALL, elapsed)
                    }
                }
            };
            let model = stage.models.index(shared.pack.as_deref(), &file);
            let info = stage.models.get(model);
            let Some(clip) = info.clip(clip_name) else {
                continue;
            };
            let time = (elapsed as f32 * TICK_SECONDS).min(info.duration(clip));
            let rotation = match state.fall_tick {
                None => yaw(s.rotation),
                Some(_) => (state.direction.x as f32).atan2(state.direction.y as f32),
            };
            let (x, z) = cells(s.position);
            let terrain = shared.floors.terrain();
            let mut actor = Actor::new(
                key(Part::Tree, 0, id.0),
                model,
                Vec3::new(
                    x as f32,
                    (terrain.field().sample(x, z) + shared.floors.surface().lift(x, z)) as f32,
                    z as f32,
                ),
                Quat::from_rotation_y(rotation),
                Vec3::splat(scale as f32),
            );
            actor.poses = Poses::single(clip, time);
            frame.actors.push(actor);
            frame.counts.felling += 1;
        }
        for id in done {
            self.felling.remove(&id);
        }
    }

    /// The static instances to hide this tick: struck or empty trees from the view's
    /// changed chunks, and the doodads a script hid or showed.
    fn hide(&mut self, frame: &Frame<'_>) {
        let view = frame.view;
        let chunks = view.scenery.chunks.clone();
        let changed: Vec<usize> = match &self.chunks {
            Some(old) if old.len() == chunks.len() => (0..chunks.len())
                .filter(|&i| !Arc::ptr_eq(&old[i], &chunks[i]))
                .collect(),
            _ => (0..chunks.len()).collect(),
        };
        let mut bits = None::<Vec<u64>>;
        let set = |bits: &mut Option<Vec<u64>>, slot: usize, hidden: bool, base: &Arc<Vec<u64>>| {
            let (word, bit) = (slot / 64, 1u64 << (slot % 64));
            let current = bits.as_ref().map_or(base[word], |b| b[word]);
            if (current & bit != 0) != hidden {
                let b = bits.get_or_insert_with(|| base.to_vec());
                if hidden {
                    b[word] |= bit;
                } else {
                    b[word] &= !bit;
                }
            }
        };
        let base = self.hidden.bits.clone();
        // Doodads the script hid or showed (D204).
        let hidden_now: &[String] = view
            .mission
            .as_ref()
            .map_or(&[], |m| m.hidden_doodads.as_slice());
        if hidden_now != self.doodads_hidden.as_slice() {
            let hiding: BTreeSet<&str> = hidden_now.iter().map(String::as_str).collect();
            for id in self.doodads_hidden.iter().chain(hidden_now) {
                if let Some(&slot) = self.doodad_slots.get(id) {
                    set(&mut bits, slot, hiding.contains(id.as_str()), &base);
                }
            }
            self.doodads_hidden = hidden_now.to_vec();
        }
        for &i in &changed {
            if let Some(old) = &self.chunks
                && let Some(old_chunk) = old.get(i)
            {
                // Trees that left the listing are gone.
                for s in old_chunk.iter() {
                    if !chunks[i].iter().any(|n| n.id == s.id) {
                        if let Some(&slot) = self.tree_slots.get(&s.id) {
                            set(&mut bits, slot, true, &base);
                        }
                        self.felling.remove(&s.id);
                    }
                }
            }
            for s in chunks[i].iter() {
                let Some(resource) = &s.resource else {
                    continue;
                };
                let struck = resource
                    .felling
                    .as_ref()
                    .is_some_and(|f| f.last_hit_tick.is_some());
                let standing = resource.amount > 0 && !struck;
                if let Some(&slot) = self.tree_slots.get(&s.id) {
                    set(&mut bits, slot, !standing, &base);
                }
                if struck {
                    self.felling.insert(s.id, s.clone());
                } else {
                    self.felling.remove(&s.id);
                }
            }
        }
        if let Some(bits) = bits {
            self.hidden = HiddenStatics {
                revision: self.hidden.revision + 1,
                bits: Arc::new(bits),
            };
        }
        self.chunks = Some(chunks);
    }
}
