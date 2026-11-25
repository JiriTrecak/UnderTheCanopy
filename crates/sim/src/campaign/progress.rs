//! A player's progress through a campaign (docs/campaign.md "Playing a campaign", "What
//! carries over"): the steps done, the heroes and variables won missions carry on, and what
//! the next mission starts with. The game keeps it in the user folder; `autoplay
//! --campaign` carries it from mission to mission the same way.

use super::{CampaignStart, CarriedHero};
use crate::{mission::state::Variable, setup::Difficulty};
use canopy_content::{
    Content,
    campaign::{Campaign, Step},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

/// The player's progress through one campaign, as the game keeps it in the user folder
/// (`campaigns/<id>.json`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Progress {
    /// The furthest step reached, by id: the next one to play (the last one once the
    /// campaign is complete). `None` before the first.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub furthest: Option<String>,
    /// Every step is done.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub complete: bool,
    /// The step played just before the player reached the early access line (D110): when
    /// an update moves the line on, play resumes after it, not at the line's new place.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub before_line: Option<String>,
    /// The heroes won missions carried on, by definition.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub heroes: BTreeMap<String, CarriedHero>,
    /// The campaign variables mission scripts set: numbers, text and booleans.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub variables: BTreeMap<String, Value>,
    /// The level the missions play at, chosen on the campaign screen; it can change
    /// between any two missions.
    #[serde(skip_serializing_if = "Difficulty::is_normal")]
    pub difficulty: Difficulty,
}

impl Progress {
    /// Whether anything was played yet.
    pub fn started(&self) -> bool {
        self.furthest.is_some() || self.complete
    }

    /// The index of the next step to play; the number of steps once complete.
    pub fn next(&self, campaign: &Campaign) -> usize {
        if self.complete {
            return campaign.steps.len();
        }
        let at = self
            .furthest
            .as_deref()
            .and_then(|id| campaign.position(id))
            .unwrap_or(0);
        // Waiting at the line, which has moved on since: what came in between is next.
        if matches!(campaign.steps.get(at), Some(Step::EarlyAccess(_)))
            && let Some(before) = self
                .before_line
                .as_deref()
                .and_then(|id| campaign.position(id))
            && before + 1 < at
        {
            return before + 1;
        }
        at
    }

    /// How many steps the campaign screen shows: those done and the next one.
    pub fn shown(&self, campaign: &Campaign) -> usize {
        (self.next(campaign) + 1).min(campaign.steps.len())
    }

    /// Step `index` is done: the one after it is reached. A step before the next one
    /// (replayed) changes nothing.
    pub fn finish(&mut self, campaign: &Campaign, index: usize) {
        if self.complete || index < self.next(campaign) {
            return;
        }
        match campaign.steps.get(index + 1) {
            Some(step) => {
                self.before_line = matches!(step, Step::EarlyAccess(_))
                    .then(|| campaign.steps[index].id().to_string());
                self.furthest = Some(step.id().to_string());
            }
            // The line is the last step: the campaign waits there for more.
            None if matches!(campaign.steps.get(index), Some(Step::EarlyAccess(_))) => {}
            None => {
                self.complete = true;
                self.furthest = campaign.steps.last().map(|s| s.id().to_string());
            }
        }
    }

    /// The mission at `index` was won with these heroes and campaign variables: they carry
    /// on and the step is done. A replayed mission changes nothing.
    pub fn won(
        &mut self,
        campaign: &Campaign,
        index: usize,
        heroes: Vec<CarriedHero>,
        variables: &BTreeMap<String, Variable>,
    ) {
        if self.complete || index < self.next(campaign) {
            return;
        }
        for hero in heroes {
            self.heroes.insert(hero.definition.to_string(), hero);
        }
        self.variables = variables
            .iter()
            .filter_map(|(name, value)| Some((name.clone(), to_json(value)?)))
            .collect();
        self.finish(campaign, index);
    }

    /// What the mission at step `index` starts with: the campaign's tech up to it, the
    /// carried heroes, its hero level cap, the campaign variables and the difficulty.
    pub fn start(&self, campaign: &Campaign, content: &Content, index: usize) -> CampaignStart {
        let mission = campaign.steps.get(index).and_then(Step::mission);
        CampaignStart {
            difficulty: self.difficulty,
            player: 0,
            locked: campaign.locked(content, index),
            heroes: self.heroes.values().cloned().collect(),
            hero_level_cap: mission.and_then(|m| m.hero_level_cap),
            variables: self
                .variables
                .iter()
                .filter_map(|(name, value)| Some((name.clone(), from_json(value)?)))
                .collect(),
        }
    }
}

/// A campaign variable as the progress file keeps it.
fn to_json(value: &Variable) -> Option<Value> {
    Some(match value {
        Variable::String(s) => Value::String(s.clone()),
        Variable::Integer(i) => Value::from(*i),
        Variable::Number(n) => serde_json::Number::from_f64(*n).map(Value::Number)?,
        Variable::Boolean(b) => Value::Bool(*b),
    })
}

fn from_json(value: &Value) -> Option<Variable> {
    match value {
        Value::String(s) => Some(Variable::String(s.clone())),
        Value::Bool(b) => Some(Variable::Boolean(*b)),
        Value::Number(n) => n
            .as_i64()
            .map(Variable::Integer)
            .or_else(|| n.as_f64().map(Variable::Number)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// D110: a release ends at the early access line; the player waits there, and an
    /// update that moves the line on resumes after what they last played.
    #[test]
    fn the_campaign_waits_at_the_early_access_line() {
        let shipped: Campaign = serde_json::from_value(json!({
            "race": "red",
            "steps": [
                {"kind": "mission", "id": "first", "map": "a", "title": "First"},
                {"kind": "earlyAccess", "id": "line"}
            ]
        }))
        .unwrap();
        let mut progress = Progress::default();
        progress.finish(&shipped, 0);
        assert_eq!(progress.next(&shipped), 1, "the line is next");
        progress.finish(&shipped, 1);
        assert!(
            !progress.complete,
            "the end card does not complete the campaign"
        );
        assert_eq!(progress.next(&shipped), 1);
        let updated: Campaign = serde_json::from_value(json!({
            "race": "red",
            "steps": [
                {"kind": "mission", "id": "first", "map": "a", "title": "First"},
                {"kind": "story", "id": "tale", "title": "Tale", "pages": [{"text": "x"}]},
                {"kind": "mission", "id": "second", "map": "b", "title": "Second"},
                {"kind": "earlyAccess", "id": "line"}
            ]
        }))
        .unwrap();
        assert_eq!(progress.next(&updated), 1, "the new story is next");
        progress.finish(&updated, 1);
        progress.finish(&updated, 2);
        assert_eq!(progress.next(&updated), 3, "and then the line again");
    }
}
