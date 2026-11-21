//! The map's own interface (D202, docs/scripting.md "Map interface"): what the script set
//! on interface nodes for each audience. The state is the script's word; the game applies
//! to its own player what reaches them each frame, and computes bindings from what that
//! player already sees, so live values cost the simulation nothing.

use super::sandbox::Scalar;
use serde::{Deserialize, Serialize};

/// Settings kept at once; the oldest go first.
pub const MAX_SETTINGS: usize = 512;
/// Characters of a node path.
pub const MAX_PATH: usize = 160;
/// Entries of a list (`UI.SetList`).
pub const MAX_ITEMS: usize = 64;

/// What a setting changes on its node.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Field {
    /// A layout shown or hidden (its path is the layout's name).
    Shown,
    /// A text key or plain words (an encoded message with arguments).
    Text,
    /// A bar's fill, 0 to 1.
    Value,
    /// An image asset.
    Image,
    Visible,
    Enabled,
    /// A `repeat` list's entries: a list of tables of child fields.
    List,
    /// A live value the game computes for its player (a table: `unit` + `stat`, `player`
    /// + `stock`, `timer`, `store`, `clock`).
    Bind,
}

/// One node setting for an audience.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Setting {
    pub path: String,
    pub field: Field,
    /// Zero-based players; empty: everyone.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub audience: Vec<u8>,
    pub value: Scalar,
}

impl Setting {
    pub fn reaches(&self, player: Option<u8>) -> bool {
        match player {
            None => self.audience.is_empty(),
            Some(p) => self.audience.is_empty() || self.audience.contains(&p),
        }
    }
}

/// The settings in the order made: for a node, field and player the latest that reaches
/// them holds.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MapUi {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub settings: Vec<Setting>,
}

impl MapUi {
    pub fn is_empty(&self) -> bool {
        self.settings.is_empty()
    }

    /// Adds a setting; earlier ones of the same node and field it fully covers go.
    pub fn set(&mut self, setting: Setting) {
        self.settings.retain(|s| {
            !(s.path == setting.path
                && s.field == setting.field
                && (setting.audience.is_empty()
                    || (!s.audience.is_empty()
                        && s.audience.iter().all(|p| setting.audience.contains(p)))))
        });
        self.settings.push(setting);
        let extra = self.settings.len().saturating_sub(MAX_SETTINGS);
        self.settings.drain(..extra);
    }

    /// The settings that hold for `player` (an observer: those for everyone), in order:
    /// one per node and field, the latest.
    pub fn for_player(&self, player: Option<u8>) -> Vec<&Setting> {
        let mut out: Vec<&Setting> = Vec::new();
        for s in self.settings.iter().filter(|s| s.reaches(player)) {
            out.retain(|o| !(o.path == s.path && o.field == s.field));
            out.push(s);
        }
        out
    }
}
