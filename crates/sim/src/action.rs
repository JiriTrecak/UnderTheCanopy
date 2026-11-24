//! Player commands: the multiplayer protocol's `Action`.
//!
//! The JSON shape and [`Action::problem`]'s limits match the match server's `actionSchema`
//! (`server/src/protocol.ts`), which validates every command; changing either is a
//! protocol change (docs/decisions.md D10). `crates/net/tests/wire/actions.json` holds the
//! cases both sides must agree on.

use canopy_content::Id;
use serde::{Deserialize, Serialize};
use serde_with::skip_serializing_none;

/// An entity id as it appears in commands.
pub type Actor = u32;

/// Most units one command may address.
pub const MAX_ACTORS: usize = 160;

/// A whole navigation cell, optionally on a walk surface (bridge deck).
#[skip_serializing_none]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CellPoint {
    pub x: u32,
    pub y: u32,
    pub surface: Option<String>,
}

/// A foundation position: whole or half cells.
#[skip_serializing_none]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FoundationPoint {
    pub x: HalfCells,
    pub y: HalfCells,
    pub surface: Option<String>,
}

/// A coordinate in half navigation cells, written as a JSON number (`10`, `10.5`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct HalfCells(pub u32);

impl Serialize for HalfCells {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        if self.0.is_multiple_of(2) {
            serializer.serialize_u32(self.0 / 2)
        } else {
            serializer.serialize_f64(f64::from(self.0) / 2.0)
        }
    }
}

impl<'de> Deserialize<'de> for HalfCells {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = f64::deserialize(deserializer)?;
        let halves = value * 2.0;
        if halves.fract() != 0.0 || !(0.0..=4094.0).contains(&halves) {
            return Err(serde::de::Error::custom(format!(
                "{value} is not a whole or half cell on the map"
            )));
        }
        Ok(Self(halves as u32))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlainPoint {
    pub x: u32,
    pub y: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum CastTarget {
    Unit { entity: Actor },
    Point { position: PlainPoint },
}

#[skip_serializing_none]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", deny_unknown_fields)]
pub enum Action {
    AbilityAutocast {
        actor: Actor,
        binding: String,
        enabled: bool,
    },
    CastAbility {
        actor: Actor,
        binding: String,
        target: CastTarget,
    },
    Garrison {
        actors: Vec<Actor>,
        target: Actor,
        append: Option<bool>,
    },
    Unload {
        actor: Actor,
    },
    Research {
        actor: Actor,
        research: Id,
    },
    CancelResearch {
        actor: Actor,
        research: Id,
    },
    Upgrade {
        actor: Actor,
    },
    CancelUpgrade {
        actor: Actor,
    },
    Revive {
        actor: Actor,
        hero: Actor,
    },
    CancelRevival {
        actor: Actor,
        hero: Actor,
    },
    LearnAbility {
        actor: Actor,
        ability: String,
    },
    Gather {
        actors: Vec<Actor>,
        target: Actor,
        append: Option<bool>,
    },
    Construct {
        actors: Vec<Actor>,
        target: Actor,
        append: Option<bool>,
    },
    Pickup {
        actor: Actor,
        target: Actor,
        append: Option<bool>,
    },
    /// Lets a slot's item go (Warcraft III's right-click on an item): at the hero's feet;
    /// carried to `position` and dropped there; carried to `target` and given to it (a unit
    /// of an ally's with an inventory) or sold to it (a shop, for half its price); or moved
    /// to the hero's own slot `toSlot`, swapping with what is there. At most one of the
    /// three (fields added under protocol 3, docs/server.md "Item drops").
    #[serde(rename_all = "camelCase")]
    DropItem {
        actor: Actor,
        slot: u32,
        position: Option<CellPoint>,
        target: Option<Actor>,
        to_slot: Option<u32>,
    },
    UseItem {
        actor: Actor,
        slot: u32,
    },
    #[serde(rename_all = "camelCase")]
    Move {
        actors: Vec<Actor>,
        destination: CellPoint,
        attack_move: Option<bool>,
        append: Option<bool>,
    },
    Attack {
        actors: Vec<Actor>,
        target: Actor,
        force: Option<bool>,
        append: Option<bool>,
    },
    Stop {
        actors: Vec<Actor>,
    },
    Hold {
        actors: Vec<Actor>,
        append: Option<bool>,
    },
    Patrol {
        actors: Vec<Actor>,
        destination: CellPoint,
        append: Option<bool>,
    },
    Follow {
        actors: Vec<Actor>,
        target: Actor,
        append: Option<bool>,
    },
    Build {
        actors: Vec<Actor>,
        definition: Id,
        position: FoundationPoint,
        rotation: Option<i32>,
        append: Option<bool>,
    },
    Produce {
        actor: Actor,
        definition: Id,
    },
    Cancel {
        actor: Actor,
        queue: Option<Actor>,
    },
    Rally {
        actor: Actor,
        /// Always present on the wire; `null` clears the rally point.
        #[serialize_always]
        #[serde(with = "required_nullable")]
        destination: Option<CellPoint>,
        target: Option<Actor>,
    },
    Pause {
        actor: Actor,
        paused: bool,
    },
    Noop,
    /// Marks a cell on the map for the player's team (presentation only; `{"type":
    /// "ping"}` without a position marks nothing, as before).
    Ping {
        position: Option<CellPoint>,
    },
    /// Skips the mission scene in play (`{"type": "skipScene"}`, Escape). Never sent
    /// online: the match server's frozen protocol (D10) does not know it.
    SkipScene,
    /// The player clicked an entity to select it (`{"type": "clicked", "actor": 12}`),
    /// sent while the script listens for `UnitClicked`. Never sent online, as `SkipScene`.
    Clicked {
        actor: Actor,
    },
    /// The player pressed a node of the map's own interface (`{"type": "interface",
    /// "node": "hero-pick/grid/3", "action": "pick", "index": 3}`): the script hears
    /// `UIAction` (protocol 3, D204).
    Interface {
        node: String,
        action: String,
        index: Option<u32>,
    },
    /// A chat line the player typed during a map with a script (`{"type": "say", "text":
    /// "-repick"}`): the script hears `ChatMessage` (protocol 3, D204).
    Say {
        text: String,
    },
    /// The match server's notice that this player has left the match (D107: left, or
    /// dropped after the others waited): their allies take control of their colony, or
    /// without a human ally playing on it is defeated. Only the server writes it.
    Away,
    /// The match server's notice that this away player is back: their colony is theirs
    /// again. Only the server writes it.
    Back,
}

/// Serializes `None` as `null` and requires the key when reading.
mod required_nullable {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<T: Serialize, S: Serializer>(
        value: &Option<T>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        value.serialize(serializer)
    }

    pub fn deserialize<'de, T: Deserialize<'de>, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Option<T>, D::Error> {
        Option::<T>::deserialize(deserializer)
    }
}

/// The system that applies a command ([`Action::route`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Route {
    /// Leaving and rejoining a networked match (D107); the world applies these.
    Presence,
    /// Nothing, or a ping to the team.
    Signal,
    /// Answers to the map script: a scene skipped, a click, an interface action, chat.
    Script,
    /// Unit orders (`orders::command`).
    Unit,
    /// Casting, autocast and learning abilities (`abilities::orders`).
    Ability,
    /// Picking up, dropping and using items (`items::inventory`).
    Item,
    /// Building, gathering, production, research, upgrades and revival
    /// (`economy::command`), and buying from a shop (`neutrals`).
    Economy,
}

impl Action {
    /// The system that applies this command.
    pub fn route(&self) -> Route {
        match self {
            Self::Away | Self::Back => Route::Presence,
            Self::Noop | Self::Ping { .. } => Route::Signal,
            Self::SkipScene | Self::Clicked { .. } | Self::Interface { .. } | Self::Say { .. } => {
                Route::Script
            }
            Self::Move { .. }
            | Self::Attack { .. }
            | Self::Stop { .. }
            | Self::Hold { .. }
            | Self::Patrol { .. }
            | Self::Follow { .. }
            | Self::Garrison { .. }
            | Self::Unload { .. } => Route::Unit,
            Self::CastAbility { .. } | Self::AbilityAutocast { .. } | Self::LearnAbility { .. } => {
                Route::Ability
            }
            Self::Pickup { .. } | Self::DropItem { .. } | Self::UseItem { .. } => Route::Item,
            Self::Build { .. }
            | Self::Construct { .. }
            | Self::Gather { .. }
            | Self::Produce { .. }
            | Self::Cancel { .. }
            | Self::Rally { .. }
            | Self::Pause { .. }
            | Self::Research { .. }
            | Self::CancelResearch { .. }
            | Self::Upgrade { .. }
            | Self::CancelUpgrade { .. }
            | Self::Revive { .. }
            | Self::CancelRevival { .. } => Route::Economy,
        }
    }

    /// The command's kind: its `type` on the wire.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::AbilityAutocast { .. } => "abilityAutocast",
            Self::CastAbility { .. } => "castAbility",
            Self::Garrison { .. } => "garrison",
            Self::Unload { .. } => "unload",
            Self::Research { .. } => "research",
            Self::CancelResearch { .. } => "cancelResearch",
            Self::Upgrade { .. } => "upgrade",
            Self::CancelUpgrade { .. } => "cancelUpgrade",
            Self::Revive { .. } => "revive",
            Self::CancelRevival { .. } => "cancelRevival",
            Self::LearnAbility { .. } => "learnAbility",
            Self::Gather { .. } => "gather",
            Self::Construct { .. } => "construct",
            Self::Pickup { .. } => "pickup",
            Self::DropItem { .. } => "dropItem",
            Self::UseItem { .. } => "useItem",
            Self::Move { .. } => "move",
            Self::Attack { .. } => "attack",
            Self::Stop { .. } => "stop",
            Self::Hold { .. } => "hold",
            Self::Patrol { .. } => "patrol",
            Self::Follow { .. } => "follow",
            Self::Build { .. } => "build",
            Self::Produce { .. } => "produce",
            Self::Cancel { .. } => "cancel",
            Self::Rally { .. } => "rally",
            Self::Pause { .. } => "pause",
            Self::Noop => "noop",
            Self::Ping { .. } => "ping",
            Self::SkipScene => "skipScene",
            Self::Clicked { .. } => "clicked",
            Self::Interface { .. } => "interface",
            Self::Say { .. } => "say",
            Self::Away => "away",
            Self::Back => "back",
        }
    }

    /// Whether the command queues behind current orders instead of replacing them.
    pub fn append(&self) -> bool {
        match self {
            Self::Garrison { append, .. }
            | Self::Gather { append, .. }
            | Self::Construct { append, .. }
            | Self::Pickup { append, .. }
            | Self::Move { append, .. }
            | Self::Attack { append, .. }
            | Self::Hold { append, .. }
            | Self::Patrol { append, .. }
            | Self::Follow { append, .. }
            | Self::Build { append, .. } => append.unwrap_or(false),
            _ => false,
        }
    }

    /// The actors of a command that addresses a list of them.
    fn actor_list(&self) -> Option<&Vec<Actor>> {
        match self {
            Self::Garrison { actors, .. }
            | Self::Gather { actors, .. }
            | Self::Construct { actors, .. }
            | Self::Move { actors, .. }
            | Self::Attack { actors, .. }
            | Self::Stop { actors }
            | Self::Hold { actors, .. }
            | Self::Patrol { actors, .. }
            | Self::Follow { actors, .. }
            | Self::Build { actors, .. } => Some(actors),
            _ => None,
        }
    }

    /// The units and buildings the command addresses: its units, or the building or unit
    /// it acts through. A click names what was clicked, not who acts.
    pub fn actors(&self) -> Vec<Actor> {
        if let Some(actors) = self.actor_list() {
            return actors.clone();
        }
        match self {
            Self::AbilityAutocast { actor, .. }
            | Self::CastAbility { actor, .. }
            | Self::Unload { actor }
            | Self::Research { actor, .. }
            | Self::CancelResearch { actor, .. }
            | Self::Upgrade { actor }
            | Self::CancelUpgrade { actor }
            | Self::Revive { actor, .. }
            | Self::CancelRevival { actor, .. }
            | Self::LearnAbility { actor, .. }
            | Self::Pickup { actor, .. }
            | Self::DropItem { actor, .. }
            | Self::UseItem { actor, .. }
            | Self::Produce { actor, .. }
            | Self::Cancel { actor, .. }
            | Self::Rally { actor, .. }
            | Self::Pause { actor, .. } => vec![*actor],
            Self::Noop
            | Self::Ping { .. }
            | Self::SkipScene
            | Self::Clicked { .. }
            | Self::Interface { .. }
            | Self::Say { .. }
            | Self::Away
            | Self::Back => Vec::new(),
            _ => unreachable!("actor lists are taken above"),
        }
    }

    fn actor_list_mut(&mut self) -> Option<&mut Vec<Actor>> {
        match self {
            Self::Garrison { actors, .. }
            | Self::Gather { actors, .. }
            | Self::Construct { actors, .. }
            | Self::Move { actors, .. }
            | Self::Attack { actors, .. }
            | Self::Stop { actors }
            | Self::Hold { actors, .. }
            | Self::Patrol { actors, .. }
            | Self::Follow { actors, .. }
            | Self::Build { actors, .. } => Some(actors),
            _ => None,
        }
    }

    /// The command for `actors` instead, when it addresses a list of them; `None` for a
    /// command of one actor or none.
    pub fn with_actors(&self, actors: Vec<Actor>) -> Option<Self> {
        let mut action = self.clone();
        *action.actor_list_mut()? = actors;
        Some(action)
    }

    /// The structural rules of the protocol beyond field types: what the match server and
    /// every peer reject. Returns the first violation. Text lengths count characters
    /// (Unicode scalar values), as the server's schema does.
    pub fn problem(&self) -> Option<&'static str> {
        if let Some(actors) = self.actor_list() {
            if actors.is_empty() || actors.len() > MAX_ACTORS {
                return Some("commands address 1 to 160 actors");
            }
            let mut sorted = actors.clone();
            sorted.sort_unstable();
            if sorted.windows(2).any(|w| w[0] == w[1]) {
                return Some("duplicate actors");
            }
            if sorted.first() == Some(&0) {
                return Some("entity ids are positive");
            }
        }
        let ids = self.ids();
        if ids.contains(&0) {
            return Some("entity ids are positive");
        }
        match self {
            Self::AbilityAutocast { binding, .. } if binding.chars().count() > 64 => {
                Some("binding too long")
            }
            Self::CastAbility { binding, .. } if !binding_name(binding) => Some("invalid binding"),
            Self::CastAbility {
                target: CastTarget::Point { position },
                ..
            } if !on_map(position.x, position.y) => Some("point outside the map range"),
            Self::LearnAbility { ability, .. } if ability.is_empty() => Some("ability required"),
            Self::DropItem { slot, .. } | Self::UseItem { slot, .. } if *slot > 11 => {
                Some("item slot out of range")
            }
            Self::DropItem {
                position,
                target,
                to_slot,
                ..
            } => {
                let given = usize::from(position.is_some())
                    + usize::from(target.is_some())
                    + usize::from(to_slot.is_some());
                if given > 1 {
                    Some("an item goes to one place")
                } else if to_slot.is_some_and(|s| s > 11) {
                    Some("item slot out of range")
                } else if position.as_ref().is_some_and(|p| !cell(p)) {
                    Some("point outside the map range")
                } else {
                    None
                }
            }
            Self::Move { destination, .. } | Self::Patrol { destination, .. }
                if !cell(destination) =>
            {
                Some("point outside the map range")
            }
            Self::Rally {
                destination: Some(destination),
                ..
            }
            | Self::Ping {
                position: Some(destination),
            } if !cell(destination) => Some("point outside the map range"),
            Self::Interface {
                node,
                action,
                index,
            } => {
                if !(1..=MAX_INTERFACE_NODE).contains(&node.chars().count()) {
                    Some("interface node paths are 1 to 160 long")
                } else if !(1..=MAX_INTERFACE_ACTION).contains(&action.chars().count()) {
                    Some("interface action names are 1 to 64 long")
                } else if index.is_some_and(|i| i > MAX_INTERFACE_INDEX) {
                    Some("interface index out of range")
                } else {
                    None
                }
            }
            Self::Say { text }
                if !(1..=crate::mission::MAX_SAID).contains(&text.chars().count()) =>
            {
                Some("chat lines are 1 to 200 long")
            }
            Self::Build {
                position, rotation, ..
            } => {
                if !position.surface.as_deref().is_none_or(surface_name) {
                    Some("invalid foundation position")
                } else if rotation.is_some_and(|r| r % 90 != 0) {
                    Some("buildings rotate in quarter turns")
                } else {
                    None
                }
            }
            _ => None,
        }
    }

    fn ids(&self) -> Vec<Actor> {
        let mut ids = Vec::new();
        match self {
            Self::AbilityAutocast { actor, .. }
            | Self::Unload { actor }
            | Self::Research { actor, .. }
            | Self::CancelResearch { actor, .. }
            | Self::Upgrade { actor }
            | Self::CancelUpgrade { actor }
            | Self::LearnAbility { actor, .. }
            | Self::UseItem { actor, .. }
            | Self::Produce { actor, .. }
            | Self::Pause { actor, .. }
            | Self::Clicked { actor } => ids.push(*actor),
            Self::DropItem { actor, target, .. } => {
                ids.extend([Some(*actor), *target].into_iter().flatten())
            }
            Self::CastAbility { actor, target, .. } => {
                ids.push(*actor);
                if let CastTarget::Unit { entity } = target {
                    ids.push(*entity);
                }
            }
            Self::Revive { actor, hero } | Self::CancelRevival { actor, hero } => {
                ids.extend([*actor, *hero])
            }
            Self::Pickup { actor, target, .. } => ids.extend([*actor, *target]),
            Self::Cancel { actor, queue } => {
                ids.extend([Some(*actor), *queue].into_iter().flatten())
            }
            Self::Rally { actor, target, .. } => {
                ids.extend([Some(*actor), *target].into_iter().flatten())
            }
            Self::Garrison { target, .. }
            | Self::Gather { target, .. }
            | Self::Construct { target, .. }
            | Self::Attack { target, .. }
            | Self::Follow { target, .. } => ids.push(*target),
            _ => {}
        }
        ids
    }
}

/// Longest interface node path and action name, and the highest index, a press carries.
const MAX_INTERFACE_NODE: usize = 160;
const MAX_INTERFACE_ACTION: usize = 64;
const MAX_INTERFACE_INDEX: u32 = 1000;

fn on_map(x: u32, y: u32) -> bool {
    x <= 2047 && y <= 2047
}

fn surface_name(surface: &str) -> bool {
    (1..=160).contains(&surface.chars().count())
}

fn cell(point: &CellPoint) -> bool {
    on_map(point.x, point.y) && point.surface.as_deref().is_none_or(surface_name)
}

/// `^[a-z][a-z0-9-]*$`, at most 64 characters.
fn binding_name(text: &str) -> bool {
    let mut chars = text.chars();
    text.len() <= 64
        && chars.next().is_some_and(|c| c.is_ascii_lowercase())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn round_trip(value: serde_json::Value) -> Action {
        let action: Action = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(serde_json::to_value(&action).unwrap(), value);
        assert_eq!(action.kind(), value["type"], "a kind is its wire type");
        action
    }

    #[test]
    fn wire_shapes_round_trip() {
        round_trip(
            json!({"type": "move", "actors": [3, 4], "destination": {"x": 10, "y": 20}, "attackMove": true}),
        );
        round_trip(
            json!({"type": "castAbility", "actor": 3, "binding": "bolt", "target": {"kind": "point", "position": {"x": 1, "y": 2}}}),
        );
        round_trip(
            json!({"type": "build", "actors": [5], "definition": "building.test.hall", "position": {"x": 10.5, "y": 4}, "rotation": 90}),
        );
        round_trip(json!({"type": "rally", "actor": 7, "destination": null}));
        round_trip(
            json!({"type": "rally", "actor": 7, "destination": {"x": 1, "y": 1}, "target": 9}),
        );
        round_trip(json!({"type": "noop"}));
    }

    #[test]
    fn rejects_malformed_commands() {
        let parse = |v| serde_json::from_value::<Action>(v);
        assert!(
            parse(json!({"type": "rally", "actor": 7})).is_err(),
            "destination is required"
        );
        assert!(parse(json!({"type": "stop", "actors": [1], "extra": 1})).is_err());
        assert!(parse(json!({"type": "fly"})).is_err());
        let problem = |v| parse(v).unwrap().problem();
        assert!(problem(json!({"type": "stop", "actors": []})).is_some());
        assert!(problem(json!({"type": "stop", "actors": [2, 2]})).is_some());
        assert!(problem(json!({"type": "stop", "actors": [0]})).is_some());
        assert!(parse(json!({"type": "build", "actors": [1], "definition": "building.a", "position": {"x": 1.25, "y": 1}})).is_err());
        assert!(problem(json!({"type": "build", "actors": [1], "definition": "building.a", "position": {"x": 1, "y": 1}, "rotation": 45})).is_some());
        assert!(problem(json!({"type": "castAbility", "actor": 1, "binding": "Bolt", "target": {"kind": "unit", "entity": 2}})).is_some());
        assert!(problem(json!({"type": "useItem", "actor": 1, "slot": 12})).is_some());
        assert!(
            problem(json!({"type": "move", "actors": [1], "destination": {"x": 2048, "y": 0}}))
                .is_some()
        );
        assert_eq!(
            problem(json!({"type": "move", "actors": [1], "destination": {"x": 2047, "y": 0}})),
            None
        );
    }
}
