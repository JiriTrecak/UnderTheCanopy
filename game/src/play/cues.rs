//! The map script's one-shot cues for this player (D204: camera looks, selections, sounds,
//! music, pings, texts), read once each: the view keeps the recent ones, and the match
//! acts on the ones it has not read yet. Pings stay on the minimap for their time instead
//! (`Play::minimap_pings`).

use canopy_sim::mission::{TICKS_PER_SECOND, cinema::Cue};

/// On the first view (a loaded save), cues sent longer ago than this are passed over.
const STALE_TICKS: u32 = 2 * TICKS_PER_SECOND;

/// Which cues have been read.
#[derive(Debug, Default)]
pub struct CueReader {
    /// The newest cue read; `None` before the first view.
    seen: Option<u32>,
}

impl CueReader {
    /// The cues of a view at `tick` not read before, oldest first.
    pub fn read<'a>(&mut self, cues: &'a [Cue], tick: u32) -> Vec<&'a Cue> {
        let seen = self.seen.unwrap_or_else(|| {
            cues.iter()
                .filter(|c| c.start + STALE_TICKS < tick)
                .map(|c| c.id)
                .max()
                .unwrap_or(0)
        });
        let new: Vec<&Cue> = cues.iter().filter(|c| c.id > seen).collect();
        self.seen = cues.iter().map(|c| c.id).max().max(Some(seen));
        new
    }
}
