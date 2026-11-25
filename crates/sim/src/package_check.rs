//! The map check of `canopy check` (docs/scripting.md "Checking"): everything the game would
//! refuse or a player would hit in a map, found without playing it. A map loaded with the
//! content it plays on ([`canopy_content::sources::Sources::target`]) must:
//!
//! - follow the content's rules ([`canopy_content::map::validate`]);
//! - start a match: its placements stand and its script compiles;
//! - give every start room, dry and gentle ground, and open ground between the starts
//!   ([`crate::mapcheck`]; only warnings in a map with a script, whose bases may be its
//!   computer players' to keep and whose ways the mission check judges);
//! - pass the mission check when it has a script ([`crate::mission::check`]: stranded
//!   units, routes, the scenes' dry run);
//! - name only text keys its text library holds: in its objectives
//!   ([`canopy_content::map::unknown_text`]), and in its script and layouts (the mission
//!   check).
//!
//! The shipped maps' and campaigns' tests run this too. Nothing here reads files.

use crate::{
    MatchSetup, Slot, SlotKind, World, mapcheck,
    mission::check::{self, Report},
};
use canopy_content::{Content, map::UtcMap};
use std::sync::Arc;

/// What the check found in one map.
#[derive(Debug, Default)]
pub struct Checked {
    /// What the game would refuse or a player would hit: one sentence each.
    pub problems: Vec<String>,
    /// What may be meant (a secret only small units reach).
    pub warnings: Vec<String>,
    /// The mission check's report, for a map with a script.
    pub mission: Option<Report>,
}

/// Checks `map` (named `name`) against the `content` it plays on.
pub fn map(content: &Arc<Content>, map: &UtcMap, name: &str) -> Checked {
    let _span = tracing::info_span!("package check", map = name).entered();
    let mut checked = Checked {
        problems: canopy_content::map::validate(map, content)
            .iter()
            .map(|e| format!("{}: {}", e.location, e.message))
            .collect(),
        ..Default::default()
    };
    match World::new(content.clone(), map, seated(map)) {
        Ok(world) => {
            for result in [
                mapcheck::playable(map, world.catalog(), world.terrain()),
                mapcheck::connected(map, world.terrain()),
            ] {
                if let Err(problem) = result {
                    if map.mission.is_some() {
                        checked.warnings.push(problem);
                    } else {
                        checked.problems.push(problem);
                    }
                }
            }
        }
        Err(error) => checked.problems.push(error.0),
    }
    checked.problems.extend(
        canopy_content::map::unknown_text(map, &content.text)
            .into_iter()
            .map(|e| e.message),
    );
    if map.mission.as_ref().is_some_and(|m| !m.script.is_empty()) {
        let report = check::check(content, map, name);
        checked.problems.extend(report.findings.iter().cloned());
        checked.warnings.extend(report.warnings.iter().cloned());
        checked.mission = Some(report);
    }
    checked
}

/// A human in every start (computer players' navigation, built when a match loads, is not
/// what this checks, and on large maps it is most of the time), and player 1 in a mission
/// without a start of its own, as its campaign seats it.
fn seated(map: &UtcMap) -> MatchSetup {
    let mut players: Vec<u8> = map
        .player_starts
        .iter()
        .map(|s| s.player.saturating_sub(1))
        .collect();
    if map.mission.is_some() && !players.contains(&0) {
        players.insert(0, 0);
    }
    MatchSetup {
        seed: 1,
        slots: players
            .into_iter()
            .map(|player| Slot {
                difficulty: Default::default(),
                player,
                kind: SlotKind::Human,
                name: None,
                team: None,
                hero: None,
                race: None,
            })
            .collect(),
        ..Default::default()
    }
}
