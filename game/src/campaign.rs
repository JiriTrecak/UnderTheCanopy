//! Playing a campaign (docs/campaign.md "Playing a campaign", "What carries over"): the
//! player's progress through each campaign in the user folder, what a mission starts
//! with, and where the campaign goes when a step ends. The screens are
//! `screens/campaign.rs`; the flow between them is `screens/flow.rs`.
//!
//! A campaign plays straight through: Continue runs the next step, and finishing it (a
//! story read, a card shown, a mission won) saves the progress and runs the one after.
//! Replaying a finished step changes nothing and returns to the campaign screen.

use crate::{files::write_atomic, paths::Paths};
use anyhow::Result;
use canopy_content::campaign::Campaign;
pub use canopy_sim::campaign::Progress;

/// Where the game keeps a campaign's [`Progress`]: the user folder.
pub trait Stored: Sized {
    /// The progress of campaign `id`; a fresh one when there is none (or it cannot be
    /// read).
    fn load(paths: &Paths, id: &str) -> Self;
    fn save(&self, paths: &Paths, id: &str) -> Result<()>;
}

impl Stored for Progress {
    fn load(paths: &Paths, id: &str) -> Self {
        std::fs::read(paths.campaign_progress(id))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    fn save(&self, paths: &Paths, id: &str) -> Result<()> {
        write_atomic(
            &paths.campaign_progress(id),
            &serde_json::to_vec_pretty(self)?,
        )
    }
}

/// Where a campaign goes when the step at `index` ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum After {
    /// Runs the step at this index.
    Step(usize),
    /// Back to the campaign screen.
    Screen,
}

/// What follows step `index`: the next step when playing straight through (and there is
/// one), else the campaign screen.
pub fn after(campaign: &Campaign, index: usize, straight: bool) -> After {
    if straight && index + 1 < campaign.steps.len() {
        After::Step(index + 1)
    } else {
        After::Screen
    }
}

/// The step being played: which campaign, which step, and whether it is the next one
/// (straight through) or a replay.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Playing {
    pub campaign: String,
    pub step: usize,
    pub straight: bool,
    /// Its mission plays with the map's autoplay plan (Play with AI).
    pub autoplay: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use canopy_content::Content;
    use canopy_sim::{campaign::CarriedHero, mission::state::Variable};
    use serde_json::json;
    use std::collections::BTreeMap;

    fn campaign() -> Campaign {
        serde_json::from_value(json!({
            "race": "red",
            "steps": [
                {"kind": "chapter", "id": "one", "title": "One"},
                {"kind": "mission", "id": "first", "map": "a", "title": "First", "heroLevelCap": 2},
                {"kind": "story", "id": "tale", "title": "Tale", "pages": [{"text": "x"}]},
                {"kind": "mission", "id": "second", "map": "b", "title": "Second"}
            ]
        }))
        .unwrap()
    }

    fn hero(definition: &str, experience: u32) -> CarriedHero {
        CarriedHero {
            definition: canopy_content::Id::new(definition).unwrap(),
            experience,
            learned: BTreeMap::new(),
            items: Vec::new(),
            bonuses: None,
        }
    }

    #[test]
    fn progress_round_trips_in_the_user_folder() {
        let user = crate::settings::temp_folder("campaign-progress");
        let paths = Paths {
            data: user.clone(),
            user: user.clone(),
            cache: user.clone(),
            replays: user.clone(),
        };
        assert_eq!(Progress::load(&paths, "c"), Progress::default());
        let c = campaign();
        let mut progress = Progress::default();
        progress.finish(&c, 0);
        let variables = [
            ("rescued".to_string(), Variable::Integer(3)),
            ("ally".to_string(), Variable::String("moths".into())),
            ("share".to_string(), Variable::Number(0.25)),
            ("burned".to_string(), Variable::Boolean(true)),
        ]
        .into_iter()
        .collect();
        progress.won(&c, 1, vec![hero("unit.red.queen", 80)], &variables);
        progress.save(&paths, "c").unwrap();
        assert!(paths.campaign_progress("c").is_file());
        let loaded = Progress::load(&paths, "c");
        assert_eq!(loaded, progress);
        assert_eq!(loaded.furthest.as_deref(), Some("tale"));
        let start = loaded.start(&c, &content(), 3);
        assert_eq!(start.variables, variables);
        assert_eq!(start.heroes, vec![hero("unit.red.queen", 80)]);
        assert_eq!(start.hero_level_cap, None);
        assert_eq!(loaded.start(&c, &content(), 1).hero_level_cap, Some(2));
    }

    /// Content without races: no tech to lock.
    fn content() -> Content {
        crate::sim::ai_fixture::content().as_ref().clone()
    }

    #[test]
    fn steps_advance_straight_through_and_replays_change_nothing() {
        let c = campaign();
        let mut progress = Progress::default();
        assert_eq!((progress.next(&c), progress.shown(&c)), (0, 1));
        progress.finish(&c, 0);
        assert_eq!((progress.next(&c), progress.shown(&c)), (1, 2));
        assert_eq!(after(&c, 0, true), After::Step(1));
        // The mission is won: its heroes carry on and the story is next.
        progress.won(&c, 1, vec![hero("unit.red.queen", 50)], &BTreeMap::new());
        assert_eq!(progress.next(&c), 2);
        // Replaying the first mission and winning it again moves nothing back.
        let before = progress.clone();
        progress.won(&c, 1, vec![hero("unit.red.queen", 10)], &BTreeMap::new());
        progress.finish(&c, 0);
        assert_eq!(progress, before);
        assert_eq!(after(&c, 1, false), After::Screen);
        progress.finish(&c, 2);
        progress.won(&c, 3, vec![hero("unit.red.queen", 120)], &BTreeMap::new());
        assert!(progress.complete);
        assert_eq!(progress.next(&c), 4);
        assert_eq!(progress.shown(&c), 4);
        assert_eq!(progress.heroes["unit.red.queen"].experience, 120);
        // The last step leads back to the campaign screen.
        assert_eq!(after(&c, 3, true), After::Screen);
    }
}
