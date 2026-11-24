//! A mission map's `mission` section: objectives, regions and the script.

use serde::{Deserialize, Serialize};
use serde_with::skip_serializing_none;

/// A named circle scripts refer to.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Region {
    pub id: String,
    /// Navigation cell, 0 to 2047.
    pub x: u32,
    pub y: u32,
    /// Above 0, at most 64.
    pub radius: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Objective {
    pub id: String,
    pub title: String,
    pub description: String,
    #[serde(default)]
    pub optional: bool,
}

/// A choice the map offers before the match (D204), such as a game mode: the host picks
/// it in the lobby (the first choice by default) and the script reads it with
/// `Match.GetOption(id)`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MapOption {
    /// `A–Z a–z 0–9 . _ -`, at most 64 characters (the match server's rule).
    pub id: String,
    /// A text key of the map's text library.
    pub name: String,
    /// At least one; the first is the default.
    pub choices: Vec<OptionChoice>,
}

/// A stat of the map's own (D206), shown for a selected unit beside its damage and armour;
/// the script sets each unit's value with `Unit.SetStat(unit, id, value, bonus)`.
#[skip_serializing_none]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MapStat {
    /// As an option's id.
    pub id: String,
    /// A text key of the map's text library.
    pub name: String,
    /// An image asset; the name's first letters without one.
    pub icon: Option<crate::Id>,
    /// A text key: the tooltip's body.
    pub description: Option<String>,
}

/// Stats a map declares.
pub const MAX_STATS: usize = 8;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OptionChoice {
    /// As an option's id.
    pub id: String,
    /// A text key of the map's text library.
    pub name: String,
}

impl MapOption {
    /// The choice `chosen` names when it is one of this option's, else the default.
    pub fn resolve<'a>(&'a self, chosen: Option<&str>) -> &'a str {
        self.choices
            .iter()
            .find(|c| Some(c.id.as_str()) == chosen)
            .or(self.choices.first())
            .map_or("", |c| c.id.as_str())
    }
}

/// Most options a map offers, and choices an option has.
pub const MAX_OPTIONS: usize = 32;
pub const MAX_CHOICES: usize = 16;

/// Whether `id` may name an option or a choice (the match server's rule).
pub fn option_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

/// How a map with a `mission` section ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum Victory {
    /// The script's `win` and `lose` decide (a campaign mission).
    Script,
    /// As a skirmish: a player is out when its vital buildings or, on maps that mark none,
    /// its last building fall, and the match ends when one team is left.
    Skirmish,
}

/// Who plays a map's computer seats: the lobby's seats a computer takes.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum Computers {
    /// The engine's skirmish AI.
    #[default]
    Skirmish,
    /// The map's script: it orders the seats' units itself, and the engine's AI leaves them
    /// alone (Defense of the Forest's hero bots are its Lua).
    Script,
}

/// A mission: objectives, regions and the Lua scenario script. Its campaign, its place
/// in it, its presentation, the player's race and the hero level cap are the campaign's
/// (`campaign.json`, docs/campaign.md); a mission map plays on its own too.
#[skip_serializing_none]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Mission {
    /// How the match ends (D198): `script` (the script's `win` and `lose` alone, the
    /// default: a campaign mission) or `skirmish` (players are out as in a skirmish, by
    /// their vital buildings or their last building, and the script may end it too).
    pub victory: Option<Victory>,
    pub objectives: Option<Vec<Objective>>,
    /// Lua 5.4 source in the map script API (docs/scripting.md): handlers registered with
    /// `Event.On`, and scenes; empty: the map has players or regions but no script (D198).
    #[serde(default)]
    pub script: String,
    pub regions: Vec<Region>,
    /// The computer players and the campaign AI that plays them (`players`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub players: Vec<super::players::MissionPlayer>,
    /// Saved cameras scenes cut and blend to (`camera.rs`).
    pub cameras: Option<Vec<super::MapCamera>>,
    /// The autoplay plan (`autoplay.lua` beside `mission.lua`, docs/campaign.md
    /// "Autoplay"): Lua that steers player 1 to victory with a player's commands. Not part
    /// of the map's identity: it changes no match, only who plays it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub autoplay: Option<String>,
    /// The map's own interface (D202): layout documents in the game's layout format
    /// (`ui/<name>.json`, docs/ui.md) by name, as their JSON text. The script shows them
    /// and sets their nodes (`UI`); the game builds them beside its own screens.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub interface: std::collections::BTreeMap<String, String>,
    /// Choices the map offers before the match (D204).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<MapOption>,
    /// Stats of the map's own, shown for selected units (D206).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stats: Vec<MapStat>,
    /// Who plays the lobby's computer seats (`skirmish` when absent).
    pub computers: Option<Computers>,
}
