//! The saved part of a mission: script progress, presentation state and the pause clock.

use super::{Audience, spec::Event};
use crate::entity::{EntityId, Milli};
use canopy_content::Id;
use serde::{Deserialize, Serialize};
use serde_with::skip_serializing_none;
use std::collections::BTreeMap;

/// Campaign variables a campaign holds at most (`Campaign.Set`).
pub const MAX_VARIABLES: usize = 128;
/// UTF-16 code units in a variable's string value.
pub const MAX_VARIABLE_TEXT: usize = 2000;
/// Units turning toward a scripted facing at once.
pub const MAX_FACING: usize = 32;

#[skip_serializing_none]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MissionState {
    /// The first run is done: `MatchStart` was heard.
    pub started: bool,
    /// Ticks the game stood still for cinematic dialogue. The lockstep clock is the game
    /// tick plus these.
    pub paused_ticks: u32,
    /// What the script keeps between runs (`Store`, D202): typed values by key.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub store: BTreeMap<String, super::sandbox::Scalar>,
    /// Running timers (`Timer.After`, `Timer.Every`), in creation order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub timers: Vec<TimerState>,
    /// Timers created so far (each timer's creation number orders same-tick ones).
    #[serde(default)]
    pub timers_made: u32,
    /// Units inside each region at the last run, by region (for `UnitEnteredRegion` and
    /// `UnitLeftRegion`).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub inside: BTreeMap<String, Vec<String>>,
    /// The events the script's handlers listened for at its last run: the world notes
    /// only these.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub listening: Vec<String>,
    /// Players the script heard were defeated (`PlayerDefeated`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub defeated: Vec<canopy_content::placement::Owner>,
    /// The map's interface as the script set it (`UI`).
    #[serde(default, skip_serializing_if = "super::ui::MapUi::is_empty")]
    pub ui: super::ui::MapUi,
    /// What the map keeps for each player across matches (`PersistentStore`, D203), by
    /// zero-based player: loaded before the first tick, written back by the game.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub persistent: BTreeMap<u8, PlayerStore>,
    /// The map's options as this match plays them (`Match.GetOption`, D204): the lobby's
    /// choice, else the default, for every option the map declares.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub options: BTreeMap<String, String>,
    /// The script heard that the match was decided (`MatchEnded`): it never runs again.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ended: bool,
    /// Script-activated placements already spawned, in spawn order.
    pub spawned: Vec<String>,
    pub objective_states: BTreeMap<String, ObjectiveState>,
    /// The audiences of the objectives shown to some players only (`Objective.Begin`).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub objective_audiences: BTreeMap<String, Audience>,
    /// The objective lines the screens show, newest last: for a player, the newest that
    /// reaches them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub objective_lines: Vec<ObjectiveLine>,
    /// The lines showing, newest last: each player sees the newest that reaches them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dialogue: Vec<Dialogue>,
    /// Units turning toward scripted points, advanced every tick.
    pub facing: Vec<Facing>,
    pub next_dialogue: u32,
    /// Set once by the first failed run; the script never runs again.
    pub error: Option<String>,
    /// Cinematic mode, shots, fades, animations and the scene in play (`cinema.rs`).
    #[serde(default, skip_serializing_if = "super::cinema::Cinema::is_empty")]
    pub cinema: super::cinema::Cinema,
    /// Units asleep (`Unit.SetAsleep`), by script name, until an order wakes them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub asleep: Vec<String>,
    /// `win` and `lose` calls the world has yet to settle (`victory::settle`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub verdicts: Vec<crate::victory::Verdict>,
    /// Players a script put out of a skirmish (`Match.Lose(player)`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub out: Vec<canopy_content::placement::Owner>,
    /// How many placements the script created (`Unit.Create`, `Item.Create`, D198), named `created.<n>`.
    #[serde(default)]
    pub created: u32,
    /// Units walking a route of regions (`Unit.IssueRoute`, D198).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub routes: Vec<Route>,
    /// What happened since the last run, for the script's handlers (D198).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub events: Vec<MapEvent>,
}

/// Events a script hears of in its next run, at most [`MAX_EVENTS`] (D198).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum MapEvent {
    /// `UnitDied {unit, definition, owner, hero, killer, x, y}`: the unit's script name
    /// (placement or `#<n>`), its owner, its definition, the killer's player (nil: none),
    /// where it fell in cells.
    Death {
        unit: String,
        owner: canopy_content::placement::Owner,
        definition: Id,
        killer: Option<canopy_content::placement::Owner>,
        /// The unit whose blow it was, by its script name.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        killer_unit: Option<String>,
        x: f64,
        y: f64,
    },
    /// `ItemSold {ware, buyer, shop, player}`: a shop sold to a player; the ware is the
    /// hire's name or the item's definition.
    Sold {
        ware: String,
        buyer: String,
        shop: String,
        player: canopy_content::placement::Owner,
    },
    /// A unit the script or the map made appeared (`UnitCreated`).
    Created {
        unit: String,
        owner: canopy_content::placement::Owner,
        definition: Id,
    },
    /// An objective started, was completed or failed (`ObjectiveChanged`).
    Objective { id: String, state: ObjectiveState },
    /// A hero reached a level (`HeroLeveled`).
    Leveled {
        unit: String,
        owner: canopy_content::placement::Owner,
        level: u32,
    },
    /// A hero picked up an item from the ground (`ItemPickedUp`), a power-up too.
    PickedUp {
        unit: String,
        owner: canopy_content::placement::Owner,
        item: Id,
    },
    /// A player is out of the match (`PlayerDefeated`).
    Defeated {
        player: canopy_content::placement::Owner,
    },
    /// A player pressed a node of the map's interface (`UIAction`).
    Interface {
        player: canopy_content::placement::Owner,
        node: String,
        action: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        index: Option<u32>,
    },
    /// A unit or building took damage (`UnitDamaged`).
    Damaged {
        unit: String,
        owner: canopy_content::placement::Owner,
        definition: Id,
        amount: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        source: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        source_owner: Option<canopy_content::placement::Owner>,
        /// A weapon blow, not a spell, proc or burn.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        attack: bool,
    },
    /// A unit released an ability (`AbilityCast`).
    Cast {
        unit: String,
        owner: canopy_content::placement::Owner,
        ability: Id,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        target: Option<String>,
        x: f64,
        y: f64,
        /// The item whose use it was (D207).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        item: Option<Id>,
    },
    /// A player's research finished (`ResearchCompleted`).
    Researched {
        player: canopy_content::placement::Owner,
        research: Id,
        building: String,
    },
    /// A building trained a unit (`UnitTrained`).
    Trained {
        unit: String,
        owner: canopy_content::placement::Owner,
        definition: Id,
        building: String,
    },
    /// A building's construction finished (`ConstructionFinished`).
    Constructed {
        unit: String,
        owner: canopy_content::placement::Owner,
        definition: Id,
    },
    /// A player typed a chat line (`ChatMessage`).
    Said {
        player: canopy_content::placement::Owner,
        text: String,
    },
    /// The match was decided (`MatchEnded`): the winners, the winner's allies with it.
    Ended {
        winners: Vec<canopy_content::placement::Owner>,
    },
    /// A script's own event (`Event.Raise`, `Custom`).
    Raised {
        name: String,
        data: super::sandbox::Scalar,
    },
    /// A player clicked a unit to select it (`UnitClicked`).
    Clicked {
        unit: String,
        player: canopy_content::placement::Owner,
    },
}

/// A running timer: fires `Timer` with its name and data when due, again every `every`
/// ticks when it repeats.
impl MapEvent {
    /// The event scripts hear it as.
    pub fn kind(&self) -> Event {
        match self {
            MapEvent::Death { .. } => Event::UnitDied,
            MapEvent::Sold { .. } => Event::ItemSold,
            MapEvent::Created { .. } => Event::UnitCreated,
            MapEvent::Objective { .. } => Event::ObjectiveChanged,
            MapEvent::Leveled { .. } => Event::HeroLeveled,
            MapEvent::PickedUp { .. } => Event::ItemPickedUp,
            MapEvent::Defeated { .. } => Event::PlayerDefeated,
            MapEvent::Interface { .. } => Event::UIAction,
            MapEvent::Damaged { .. } => Event::UnitDamaged,
            MapEvent::Cast { .. } => Event::AbilityCast,
            MapEvent::Researched { .. } => Event::ResearchCompleted,
            MapEvent::Trained { .. } => Event::UnitTrained,
            MapEvent::Constructed { .. } => Event::ConstructionFinished,
            MapEvent::Said { .. } => Event::ChatMessage,
            MapEvent::Ended { .. } => Event::MatchEnded,
            MapEvent::Raised { .. } => Event::Custom,
            MapEvent::Clicked { .. } => Event::UnitClicked,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimerState {
    pub name: String,
    pub due: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub every: Option<u32>,
    pub data: super::sandbox::Scalar,
    pub made: u32,
}

/// Timers a script may run at once.
pub const MAX_TIMERS: usize = 64;
/// Keys the script's store may hold.
pub const MAX_STORE: usize = 256;
/// Keys a player's persistent store may hold.
pub const MAX_PERSISTENT: usize = 256;

/// One player's persistent store (D203).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerStore {
    /// The game loaded it from the player's file and keeps what the match leaves in it;
    /// a store a script fills without it lasts only the match.
    #[serde(default)]
    pub loaded: bool,
    /// Plain values by key: numbers, text, booleans, lists and tables of them.
    #[serde(default)]
    pub entries: BTreeMap<String, super::sandbox::Scalar>,
}

/// A unit's route: the points it attack-moves to in turn (`Unit.IssueRoute`).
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
pub const MAX_EVENTS: usize = 256;

impl Default for MissionState {
    fn default() -> Self {
        Self {
            started: false,
            paused_ticks: 0,
            store: BTreeMap::new(),
            timers: Vec::new(),
            timers_made: 0,
            inside: BTreeMap::new(),
            listening: Vec::new(),
            defeated: Vec::new(),
            ui: super::ui::MapUi::default(),
            persistent: BTreeMap::new(),
            options: BTreeMap::new(),
            ended: false,
            spawned: Vec::new(),
            objective_states: BTreeMap::new(),
            objective_audiences: BTreeMap::new(),
            objective_lines: Vec::new(),
            dialogue: Vec::new(),
            facing: Vec::new(),
            next_dialogue: 1,
            error: None,
            cinema: super::cinema::Cinema::default(),
            asleep: Vec::new(),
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

/// The objective line an audience's screens show (`Objective.SetText`, a primary
/// objective's start).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ObjectiveLine {
    #[serde(default, skip_serializing_if = "Audience::is_everyone")]
    pub audience: Audience,
    pub text: String,
}

/// A line being spoken.
#[skip_serializing_none]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Dialogue {
    pub id: u32,
    /// Who sees it.
    #[serde(default, skip_serializing_if = "Audience::is_everyone")]
    pub audience: Audience,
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
