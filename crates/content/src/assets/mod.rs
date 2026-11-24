//! Assets: the folders packages keep them in ([`package`]: asset folders and placeable
//! scenery, the truth), and the indexes built from them for the cooker and the renderer:
//! the model index ([`models`]) and the landscape catalogue ([`landscape`]).

pub mod landscape;
pub mod models;
pub mod package;
pub mod scenery_look;

pub use scenery_look::{LightChange, LightFalloff, LightFlicker, SceneryEffect};

use crate::{Content, error::Error};
use serde::{Deserialize, Deserializer, Serialize};
use serde_with::skip_serializing_none;
use std::{collections::BTreeSet, fmt};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum SceneryCategory {
    Units,
    Foliage,
    Terrain,
    Water,
    Landmark,
    Resource,
    Other,
}

/// `prop` sits on dry land, `span` (bridges) and `ground` anywhere.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum SceneryType {
    Prop,
    Span,
    Ground,
}

/// Walkable deck of a bridge, in asset-local metres.
#[skip_serializing_none]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Deck {
    pub width: f64,
    pub depth: f64,
    pub height: f64,
    pub arch: f64,
    pub thickness: Option<f64>,
    pub rise: Option<f64>,
    /// Navigation level, 1–31.
    pub level: u32,
    pub connections: Option<DeckConnections>,
}

#[skip_serializing_none]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DeckConnections {
    pub start: Option<u32>,
    pub end: Option<u32>,
}

/// A point light a piece of scenery always gives (a torch, a lantern, a glowing pool).
/// `x, y, z` is its offset in model metres from the model's origin, or from `socket`,
/// turned and scaled with the placement ([`scenery_look`]).
#[skip_serializing_none]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Light {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    /// `#rrggbb`.
    pub color: String,
    /// 0 to 64: the light at its centre (`warcraft`: 1 lights a surface facing it as
    /// brightly as its own colour; `linear`), or its strength over the distance squared
    /// (`physical`).
    pub intensity: f64,
    /// Metres, above 0 and at most 48 (times the placement's scale): where it reaches
    /// nothing.
    pub range: f64,
    /// How it fades with distance: `warcraft` (the default, Warcraft III's tight pools
    /// in display values, D121), `linear` (broad, soft pools in light) or `physical`
    /// (the spells' windowed inverse square).
    pub falloff: Option<LightFalloff>,
    /// A model socket (or node) the offset starts from.
    pub socket: Option<String>,
    pub flicker: Option<LightFlicker>,
}

/// Ground-plane collision in asset-local metres, independent of the visual mesh.
#[skip_serializing_none]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Blocker {
    pub width: f64,
    pub depth: f64,
    pub shape: Option<BlockerShape>,
    pub x: Option<f64>,
    pub z: Option<f64>,
    pub yaw: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum BlockerShape {
    Ellipse,
}

/// A file of an asset by role and 1-based index.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ResourceRef {
    pub role: FileRole,
    /// 1–1024.
    pub index: u32,
}

/// What a file of an asset is for; its file name spells it in snake case
/// ([`package::AssetFile::name`]).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum FileRole {
    Geometry,
    Source,
    Recipe,
    Build,
    Image,
    Albedo,
    Normal,
    Roughness,
    Metalness,
    Occlusion,
    Height,
    Opacity,
    TeamMask,
    Emissive,
    Wind,
    Animation,
    Collision,
    Walkable,
    Preview,
    Reference,
    Data,
    Grading,
    Audio,
    Generation,
}

impl FileRole {
    /// The role as file names spell it (`team_mask`).
    pub fn name(self) -> String {
        serde_json::to_value(self)
            .ok()
            .and_then(|v| v.as_str().map(str::to_string))
            .unwrap_or_default()
    }
}

/// An authoring asset id (`authoringId`): `[a-zA-Z0-9][a-zA-Z0-9._-]*`, 1–160 characters.
/// Looser than [`crate::Id`]: asset and scenery ids may use capitals and `_`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(transparent)]
pub struct AuthoringId(String);

impl AuthoringId {
    pub fn new(text: impl Into<String>) -> Result<Self, String> {
        let text = text.into();
        let bytes = text.as_bytes();
        let valid = !bytes.is_empty()
            && bytes.len() <= 160
            && bytes[0].is_ascii_alphanumeric()
            && bytes
                .iter()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'));
        if valid {
            Ok(Self(text))
        } else {
            Err(format!("invalid asset id {text:?}"))
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl<'de> Deserialize<'de> for AuthoringId {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Self::new(String::deserialize(deserializer)?).map_err(serde::de::Error::custom)
    }
}

impl fmt::Display for AuthoringId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::borrow::Borrow<str> for AuthoringId {
    fn borrow(&self) -> &str {
        &self.0
    }
}

impl PartialEq<str> for AuthoringId {
    fn eq(&self, other: &str) -> bool {
        self.0 == other
    }
}

/// Whether loading checks that an asset's files exist on disk. A packaged game
/// ships the cooked pack instead of them, so it skips that check (the cooker
/// verified the files when it built the pack).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Files {
    Check,
    Skip,
}

/// Image file formats an asset's runtime images come in.
pub const IMAGE_FORMATS: [&str; 4] = ["png", "jpg", "jpeg", "webp"];

/// A sound file format the game plays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AudioFormat {
    pub extension: &'static str,
    /// Kept compressed and decoded while it plays (music and voice, D97); otherwise cooked
    /// to PCM once.
    pub streamed: bool,
}

/// Every sound file format the game plays, the preferred first.
pub const AUDIO_FORMATS: [AudioFormat; 3] = [
    AudioFormat {
        extension: "wav",
        streamed: false,
    },
    AudioFormat {
        extension: "mp3",
        streamed: true,
    },
    AudioFormat {
        extension: "ogg",
        streamed: true,
    },
];

/// The sound format of files with `extension` (lowercase), if the game plays it.
pub fn audio_format(extension: &str) -> Option<AudioFormat> {
    AUDIO_FORMATS.into_iter().find(|f| f.extension == extension)
}

/// Asset rules that need the whole content: the landscape catalogue's references, render
/// assets placed as scenery name a piece of scenery, and what scenery shows besides its
/// model (lights in range, effects that exist).
pub fn validate(content: &Content, errors: &mut Vec<Error>) {
    landscape::validate(
        &content.landscape,
        &content.assets,
        &content.scenery,
        &content.render_assets,
        &content.definitions,
        errors,
    );
    for asset in &content.render_assets {
        if let Some(id) = &asset.scenery_asset
            && content.scenery_definition(id).is_none()
        {
            errors.push(Error::new(
                "assets",
                asset.id.as_str(),
                format!("unknown sceneryAsset {id}"),
            ));
        }
    }
    let effects: BTreeSet<&str> = content.effects.iter().map(|e| e.id.as_str()).collect();
    let known = |id: &str| effects.contains(id);
    for entry in &content.scenery {
        let at = entry.id.as_str();
        let mut found = Vec::new();
        if let Some(light) = &entry.light {
            found.extend(scenery_look::light_problems(light, "light"));
        }
        if let Some(list) = &entry.effects {
            found.extend(scenery_look::effect_problems(list, "effects", Some(&known)));
        }
        errors.extend(found.into_iter().map(|m| Error::new("scenery", at, m)));
    }
}

impl schemars::JsonSchema for AuthoringId {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "AuthoringId".into()
    }

    fn json_schema(generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
        let _ = &generator;
        schemars::json_schema!({"type": "string", "format": "canopy-id"})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn authoring_ids_follow_the_authoring_grammar() {
        for text in [
            "asset.models.a",
            "Synty_Rock-01",
            "9lives",
            "water.clear_forest",
        ] {
            assert!(AuthoringId::new(text).is_ok(), "{text}");
        }
        for text in ["", ".a", "-a", "a b", "a/b", &"a".repeat(161)] {
            assert!(AuthoringId::new(text).is_err(), "{text}");
        }
    }
}
