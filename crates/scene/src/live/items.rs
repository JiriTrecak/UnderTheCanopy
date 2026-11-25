//! Items lying on the ground: picked by their model as drawn, and playing their `always`
//! effects while they lie in sight (D90: the glint of dropped loot).

use super::{
    Actor,
    presenter::{Frame, Shown, Stage},
};
use crate::{
    effects::EffectDirector,
    state_effects::{Doing, Mount, StateCues, item_in_state},
};
use canopy_sim::entity::EntityId;
use std::collections::BTreeMap;

/// An item on the ground and the effects it plays.
#[derive(Debug, Clone)]
struct Track {
    cues: StateCues,
    seen: u32,
}

/// The items in view that play effects.
#[derive(Default)]
pub(super) struct Items {
    tracks: BTreeMap<EntityId, Track>,
}

impl Items {
    pub fn reset(&mut self) {
        self.tracks.clear();
    }

    /// Presents item `s` this tick.
    pub fn present(
        &mut self,
        stage: &mut Stage<'_>,
        frame: &mut Frame<'_>,
        s: &Shown<'_>,
        actor: &mut Actor,
    ) {
        // Picked by the model as drawn, on a lake bed too: the bounds' height and half
        // their widest side.
        let info = &s.info;
        let w = (info.rest_max[0] - info.rest_min[0]).max(info.rest_max[2] - info.rest_min[2]);
        let h = info.rest_max[1] - info.rest_min[1];
        actor.body = Some([(w * 0.5 * s.scale).max(0.15), (h * s.scale).max(0.15)]);
        let Some(effects) = s.asset.effects.as_deref() else {
            return;
        };
        let (id, tick) = (s.e.id(), frame.tick);
        let track = self.tracks.entry(id).or_insert_with(|| Track {
            cues: StateCues::default(),
            seen: tick,
        });
        track.seen = tick;
        track.cues.update(
            stage.effects,
            effects,
            id.0,
            tick,
            &Doing {
                shown: !s.e.remembered,
                in_state: &item_in_state,
                events: &[],
            },
            &Mount::of(info, s.asset.sockets.as_deref(), (0, 0.0), actor),
            &mut frame.moves,
        );
    }

    /// Items picked up or out of the view stop glinting.
    pub fn leave(&mut self, effects: &mut EffectDirector, tick: u32) {
        let lifted: Vec<EntityId> = self
            .tracks
            .iter()
            .filter(|(_, t)| t.seen != tick)
            .map(|(&id, _)| id)
            .collect();
        for id in lifted {
            let mut track = self.tracks.remove(&id).expect("listed");
            track.cues.stop(effects);
        }
    }
}
