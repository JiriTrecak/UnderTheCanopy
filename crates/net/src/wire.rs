//! The wire format of the match server: the old game's protocol (docs/decisions.md D10),
//! reopened once as protocol 2 (D107, docs/server.md "Protocol 2").
//!
//! Every type mirrors the old game's `src/shared/net/wire.ts` and `src/shared/match/match.ts`.
//! Client messages serialize to exactly the JSON the TypeScript client sends, key order
//! included (`JSON.stringify` writes keys in insertion order, which serde reproduces with
//! the field order below). Server messages are read leniently: unknown fields are ignored,
//! because the server spreads content records into some of them (`heroes.offset`).
//!
//! Quirks of the frozen protocol, kept as they are:
//! - The effective input delay is `delay + 1` beats: confirmations run `delay` beats ahead
//!   of the clock, and a command's bundle sits one beat past them (raising `through`).
//! - The server ignores a whole `turn` whose `through` does not rise, bundles included,
//!   and one with any bundle past `through + delay + 1` (after first discarding bundles
//!   past `through + delay + 2`).
//! - Committed actions are forwarded as the sender wrote them, so a peer may receive one
//!   it cannot read ([`WireAction::Unreadable`]).
//! - Chat is delivered only while a match plays; the server publishes measured round trips
//!   in room views only while the room waits; `tick` is absent from a room view until a
//!   match starts; probes go to players only and are echoed only for nonces of at most
//!   128 UTF-16 units.
//! - Protocol 2: a seat that connects to a running match (spectator or reconnect)
//!   receives `start`, then `history` with the commits it missed, and catches up.

use canopy_sim::{Action, Slot};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;
use std::collections::BTreeMap;

/// The protocol this client speaks (D107, D204: custom maps online); the server refuses
/// rooms to older games.
pub const PROTOCOL: u32 = 3;
/// Most spectator places a lobby offers.
pub const SPECTATOR_PLACES: u32 = 4;
/// The observer delays a host may choose, seconds.
pub const OBSERVER_DELAYS: [u32; 4] = [0, 60, 120, 180];
/// Pauses each player has in a match.
pub const PAUSES: u32 = 3;

/// Milliseconds per lockstep beat (`TICK_MS`); the simulation's 40 Hz tick (D3).
pub const TICK_MS: u32 = 25;
/// The fallback input delay in beats while round trips are unmeasured (`COMMAND_DELAY`).
pub const COMMAND_DELAY: u32 = 8;
/// Beats between desync hashes (`CHECKSUM_EVERY`); equals `canopy_sim::fingerprint::EVERY`.
pub const CHECKSUM_EVERY: u32 = 8;
/// Most bundles one `turn` may carry, and most actions per bundle (server limits).
pub const MAX_BUNDLES: usize = 64;
pub const MAX_BUNDLE_ACTIONS: usize = 64;

/// How a match ended (`WireOutcome`): zero-based player slots.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WireOutcome {
    pub winner: Option<u8>,
    pub defeated: Vec<u8>,
}

/// One player's actions for one beat, sent in a `turn` (`Bundle`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Bundle {
    pub tick: u32,
    pub actions: Vec<Action>,
}

/// An action as committed by the server. Every peer receives the same bytes, so an action
/// this client cannot read (another client's extension the server let through) is kept as
/// it came and skipped identically by every Rust peer.
#[derive(Debug, Clone, PartialEq)]
pub enum WireAction {
    Valid(Action),
    Unreadable { json: Value, error: String },
}

impl Serialize for WireAction {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Valid(action) => action.serialize(serializer),
            Self::Unreadable { json, .. } => json.serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for WireAction {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let json = Value::deserialize(deserializer)?;
        Ok(match Action::deserialize(&json) {
            Ok(action) => Self::Valid(action),
            Err(error) => Self::Unreadable {
                json,
                error: error.to_string(),
            },
        })
    }
}

/// One slot's actions in a commit (`CommitSlot`). Their index is the command's sequence
/// number, as the old client enqueued them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CommitSlot {
    pub player: u8,
    pub actions: Vec<WireAction>,
}

/// Everything the server decided for one beat (`Commit`): every slot of the match in
/// player order, dropped players included with no actions.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Commit {
    pub tick: u32,
    pub slots: Vec<CommitSlot>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Role {
    Player,
    Spectator,
}

/// Who this connection is (`ClientIdentity`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClientIdentity {
    pub role: Role,
    /// The zero-based slot of a player; absent for spectators.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub player: Option<u8>,
    pub name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RoomState {
    Waiting,
    Playing,
    Ended,
    Desynced,
}

/// What holds a lobby seat (docs/server.md, "Lobby seats").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SeatKind {
    /// A human may join.
    Open,
    /// Locked by the host: nobody plays it.
    Closed,
    /// The computer plays it.
    Ai,
    /// A human has joined.
    Human,
}

/// A seat in a room view. `name` is `null` for an empty seat.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Seat {
    pub player: u8,
    pub name: Option<String>,
    /// Absent from servers before lobby seats: then a named seat is a human's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<SeatKind>,
    /// 1 to 32; every seat its own team by default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub team: Option<u8>,
    /// Palette colour (index into `config/players.json`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub race: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hero: Option<String>,
    /// Server-measured round trip of this seat's connection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub round_trip_ms: Option<u32>,
    /// A computer seat's level (Normal when absent).
    #[serde(default, skip_serializing_if = "canopy_sim::Difficulty::is_normal")]
    pub difficulty: canopy_sim::Difficulty,
    /// A human seat's Player ID (D107).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub player_id: Option<String>,
    /// The player left the match under way (D107).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub away: bool,
}

/// A spectator in a room view.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Observer {
    /// A short public id (never the token), for `kick`.
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub player_id: Option<String>,
}

/// What the lobby shows of a room (`RoomView`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoomView {
    pub id: String,
    pub state: RoomState,
    pub name: String,
    pub map_id: String,
    /// The host's name.
    pub host: String,
    pub slots: Vec<Seat>,
    pub spectators: u32,
    /// The last committed beat, once playing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tick: Option<u32>,
    /// The input buffer the match uses (or would use if started now).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_delay_ms: Option<u32>,
    /// How many spectators the lobby takes (0 to 4).
    #[serde(default)]
    pub spectator_places: u32,
    /// The spectators, in joining order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub observers: Vec<Observer>,
    /// How far spectators see behind the players, seconds.
    #[serde(default)]
    pub observer_delay: u32,
    /// The queue that matched this room's players (no lobby: it starts by itself).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub queue: Option<crate::queue::QueueMode>,
    /// The map's options the host chose (D204).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub options: BTreeMap<String, String>,
}

/// The frozen start of a networked match (`MatchConfig`), identical on every peer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MatchConfig {
    /// 2 from protocol 2 on.
    pub v: u32,
    pub room_id: String,
    pub map_id: String,
    pub map_revision: String,
    pub seed: u32,
    /// Input delay in beats.
    pub delay: u32,
    pub checksum_every: u32,
    pub tick_ms: u32,
    pub slots: Vec<Slot>,
    /// Palette colour (index into `config/players.json`) of each slot, in slot order; from
    /// servers with lobby seats. Outside `Slot`, which 0.3.1 and earlier read strictly.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub colors: Option<Vec<u8>>,
    /// Campaign carry-over of the old game; never set by the match server.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub company: Option<Box<Value>>,
    /// Beats spectators stay behind the players.
    #[serde(default)]
    pub observer_delay: u32,
    /// The queue that matched the players, if one did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub queue: Option<crate::queue::QueueMode>,
    /// The map's options the host chose (D204).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub options: BTreeMap<String, String>,
    /// Each slot's persistent store as its player's game sent it (D203, D204), in slot
    /// order; `None` for computers and players who sent none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stores: Option<Vec<Option<Value>>>,
}

impl MatchConfig {
    /// The simulation's start: seed, slots, options and stores, exactly as the server froze
    /// them. A store that is not one is left out (every peer reads the same bytes alike).
    pub fn setup(&self) -> canopy_sim::MatchSetup {
        let stores = self
            .slots
            .iter()
            .zip(self.stores.iter().flatten())
            .filter_map(|(slot, store)| {
                let entries = serde_json::from_value(store.clone()?).ok()?;
                Some((slot.player, entries))
            })
            .collect();
        canopy_sim::MatchSetup {
            seed: self.seed,
            slots: self.slots.clone(),
            options: self.options.clone(),
            stores,
        }
    }
}

/// Body of `POST /api/rooms` (`CreateRoom`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateRoom {
    pub name: String,
    pub map_id: String,
    pub map_revision: String,
    /// 2 to 32 seats (the server clamps).
    pub slot_count: u32,
    pub guest_name: String,
    pub player_id: String,
    /// [`PROTOCOL`].
    pub protocol: u32,
}

/// Body of `POST /api/rooms/:id/join` (`JoinRoom`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JoinRoom {
    pub guest_name: String,
    pub role: Role,
    pub player_id: String,
    /// [`PROTOCOL`].
    pub protocol: u32,
}

/// Reply to creating or joining a room (`JoinResult`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Joined {
    pub token: String,
    pub room: RoomView,
    pub you: ClientIdentity,
}

/// `GET /api/health`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Health {
    pub ok: bool,
    pub version: String,
    /// The protocol the server speaks; absent before protocol 2.
    #[serde(default)]
    pub protocol: Option<u32>,
}

/// What a client reports when it is loaded: the engine build and content it simulates
/// with. The server refuses to start players whose identities differ (`CONTENT_MISMATCH`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContentIdentity {
    pub abi: String,
    /// 64 lowercase hex digits.
    pub sha256: String,
}

/// The engine build a Rust client reports in `ready` unless the game passes its own. It
/// never equals an old client's build, so mixed rooms are refused before they could
/// desync (D10).
pub const BUILD: &str = concat!("canopy-", env!("CARGO_PKG_VERSION"));
/// The `abi` a Rust client reports: the simulation's command and content interface.
pub const ABI: &str = "canopy-sim-1";

impl ContentIdentity {
    /// The identity of the content a match is simulated with: SHA-256 over each part
    /// (length-prefixed, in the given order), e.g. the bytes of every content file read.
    pub fn digest<'a>(abi: &str, parts: impl IntoIterator<Item = &'a [u8]>) -> Self {
        use sha2::Digest;
        let mut hash = sha2::Sha256::new();
        for part in parts {
            hash.update((part.len() as u64).to_le_bytes());
            hash.update(part);
        }
        Self {
            abi: abi.into(),
            sha256: hash.finalize().iter().map(|b| format!("{b:02x}")).collect(),
        }
    }
}

/// A chat line (`ChatMessage`). `player` is `null` for spectators.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatMessage {
    pub name: String,
    pub player: Option<u8>,
    pub text: String,
}

/// One player's hash in a `desync` report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayerHash {
    pub player: u8,
    pub checksum: i64,
}

/// Client → server (`ClientMsg`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum ClientMsg {
    LatencyReply {
        id: String,
    },
    Chat {
        text: String,
    },
    /// The sender's own seat's hero, or the host's for computer seat `player`.
    SelectHero {
        hero: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        player: Option<u8>,
    },
    SelectRace {
        race: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        player: Option<u8>,
    },
    SelectTeam {
        team: u8,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        player: Option<u8>,
    },
    SelectColor {
        color: u8,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        player: Option<u8>,
    },
    /// Host: open, close or hand a seat to the computer (never `Human`), with the
    /// computer's level.
    SetSeat {
        player: u8,
        seat: SeatKind,
        #[serde(default, skip_serializing_if = "canopy_sim::Difficulty::is_normal")]
        difficulty: canopy_sim::Difficulty,
    },
    /// Host: how many spectators the lobby takes.
    SetSpectatorPlaces {
        count: u32,
    },
    /// Host: how far spectators see behind (one of [`OBSERVER_DELAYS`]).
    SetObserverDelay {
        seconds: u32,
    },
    /// Host: removes a seated player or a spectator from the lobby.
    Kick {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        player: Option<u8>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        observer: Option<String>,
    },
    /// Moves the sender to an open seat (while the lobby waits).
    TakeSeat {
        player: u8,
    },
    /// Moves the sender to a free spectator place (while the lobby waits).
    Spectate {},
    /// Pauses the match (each player has [`PAUSES`]).
    Pause {},
    /// Resumes a paused match.
    Resume {},
    /// Drops a seat the match has waited 30 s for.
    DropPlayer {
        player: u8,
    },
    /// Host, in the lobby: sets one of the map's options (an empty value removes it).
    SetOption {
        key: String,
        value: String,
    },
    /// In the lobby: this player's persistent store for the room's map (D203), handed to
    /// every player's game at the start.
    SetStore {
        store: Option<Value>,
    },
    StartMatch,
    /// Declared by the protocol; the server ignores it and the old client never sends it.
    Hello {
        token: String,
    },
    Ready {
        content: ContentIdentity,
        build: String,
    },
    Turn {
        through: u32,
        bundles: Vec<Bundle>,
    },
    Hash {
        tick: u32,
        checksum: u32,
    },
    Ended {
        outcome: WireOutcome,
        tick: u32,
        checksum: u32,
    },
    LoadSave {
        save: Value,
    },
    Restart,
}

/// Server → client (`ServerMsg`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum ServerMsg {
    LatencyProbe {
        id: String,
    },
    Chat {
        message: ChatMessage,
    },
    Welcome {
        you: ClientIdentity,
        room: RoomView,
    },
    Room {
        room: RoomView,
    },
    Start {
        config: MatchConfig,
        you: ClientIdentity,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        save: Option<Value>,
    },
    Restart {
        config: MatchConfig,
        you: ClientIdentity,
    },
    Go {
        tick: u32,
    },
    Commit {
        tick: u32,
        slots: Vec<CommitSlot>,
    },
    HashOk {
        tick: u32,
    },
    Desync {
        tick: u32,
        hashes: Vec<PlayerHash>,
    },
    Ended {
        outcome: WireOutcome,
        #[serde(rename = "replayId")]
        replay_id: String,
    },
    Load {
        save: Value,
        you: ClientIdentity,
    },
    Error {
        code: String,
        message: String,
    },
    /// The commits after the socket's `since` that hold actions, up to `through`; the beats
    /// between them were empty for every slot. Sent after `start` to a seat that binds
    /// during a match.
    History {
        through: u32,
        commits: Vec<Commit>,
    },
    /// The beats wait for these seats (`[]` once they flow again).
    Waiting {
        players: Vec<u8>,
        seconds: u32,
    },
    #[serde(rename_all = "camelCase")]
    Paused {
        player: Option<u8>,
        name: String,
        pauses_left: u32,
    },
    Resuming {
        seconds: u32,
    },
    Resumed {},
    /// The host removed this connection from the lobby.
    Kicked {},
    /// The others dropped this seat; it may rejoin.
    Dropped {},
}

impl ClientMsg {
    /// The text frame the old client would send.
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).expect("client messages always serialize")
    }
}

impl ServerMsg {
    pub fn parse(text: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(text)
    }
}

/// `encodeURIComponent`: everything but `A–Z a–z 0–9 - _ . ! ~ * ' ( )` is percent-encoded
/// as UTF-8.
pub fn encode_uri_component(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&byte) {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// The server's chat cleanup (`chatText`): control characters become spaces, then the text
/// is trimmed and cut to 300 UTF-16 units; empty text is not sent. Applied by the server;
/// exposed so the UI can preview what others will see.
pub fn chat_text(text: &str) -> Option<String> {
    let replaced: String = text
        .chars()
        .map(|c| {
            if (c as u32) < 0x20 || c as u32 == 0x7f {
                ' '
            } else {
                c
            }
        })
        .collect();
    let trimmed = js_trim(&replaced);
    let mut units = 0;
    let mut out = String::new();
    for c in trimmed.chars() {
        units += c.len_utf16();
        if units > 300 {
            break;
        }
        out.push(c);
    }
    (!out.is_empty()).then_some(out)
}

/// JavaScript's `trim` (whitespace and line terminators, which Rust's `trim` also covers
/// apart from U+FEFF).
fn js_trim(text: &str) -> &str {
    text.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}')
}

/// Whether the match server's protocol carries an action a client sends. A mission's scene
/// skips and clicks stay off the wire: the frozen protocol (D10) does not know them, and
/// the server refuses a whole turn that holds one. `away` and `back` are the server's own.
pub fn carried(action: &Action) -> bool {
    match action {
        Action::SkipScene | Action::Clicked { .. } | Action::Away | Action::Back => false,
        Action::AbilityAutocast { .. }
        | Action::CastAbility { .. }
        | Action::Garrison { .. }
        | Action::Unload { .. }
        | Action::Research { .. }
        | Action::CancelResearch { .. }
        | Action::Upgrade { .. }
        | Action::CancelUpgrade { .. }
        | Action::Revive { .. }
        | Action::CancelRevival { .. }
        | Action::LearnAbility { .. }
        | Action::Gather { .. }
        | Action::Construct { .. }
        | Action::Pickup { .. }
        | Action::DropItem { .. }
        | Action::UseItem { .. }
        | Action::Move { .. }
        | Action::Attack { .. }
        | Action::Stop { .. }
        | Action::Hold { .. }
        | Action::Patrol { .. }
        | Action::Follow { .. }
        | Action::Build { .. }
        | Action::Produce { .. }
        | Action::Cancel { .. }
        | Action::Rally { .. }
        | Action::Pause { .. }
        | Action::Noop
        | Action::Ping { .. }
        | Action::Interface { .. }
        | Action::Say { .. } => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use canopy_sim::SlotKind;
    use serde_json::json;

    /// The actions a client may send in the server's schema (`actionSchema` in
    /// `server/src/protocol.ts`, less its `SERVER_ACTIONS`), read from its source.
    fn server_actions() -> std::collections::BTreeSet<String> {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../server/src/protocol.ts");
        let source = std::fs::read_to_string(path).expect("the server's protocol");
        let schema = &source[source
            .find("export const actionSchema")
            .expect("the schema")..];
        let schema = &schema[..schema.find("]);").expect("its end")];
        let server = &source[source
            .find("const SERVER_ACTIONS")
            .expect("the server's own")..];
        let server = &server[..server.find(';').expect("its end")];
        let own: Vec<&str> = server.split('"').skip(1).step_by(2).collect();
        schema
            .split("type: z.literal(\"")
            .skip(1)
            .map(|rest| &rest[..rest.find('"').expect("a closing quote")])
            .filter(|t| !own.contains(t))
            .map(String::from)
            .collect()
    }

    /// Every action a client sends online is one the match server takes, and the others
    /// never reach the wire (SHELLNET-2): one action of every kind, each kind named by
    /// serde itself.
    #[test]
    fn the_server_takes_every_action_a_client_sends_online() {
        let unknown = serde_json::from_value::<Action>(json!({"type": "-"})).unwrap_err();
        let unknown = unknown.to_string();
        let kinds: std::collections::BTreeSet<&str> = unknown
            [unknown.find("expected one of").expect("serde's list")..]
            .split('`')
            .skip(1)
            .step_by(2)
            .collect();
        let samples: Vec<Action> = [
            json!({"type": "abilityAutocast", "actor": 1, "binding": "a", "enabled": true}),
            json!({"type": "castAbility", "actor": 1, "binding": "a", "target": {"kind": "unit", "entity": 2}}),
            json!({"type": "garrison", "actors": [1], "target": 2}),
            json!({"type": "unload", "actor": 1}),
            json!({"type": "research", "actor": 1, "research": "research.a"}),
            json!({"type": "cancelResearch", "actor": 1, "research": "research.a"}),
            json!({"type": "upgrade", "actor": 1}),
            json!({"type": "cancelUpgrade", "actor": 1}),
            json!({"type": "revive", "actor": 1, "hero": 2}),
            json!({"type": "cancelRevival", "actor": 1, "hero": 2}),
            json!({"type": "learnAbility", "actor": 1, "ability": "a"}),
            json!({"type": "gather", "actors": [1], "target": 2}),
            json!({"type": "construct", "actors": [1], "target": 2}),
            json!({"type": "pickup", "actor": 1, "target": 2}),
            json!({"type": "dropItem", "actor": 1, "slot": 0}),
            json!({"type": "useItem", "actor": 1, "slot": 0}),
            json!({"type": "move", "actors": [1], "destination": {"x": 1, "y": 1}}),
            json!({"type": "attack", "actors": [1], "target": 2}),
            json!({"type": "stop", "actors": [1]}),
            json!({"type": "hold", "actors": [1]}),
            json!({"type": "patrol", "actors": [1], "destination": {"x": 1, "y": 1}}),
            json!({"type": "follow", "actors": [1], "target": 2}),
            json!({"type": "build", "actors": [1], "definition": "building.a", "position": {"x": 1, "y": 1}}),
            json!({"type": "produce", "actor": 1, "definition": "unit.a"}),
            json!({"type": "cancel", "actor": 1}),
            json!({"type": "rally", "actor": 1, "destination": null}),
            json!({"type": "pause", "actor": 1, "paused": true}),
            json!({"type": "noop"}),
            json!({"type": "ping"}),
            json!({"type": "skipScene"}),
            json!({"type": "clicked", "actor": 1}),
            json!({"type": "interface", "node": "n", "action": "a"}),
            json!({"type": "say", "text": "a"}),
            json!({"type": "away"}),
            json!({"type": "back"}),
        ]
        .into_iter()
        .map(|sample| serde_json::from_value(sample).expect("a sample"))
        .collect();
        let kind = |a: &Action| {
            serde_json::to_value(a).unwrap()["type"]
                .as_str()
                .unwrap()
                .to_string()
        };
        let sampled: std::collections::BTreeSet<String> = samples.iter().map(kind).collect();
        let kinds: std::collections::BTreeSet<String> =
            kinds.into_iter().map(String::from).collect();
        assert_eq!(sampled, kinds, "one sample of every action");
        let server = server_actions();
        let sent: std::collections::BTreeSet<String> =
            samples.iter().filter(|a| carried(a)).map(kind).collect();
        assert_eq!(sent, server);
        assert!(!carried(&Action::SkipScene) && !carried(&Action::Clicked { actor: 1 }));
    }

    /// The exact text the TypeScript client sends for each client message (written from
    /// the object literals in the old `ws.ts`, `lockstep.ts`, `runtime.ts`, `session.ts`
    /// and `GameApp.ts`, serialized by `JSON.stringify`).
    #[test]
    fn client_messages_match_the_typescript_text() {
        let move_action: Action = serde_json::from_value(
            json!({"type": "move", "actors": [3], "destination": {"x": 10, "y": 20}}),
        )
        .unwrap();
        let cases = [
            (
                ClientMsg::LatencyReply { id: "n-1".into() },
                r#"{"type":"latencyReply","id":"n-1"}"#,
            ),
            (
                ClientMsg::Chat { text: "gg".into() },
                r#"{"type":"chat","text":"gg"}"#,
            ),
            (
                ClientMsg::SelectHero {
                    hero: "unit.h".into(),
                    player: None,
                },
                r#"{"type":"selectHero","hero":"unit.h"}"#,
            ),
            (
                ClientMsg::SelectRace {
                    race: "race.r".into(),
                    player: None,
                },
                r#"{"type":"selectRace","race":"race.r"}"#,
            ),
            (
                ClientMsg::SelectRace {
                    race: "race.r".into(),
                    player: Some(2),
                },
                r#"{"type":"selectRace","race":"race.r","player":2}"#,
            ),
            (
                ClientMsg::SelectTeam {
                    team: 2,
                    player: None,
                },
                r#"{"type":"selectTeam","team":2}"#,
            ),
            (
                ClientMsg::SelectColor {
                    color: 5,
                    player: Some(3),
                },
                r#"{"type":"selectColor","color":5,"player":3}"#,
            ),
            (
                ClientMsg::SetSeat {
                    player: 1,
                    seat: SeatKind::Ai,
                    difficulty: canopy_sim::Difficulty::Normal,
                },
                r#"{"type":"setSeat","player":1,"seat":"ai"}"#,
            ),
            (
                ClientMsg::SetSeat {
                    player: 2,
                    seat: SeatKind::Ai,
                    difficulty: canopy_sim::Difficulty::Hard,
                },
                r#"{"type":"setSeat","player":2,"seat":"ai","difficulty":"hard"}"#,
            ),
            (
                ClientMsg::SetSpectatorPlaces { count: 3 },
                r#"{"type":"setSpectatorPlaces","count":3}"#,
            ),
            (
                ClientMsg::SetObserverDelay { seconds: 120 },
                r#"{"type":"setObserverDelay","seconds":120}"#,
            ),
            (
                ClientMsg::Kick {
                    player: Some(1),
                    observer: None,
                },
                r#"{"type":"kick","player":1}"#,
            ),
            (
                ClientMsg::Kick {
                    player: None,
                    observer: Some("o2".into()),
                },
                r#"{"type":"kick","observer":"o2"}"#,
            ),
            (
                ClientMsg::TakeSeat { player: 2 },
                r#"{"type":"takeSeat","player":2}"#,
            ),
            (ClientMsg::Spectate {}, r#"{"type":"spectate"}"#),
            (ClientMsg::Pause {}, r#"{"type":"pause"}"#),
            (ClientMsg::Resume {}, r#"{"type":"resume"}"#),
            (
                ClientMsg::DropPlayer { player: 1 },
                r#"{"type":"dropPlayer","player":1}"#,
            ),
            (ClientMsg::StartMatch, r#"{"type":"startMatch"}"#),
            (
                ClientMsg::Hello { token: "t".into() },
                r#"{"type":"hello","token":"t"}"#,
            ),
            (
                ClientMsg::Ready {
                    content: ContentIdentity {
                        abi: "abi-1".into(),
                        sha256: "ab".repeat(32),
                    },
                    build: "build-1".into(),
                },
                &format!(
                    r#"{{"type":"ready","content":{{"abi":"abi-1","sha256":"{}"}},"build":"build-1"}}"#,
                    "ab".repeat(32)
                ),
            ),
            (
                ClientMsg::Turn {
                    through: 12,
                    bundles: vec![],
                },
                r#"{"type":"turn","through":12,"bundles":[]}"#,
            ),
            (
                ClientMsg::Turn {
                    through: 13,
                    bundles: vec![Bundle {
                        tick: 13,
                        actions: vec![move_action],
                    }],
                },
                r#"{"type":"turn","through":13,"bundles":[{"tick":13,"actions":[{"type":"move","actors":[3],"destination":{"x":10,"y":20}}]}]}"#,
            ),
            (
                ClientMsg::Hash {
                    tick: 16,
                    checksum: 4_000_000_000,
                },
                r#"{"type":"hash","tick":16,"checksum":4000000000}"#,
            ),
            (
                ClientMsg::Ended {
                    outcome: WireOutcome {
                        winner: Some(1),
                        defeated: vec![0],
                    },
                    tick: 900,
                    checksum: 7,
                },
                r#"{"type":"ended","outcome":{"winner":1,"defeated":[0]},"tick":900,"checksum":7}"#,
            ),
            (
                ClientMsg::Ended {
                    outcome: WireOutcome {
                        winner: None,
                        defeated: vec![],
                    },
                    tick: 1,
                    checksum: 0,
                },
                r#"{"type":"ended","outcome":{"winner":null,"defeated":[]},"tick":1,"checksum":0}"#,
            ),
            (
                ClientMsg::LoadSave {
                    save: json!({"v": 1}),
                },
                r#"{"type":"loadSave","save":{"v":1}}"#,
            ),
            (ClientMsg::Restart, r#"{"type":"restart"}"#),
        ];
        for (message, text) in cases {
            assert_eq!(message.to_json(), text);
            let back: ClientMsg = serde_json::from_str(text).unwrap();
            assert_eq!(back, message);
        }
    }

    fn room_json() -> Value {
        // As `HostedMatch.view()` writes it.
        json!({
            "id": "1", "state": "waiting", "name": "Ann's room", "mapId": "map.a", "host": "Ann",
            "slots": [
                {"player": 0, "name": "Ann", "race": "race.a", "hero": "unit.h1", "roundTripMs": 31, "playerId": "Ann1"},
                {"player": 1, "name": null},
                {"player": 2, "name": "Computer", "kind": "ai", "difficulty": "hard"},
                {"player": 3, "name": "Bo", "kind": "human", "away": true},
            ],
            "spectators": 1,
            "inputDelayMs": 200,
            "spectatorPlaces": 2,
            "observers": [{"id": "o1", "name": "Cy", "playerId": "cy"}],
            "observerDelay": 120,
        })
    }

    fn config_json() -> Value {
        json!({
            "v": 2, "roomId": "1", "mapId": "map.a", "mapRevision": "r1", "seed": 3_000_000_000u32,
            "delay": 8, "checksumEvery": 8, "tickMs": 25,
            "slots": [
                {"player": 0, "kind": "human", "name": "Ann", "race": "race.a", "hero": "unit.h1"},
                {"player": 1, "kind": "human", "name": "Bo", "race": "race.a"},
                {"player": 2, "kind": "ai", "difficulty": "easy"},
            ],
            "observerDelay": 4800,
        })
    }

    /// Every server message as `host.ts`, `room.ts` and `server/index.ts` write it.
    #[test]
    fn server_messages_read_the_typescript_shapes() {
        let player = json!({"role": "player", "player": 1, "name": "Bo"});
        let spectator = json!({"role": "spectator", "name": "Cy"});
        let cases = [
            json!({"type": "latencyProbe", "id": "8f0c"}),
            json!({"type": "chat", "message": {"name": "Ann", "player": 0, "text": "hi"}}),
            json!({"type": "chat", "message": {"name": "Cy", "player": null, "text": "hi"}}),
            json!({"type": "welcome", "you": player, "room": room_json()}),
            json!({"type": "room", "room": room_json()}),
            json!({"type": "start", "config": config_json(), "you": player}),
            json!({"type": "start", "config": config_json(), "you": spectator, "save": {"v": 9}}),
            json!({"type": "restart", "config": config_json(), "you": player}),
            json!({"type": "go", "tick": 1}),
            json!({"type": "commit", "tick": 5, "slots": [
                {"player": 0, "actions": [{"type": "stop", "actors": [4]}, {"type": "ping"}]},
                {"player": 1, "actions": []},
            ]}),
            json!({"type": "hashOk", "tick": 8}),
            json!({"type": "desync", "tick": 16, "hashes": [{"player": 0, "checksum": 1}, {"player": 1, "checksum": -2}]}),
            json!({"type": "ended", "outcome": {"winner": null, "defeated": []}, "replayId": "r"}),
            json!({"type": "load", "save": {"v": 9}, "you": player}),
            json!({"type": "error", "code": "CONTENT_MISMATCH", "message": "Players have different engine or published ability content."}),
            json!({"type": "error", "code": "bad_json", "message": "bad json"}),
            json!({"type": "history", "through": 40, "commits": [
                {"tick": 12, "slots": [{"player": 0, "actions": [{"type": "noop"}]}, {"player": 1, "actions": []}]},
                {"tick": 30, "slots": [{"player": 0, "actions": []}, {"player": 1, "actions": [{"type": "away"}]}]},
            ]}),
            json!({"type": "waiting", "players": [1], "seconds": 7}),
            json!({"type": "paused", "player": 0, "name": "Ann", "pausesLeft": 2}),
            json!({"type": "paused", "player": null, "name": "Referee", "pausesLeft": 0}),
            json!({"type": "resuming", "seconds": 3}),
            json!({"type": "resumed"}),
            json!({"type": "kicked"}),
            json!({"type": "dropped"}),
        ];
        for case in cases {
            let message: ServerMsg =
                serde_json::from_value(case.clone()).unwrap_or_else(|e| panic!("{case}: {e}"));
            let mut expected = case.clone();
            // Unknown record fields are dropped; everything else survives a round trip.
            for path in ["/room/races/race.a/heroes", "/room/heroes"] {
                if let Some(heroes) = expected.pointer_mut(path) {
                    heroes.as_object_mut().unwrap().remove("offset");
                }
            }
            assert_eq!(serde_json::to_value(&message).unwrap(), expected);
        }
    }

    #[test]
    fn config_becomes_the_simulation_setup() {
        let config: MatchConfig = serde_json::from_value(config_json()).unwrap();
        let setup = config.setup();
        assert_eq!(setup.seed, 3_000_000_000);
        assert_eq!(setup.slots[0].kind, SlotKind::Human);
        assert_eq!(setup.slots[0].hero.as_deref(), Some("unit.h1"));
        assert_eq!(setup.slots[1].hero, None);
        assert_eq!(setup.slots[2].difficulty, canopy_sim::Difficulty::Easy);
        assert_eq!(config.observer_delay, 4800);
    }

    #[test]
    fn unreadable_committed_actions_are_kept_verbatim() {
        let commit: Commit = serde_json::from_value(json!({"tick": 2, "slots": [
            {"player": 0, "actions": [{"type": "fly", "to": 1}, {"type": "noop"}]},
        ]}))
        .unwrap();
        let actions = &commit.slots[0].actions;
        assert!(
            matches!(&actions[0], WireAction::Unreadable { json, .. } if json["type"] == "fly")
        );
        assert_eq!(actions[1], WireAction::Valid(Action::Noop));
    }

    #[test]
    fn lobby_bodies_match_the_typescript_text() {
        let create = CreateRoom {
            name: "Ann's room".into(),
            map_id: "map.a".into(),
            map_revision: "r1".into(),
            slot_count: 2,
            guest_name: "Ann".into(),
            player_id: "Ann1".into(),
            protocol: PROTOCOL,
        };
        assert_eq!(
            serde_json::to_string(&create).unwrap(),
            r#"{"name":"Ann's room","mapId":"map.a","mapRevision":"r1","slotCount":2,"guestName":"Ann","playerId":"Ann1","protocol":3}"#
        );
        let join = JoinRoom {
            guest_name: "Bo".into(),
            role: Role::Spectator,
            player_id: "Bo".into(),
            protocol: PROTOCOL,
        };
        assert_eq!(
            serde_json::to_string(&join).unwrap(),
            r#"{"guestName":"Bo","role":"spectator","playerId":"Bo","protocol":3}"#
        );
        let joined: Joined = serde_json::from_value(
            json!({"token": "t", "room": room_json(), "you": {"role": "player", "player": 0, "name": "Ann"}}),
        )
        .unwrap();
        assert_eq!(joined.you.player, Some(0));
        assert_eq!(joined.room.slots[0].round_trip_ms, Some(31));
    }

    #[test]
    fn content_identity_is_a_sha256_the_server_accepts() {
        let a = ContentIdentity::digest(ABI, [b"game".as_slice(), b"maps".as_slice()]);
        assert_eq!(a.sha256.len(), 64);
        assert!(
            a.sha256
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        );
        let b = ContentIdentity::digest(ABI, [b"gam".as_slice(), b"emaps".as_slice()]);
        assert_ne!(a, b, "parts are delimited");
    }

    #[test]
    fn uri_components_encode_like_javascript() {
        assert_eq!(encode_uri_component("a b/c?d=é"), "a%20b%2Fc%3Fd%3D%C3%A9");
        assert_eq!(encode_uri_component("A-z_0.!~*'()"), "A-z_0.!~*'()");
    }

    #[test]
    fn chat_text_matches_the_server_cleanup() {
        assert_eq!(chat_text("  hi\tthere\n "), Some("hi there".into()));
        assert_eq!(chat_text("\u{7}"), None);
        assert_eq!(chat_text(&"x".repeat(400)).unwrap().len(), 300);
        assert_eq!(chat_text(&"😀".repeat(200)).unwrap().chars().count(), 150);
    }
}
