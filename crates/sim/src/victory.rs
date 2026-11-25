//! Defeat and victory in skirmish (old `Game.isDefeated`, the colony cleanup at the end of
//! `Game.tick`, `colony.ts`). A colony without buildings, finished or not, is defeated and
//! its remaining units leave the match; the match ends when at most one team remains.
//! Missions decide their outcome by script; sandboxes never end.
//!
//! Maps may mark buildings **vital** (D198): a team that has some is out once all of them
//! have fallen, whatever else its players still hold, and its players stay in while one
//! stands, buildings or not. In a mission, player 1's team losing its vital buildings
//! loses the mission and the enemies losing theirs wins it. Scripts may end a match for a
//! player's team (`Match.Win(p)`, `Match.Lose(p)`: [`Verdict`]).

use crate::{
    catalog::Catalog,
    economy::{self, Ctx, Index},
    state::{FactKind, Outcome, State},
    teams::Teams,
};
use canopy_content::{game::Kind, placement::Owner};
use std::collections::BTreeSet;

/// How a map decides its outcome.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rules {
    /// Annihilation: colonies without buildings are defeated.
    Skirmish,
    /// The mission script wins or loses.
    Mission,
    /// Never ends.
    Sandbox,
}

/// The map's vital buildings (D198): their placement ids and the players owning them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Vital {
    pub placements: BTreeSet<String>,
    pub owners: BTreeSet<Owner>,
}

impl Vital {
    pub fn of(map: &canopy_content::map::UtcMap) -> Self {
        let mut vital = Self::default();
        for p in map.entities.iter().filter(|p| p.vital == Some(true)) {
            vital.placements.insert(p.id.clone());
            vital.owners.insert(p.owner);
        }
        vital
    }

    /// Whether `team` holds vital buildings on this map (it is judged by them).
    fn judges(&self, teams: &Teams, team: u8) -> bool {
        self.owners.iter().any(|&o| teams.team_of(o) == Some(team))
    }

    /// Whether a vital building of `team` still stands.
    fn standing(&self, state: &State, teams: &Teams, team: u8) -> bool {
        state.entities.iter().any(|e| {
            e.alive()
                && teams.team_of(e.owner) == Some(team)
                && e.placement
                    .as_deref()
                    .is_some_and(|p| self.placements.contains(p))
        })
    }
}

/// What a script decided for a player's team (`Match.Win(p)`, `Match.Lose(p)`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Verdict {
    pub owner: Owner,
    pub won: bool,
}

/// Whether `owner` is on the side that won: the outcome names one player of that side, and
/// its allies won with it (D198). Every report of a decided match asks this.
pub fn won(outcome: &Outcome, teams: &Teams, owner: Owner) -> bool {
    outcome
        .winner
        .is_some_and(|w| owner == w || teams.relation(owner, w) == crate::teams::Relation::Ally)
}

/// Whether `owner` still has a building (old `hasColonyBuildings`).
pub fn has_buildings(state: &State, catalog: &Catalog, index: &Index, owner: Owner) -> bool {
    index.buildings.iter().any(|&id| {
        state.entities.get(id).is_some_and(|e| {
            e.owner == owner && e.alive() && catalog.kind(e.definition) == Kind::Building
        })
    })
}

/// Whether `owner` is out of the match (old `isDefeated`).
pub fn defeated(
    rules: Rules,
    state: &State,
    catalog: &Catalog,
    index: &Index,
    (vital, teams): (&Vital, &Teams),
    owner: Owner,
) -> bool {
    match rules {
        Rules::Sandbox => false,
        Rules::Mission => state
            .outcome
            .as_ref()
            .is_some_and(|o| o.defeated.contains(&owner)),
        Rules::Skirmish => {
            state
                .outcome
                .as_ref()
                .is_some_and(|o| o.defeated.contains(&owner))
                || !standing(state, catalog, index, vital, teams, owner)
        }
    }
}

/// Whether `owner` is still in a skirmish: not put out by a script, and its team's vital
/// buildings standing (on a map whose vital buildings judge its team), else a building of
/// its own.
fn standing(
    state: &State,
    catalog: &Catalog,
    index: &Index,
    vital: &Vital,
    teams: &Teams,
    owner: Owner,
) -> bool {
    if state
        .mission
        .as_ref()
        .is_some_and(|m| m.out.contains(&owner))
    {
        return false;
    }
    match teams.team_of(owner) {
        Some(team) if vital.judges(teams, team) => vital.standing(state, teams, team),
        _ => has_buildings(state, catalog, index, owner),
    }
}

/// The scripts' verdicts since the last step, settled (D198). Under a mission's rules the
/// first decides the match: a win for its player, a loss with its player defeated (as
/// a campaign's `Match.Win(P1)` and `Match.Lose(P1)` do). Under a skirmish's, a
/// win ends the match for the player's team and a loss puts the team's players out.
/// Returns whether anything changed.
pub fn settle(state: &mut State, rules: Rules, teams: &Teams) -> bool {
    let Some(verdicts) = state
        .mission
        .as_mut()
        .map(|m| std::mem::take(&mut m.verdicts))
        .filter(|v| !v.is_empty())
    else {
        return false;
    };
    for v in verdicts {
        if state.outcome.is_some() {
            break;
        }
        let team = teams.team_of(v.owner);
        let team_of = |o: &Owner| team.is_some() && teams.team_of(*o) == team;
        match (rules, v.won) {
            (Rules::Sandbox, _) => {}
            (Rules::Mission, true) => {
                state.outcome = Some(Outcome {
                    winner: Some(v.owner),
                    defeated: Vec::new(),
                });
            }
            (Rules::Mission, false) => {
                state.outcome = Some(Outcome {
                    winner: None,
                    defeated: vec![v.owner],
                });
            }
            (Rules::Skirmish, true) => {
                state.outcome = Some(Outcome {
                    winner: Some(v.owner),
                    defeated: teams
                        .owners()
                        .iter()
                        .filter(|o| !team_of(o))
                        .copied()
                        .collect(),
                });
            }
            (Rules::Skirmish, false) => {
                let out: Vec<Owner> = teams
                    .owners()
                    .iter()
                    .filter(|o| team_of(o))
                    .copied()
                    .collect();
                if let Some(m) = state.mission.as_mut() {
                    for o in out {
                        if !m.out.contains(&o) {
                            m.out.push(o);
                        }
                    }
                }
            }
        }
    }
    true
}

/// A mission's vital buildings (D198): player 1's team has lost when every one of its
/// vital buildings has fallen, and has won when every enemy team judged by vital
/// buildings has lost all of its own. Returns whether the match was decided.
pub fn mission_vital(state: &mut State, vital: &Vital, teams: &Teams) -> bool {
    if state.outcome.is_some() || vital.placements.is_empty() {
        return false;
    }
    let player = Owner::Player(0);
    let Some(own) = teams.team_of(player) else {
        return false;
    };
    if vital.judges(teams, own) && !vital.standing(state, teams, own) {
        state.outcome = Some(Outcome {
            winner: None,
            defeated: vec![player],
        });
        return true;
    }
    let enemies: Vec<u8> = teams
        .teams()
        .iter()
        .copied()
        .filter(|&t| t != own && vital.judges(teams, t))
        .collect();
    if !enemies.is_empty() && enemies.iter().all(|&t| !vital.standing(state, teams, t)) {
        state.outcome = Some(Outcome {
            winner: Some(player),
            defeated: Vec::new(),
        });
        return true;
    }
    false
}

/// Step 11 (skirmish): defeated colonies are cleared away and the match ends when at most
/// one team is left. Returns whether anything changed (sight needs another pass).
///
/// A player who left a networked match (`State::away`) is defeated too unless a human
/// ally still plays on (`present`: the human players not away), who then commands the
/// colony (D107).
pub fn advance(ctx: &mut Ctx, teams: &Teams, vital: &Vital, present: &BTreeSet<u8>) -> bool {
    if ctx.state.outcome.is_some() {
        return false;
    }
    let owners = teams.owners().to_vec();
    let standing = |o: Owner| standing(ctx.state, ctx.catalog, ctx.index, vital, teams, o);
    let deserted = |o: Owner| {
        let Owner::Player(p) = o else {
            return false;
        };
        ctx.state.away.contains(&p)
            && !present.iter().any(|&h| {
                let ally = Owner::Player(h);
                h != p && teams.relation(o, ally) == crate::teams::Relation::Ally && standing(ally)
            })
    };
    let defeated: Vec<Owner> = owners
        .iter()
        .copied()
        .filter(|&o| !standing(o) || deserted(o))
        .collect();
    if defeated.is_empty() {
        return false;
    }
    let mut changed = false;
    for &owner in &defeated {
        let abandoned: Vec<_> = ctx
            .state
            .entities
            .iter()
            .filter(|e| e.owner == owner)
            .map(|e| e.id)
            .collect();
        if !abandoned.is_empty() {
            economy::stock::record(
                ctx.state,
                owner,
                FactKind::Death,
                "message.colony-defeated",
                None,
            );
            changed = true;
        }
        for id in abandoned {
            if ctx.state.entities.get(id).is_some() {
                economy::work::remove(ctx, id, false);
            }
        }
    }
    let remaining: Vec<Owner> = owners
        .iter()
        .copied()
        .filter(|o| !defeated.contains(o))
        .collect();
    let left: BTreeSet<u8> = remaining.iter().filter_map(|&o| teams.team_of(o)).collect();
    if left.len() <= 1 {
        ctx.state.outcome = Some(Outcome {
            winner: remaining.first().copied(),
            defeated,
        });
        changed = true;
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::setup::{MatchSetup, Slot, SlotKind};

    #[test]
    fn the_winners_allies_win_with_it() {
        let slots = [Some(1), Some(1), Some(2)]
            .into_iter()
            .enumerate()
            .map(|(player, team)| Slot {
                difficulty: Default::default(),
                player: player as u8,
                kind: SlotKind::Human,
                name: None,
                team,
                hero: None,
                race: None,
            })
            .collect();
        let teams = Teams::new(&MatchSetup {
            seed: 1,
            slots,
            ..Default::default()
        });
        let outcome = Outcome {
            winner: Some(Owner::Player(0)),
            defeated: Vec::new(),
        };
        let won: Vec<bool> = (0..3)
            .map(|p| won(&outcome, &teams, Owner::Player(p)))
            .collect();
        assert_eq!(won, [true, true, false]);
    }
}
