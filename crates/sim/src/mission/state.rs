//! The saved part of a mission: script progress, presentation state and the pause clock.

use crate::entity::{EntityId, Milli};
use canopy_content::Id;
use serde::{Deserialize, Serialize};
use serde_with::skip_serializing_none;
use std::collections::BTreeMap;

/// Variables a script may hold at the end of a run.
pub const MAX_VARIABLES: usize = 128;
/// UTF-16 code units in a variable's string value.
pub const MAX_VARIABLE_TEXT: usize = 2000;
/// Units turning toward a scripted facing at once.
pub const MAX_FACING: usize = 32;

#[skip_serializing_none]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MissionState {
    /// `on_start` has run; later runs call `on_tick`.
    pub started: bool,
    /// Ticks the game stood still for cinematic dialogue. The lockstep clock is the game
    /// tick plus these.
    pub paused_ticks: u32,
    pub variables: BTreeMap<String, Variable>,
    /// Script-activated placements already spawned, in spawn order.
    pub spawned: Vec<String>,
    pub objective_states: BTreeMap<String, ObjectiveState>,
    /// The objective line the HUD shows.
    pub objective: String,
    pub dialogue: Option<Dialogue>,
    /// A scripted camera scene; player commands are refused while one is set.
    pub scene: Option<Scene>,
    /// Units turning toward scripted points, advanced every tick.
    pub facing: Vec<Facing>,
    pub next_dialogue: u32,
    /// Set once by the first failed run; the script never runs again.
    pub error: Option<String>,
    /// Cinematic mode, shots, fades, animations and the scene in play (`cinema.rs`).
    #[serde(default, skip_serializing_if = "super::cinema::Cinema::is_empty")]
    pub cinema: super::cinema::Cinema,
    /// How often the campaign player clicked each placed entity (`mission.clicks`).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub clicks: BTreeMap<String, u32>,
    /// `win` and `lose` calls the world has yet to settle (`victory::settle`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub verdicts: Vec<crate::victory::Verdict>,
    /// Players a script put out of a skirmish (`lose(p)`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub out: Vec<canopy_content::placement::Owner>,
    /// How many placements the script created (`create`, D198), named `created.<n>`.
    #[serde(default)]
    pub created: u32,
    /// Units walking a route of regions (`walk`, D198).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub routes: Vec<Route>,
    /// What happened since the last run, for the script's event functions (D198).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub events: Vec<MapEvent>,
}

/// Events a script hears of in its next run, at most [`MAX_EVENTS`] (D198).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum MapEvent {
    /// `on_death(unit, owner, definition, killer, x, y)`: the unit's script name
    /// (placement or `#<n>`), its owner, its definition, the killer's player (nil: none),
    /// where it fell in cells.
    Death {
        unit: String,
        owner: canopy_content::placement::Owner,
        definition: Id,
        killer: Option<canopy_content::placement::Owner>,
        x: f64,
        y: f64,
    },
    /// `on_sold(ware, buyer, shop, player)`: a shop sold to a player; the ware is the
    /// hire's name or the item's definition.
    Sold {
        ware: String,
        buyer: String,
        shop: String,
        player: canopy_content::placement::Owner,
    },
}

/// A unit's route: the points it attack-moves to in turn (`walk`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Route {
    pub unit: String,
    /// The unit's entity once found (a unit created in the same run is found later).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entity: Option<EntityId>,
    /// The tick the script set it.
    pub since: u32,
    pub points: Vec<Waypoint>,
}

/// A region's middle and how near counts as there.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Waypoint {
    pub at: Milli,
    pub radius: f64,
}

/// Events kept between runs; later ones are dropped.
pub const MAX_EVENTS: usize = 64;

impl Default for MissionState {
    fn default() -> Self {
        Self {
            started: false,
            paused_ticks: 0,
            variables: BTreeMap::new(),
            spawned: Vec::new(),
            objective_states: BTreeMap::new(),
            objective: String::new(),
            dialogue: None,
            scene: None,
            facing: Vec::new(),
            next_dialogue: 1,
            error: None,
            cinema: super::cinema::Cinema::default(),
            clicks: BTreeMap::new(),
            verdicts: Vec::new(),
            out: Vec::new(),
            created: 0,
            routes: Vec::new(),
            events: Vec::new(),
        }
    }
}

/// A script variable. Lua integers and floats stay distinct, as the script sees them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Variable {
    String(String),
    Integer(i64),
    /// Saved as its shortest exact decimal text, so restoring never changes a bit.
    Number(#[serde(with = "exact")] f64),
    Boolean(bool),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ObjectiveState {
    Active,
    Completed,
    Failed,
}

/// The line being spoken.
#[skip_serializing_none]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Dialogue {
    pub id: u32,
    /// The speaking unit, shown with the line.
    pub actor: Option<EntityId>,
    pub speaker: String,
    /// The definition whose icon is the portrait.
    pub portrait: Id,
    pub text: String,
    pub duration_ticks: u32,
    /// A cinematic line pauses the game until it ends.
    pub cinematic: bool,
    /// Paused ticks left of a cinematic line.
    pub remaining: u32,
    /// Game tick at which a line stops showing.
    pub until: u32,
}

/// A scripted camera scene.
#[skip_serializing_none]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Scene {
    pub position: Milli,
    pub camera: Option<Camera>,
}

/// A scene's shot on a unit: the view looks at it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Camera {
    /// Placement id of the subject unit.
    pub entity: String,
}

/// A unit turning toward a scripted point.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Facing {
    pub placement: String,
    pub target: Milli,
}

/// `f64` as the shortest decimal text that parses back to the same bits (JSON number
/// parsing is not guaranteed to round-trip every float).
mod exact {
    use serde::{Deserialize, Deserializer, Serializer, de::Error};

    pub fn serialize<S: Serializer>(value: &f64, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(value)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<f64, D::Error> {
        let text = String::deserialize(deserializer)?;
        text.parse::<f64>()
            .ok()
            .filter(|v| v.is_finite())
            .ok_or_else(|| D::Error::custom(format!("invalid number {text:?}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn floats_round_trip_bit_exactly() {
        for value in [
            0.1 + 0.2,
            1e-300,
            5e-324,
            1.7976931348623157e308,
            -0.0,
            1.0 / 3.0,
        ] {
            let text = serde_json::to_string(&Variable::Number(value)).unwrap();
            let Variable::Number(back) = serde_json::from_str(&text).unwrap() else {
                panic!("{text}");
            };
            assert_eq!(back.to_bits(), value.to_bits(), "{text}");
        }
    }
}
