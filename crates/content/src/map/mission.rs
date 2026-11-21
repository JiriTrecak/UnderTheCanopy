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
}
