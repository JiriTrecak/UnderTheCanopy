//! Things a map places: definition instances and neutral camps.

use crate::id::Id;
use serde::{Deserialize, Serialize};
use serde_with::skip_serializing_none;
use std::collections::BTreeMap;

/// The most players a match has: `player.1` … `player.32` (D218). Maps, lobbies, scripts
/// and the simulation all take this one limit.
pub const MAX_PLAYERS: u8 = 32;

/// `"none"` or `"player.1"` … `"player.32"` ([`MAX_PLAYERS`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Owner {
    Nobody,
    /// Zero-based player slot.
    Player(u8),
}

impl Owner {
    /// The zero-based player slot, if a player owns it.
    pub fn slot(&self) -> Option<u8> {
        match self {
            Self::Player(slot) => Some(*slot),
            Self::Nobody => None,
        }
    }
}

impl Serialize for Owner {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Nobody => serializer.serialize_str("none"),
            Self::Player(slot) => serializer.serialize_str(&format!("player.{}", slot + 1)),
        }
    }
}

impl<'de> Deserialize<'de> for Owner {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        match text.as_str() {
            "none" => Ok(Self::Nobody),
            _ => text
                .strip_prefix("player.")
                .and_then(|n| n.parse::<u8>().ok())
                .filter(|n| (1..=MAX_PLAYERS).contains(n) && text == format!("player.{n}"))
                .map(|n| Self::Player(n - 1))
                .ok_or_else(|| serde::de::Error::custom(format!("invalid owner {text:?}"))),
        }
    }
}

/// A navigation-cell address. Placements of static foundations may sit on half cells.
#[skip_serializing_none]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Point {
    pub x: f64,
    pub y: f64,
    pub surface: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum MapKnowledge {
    Public,
    Hidden,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum Activation {
    /// Created only when a scenario script activates it.
    Script,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum InitialConstruction {
    Complete,
}

#[skip_serializing_none]
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct InitialState {
    pub health: Option<u32>,
    pub experience: Option<u32>,
    pub construction: Option<InitialConstruction>,
    pub amount: Option<u32>,
    /// Goods a building starts with; the items a breakable drops.
    pub inventory: Option<BTreeMap<Id, u32>>,
    pub quantity: Option<u32>,
    /// A breakable's loot pool, rolled when the match starts (its definition's otherwise).
    pub loot_pool: Option<Id>,
    /// A shop's wares in place of its definition's.
    pub wares: Option<Vec<crate::game::Ware>>,
}

#[skip_serializing_none]
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Appearance {
    pub asset: Option<Id>,
    pub scale: Option<f64>,
}

#[skip_serializing_none]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Placement {
    pub activation: Option<Activation>,
    pub id: String,
    pub map_knowledge: Option<MapKnowledge>,
    pub definition: Id,
    pub position: Point,
    #[serde(default)]
    pub rotation: f64,
    pub owner: Owner,
    pub initial_state: Option<InitialState>,
    pub appearance: Option<Appearance>,
    /// The map editor's Lock (D175): a click there passes over it. Nothing else reads it.
    pub locked: Option<bool>,
    /// A building its owner's team cannot lose (D198): on a map that marks any, a team is
    /// out once every vital building of its players has fallen (a Heart, a throne), and a
    /// player without buildings is not out while its team has one standing.
    pub vital: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum Aggression {
    Players,
    Passive,
}

/// A neutral camp: placed members that guard a home point and drop loot.
#[skip_serializing_none]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Camp {
    pub id: String,
    pub map_knowledge: Option<MapKnowledge>,
    /// Placement ids.
    pub members: Vec<String>,
    pub home: Point,
    pub aggro_range: u32,
    pub leash: u32,
    pub aggression: Aggression,
    pub loot_pool: Option<Id>,
    pub fixed_drops: Option<Vec<Id>>,
    pub legendary: Option<bool>,
}

impl schemars::JsonSchema for Owner {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "Owner".into()
    }

    fn json_schema(generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
        let _ = &generator;
        schemars::json_schema!({
            "type": "string",
            "pattern": "^(none|player\\.([1-9]|[12][0-9]|3[0-2]))$"
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn owners_round_trip() {
        for (text, owner) in [
            ("none", Owner::Nobody),
            ("player.1", Owner::Player(0)),
            ("player.8", Owner::Player(7)),
            ("player.32", Owner::Player(31)),
        ] {
            let parsed: Owner = serde_json::from_value(text.into()).unwrap();
            assert_eq!(parsed, owner);
            assert_eq!(serde_json::to_value(owner).unwrap(), text);
        }
        for text in ["player.0", "player.33", "player.100", "player.01", "nobody"] {
            assert!(
                serde_json::from_value::<Owner>(text.into()).is_err(),
                "{text}"
            );
        }
    }
}
