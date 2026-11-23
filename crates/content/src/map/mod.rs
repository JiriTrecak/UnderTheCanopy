//! Authored maps: map packages (`<id>.utcm`, [`package`]) in the base package's `maps/`.
//!
//! In memory a map is one [`UtcMap`]: the old single-document format (version 3), which
//! tests and tools also build as JSON ([`UtcMap::parse`], grids as base64). Reading checks
//! exactly what the old game's `readUtcMap` checked and returns the same normalised value;
//! [`validate`] applies the map rules that need the content. Rules that need navigation
//! geometry or the terrain projection belong to the simulation.
//!
//! Terrain grids hold raw samples ([`grid::Grid`]); [`TerrainData::decode`] and the
//! per-grid helpers turn them into typed buffers.

mod authoring;
pub mod bases;
pub mod blocks;
mod camera;
mod check;
pub mod curves;
pub mod grid;
mod library;
pub mod look;
mod mission;
pub mod outline;
pub mod package;
pub mod paint;
pub mod patch;
pub mod players;
pub mod ramp;
pub mod shape;
pub mod slope;
mod stamp;
mod validate;

pub use authoring::{
    AuthoredObject, DRY_WATER_HEIGHT, DecodedPaint, DecodedTerrain, Detail, GridError, HEIGHT_MAX,
    HEIGHT_MIN, HeightMode, MAX_DETAILS, PaintLayer, SavedScene, TerrainData, TextureGrid,
    TextureLayout, WaterFlow, decode_base64, decode_floats,
};
pub use camera::{
    CAMERA_DISTANCE, CAMERA_FOV, CAMERA_HEIGHT, CAMERA_PITCH, CAMERA_ROLL, MapCamera,
};
pub use library::{MAP_GROUPS, MAPS_FOLDER, MapFile, folder, library};
pub use mission::{
    MAX_CHOICES, MAX_OPTIONS, MAX_STATS, MapOption, MapStat, Mission, Objective, OptionChoice,
    Region, Victory, option_id,
};
pub use patch::Patch;
pub use players::{
    Behaviour, COLOR_NAMES, Grow, MissionPlayer, PlayerAi, PlayerColor, SkirmishLimits, Team,
    WaveLine, WaveSource, WaveTarget, WaveUnit,
};
pub use stamp::{SourceTransform, Stamp, StampVariant, Walk, WalkConnections, WalkMesh};
pub use validate::validate;

use crate::{
    error::{Error, Errors},
    placement::{Camp, Placement},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use serde_with::skip_serializing_none;

/// The `.utcmap` format version this reader accepts.
pub const UTCMAP_VERSION: u32 = 3;
/// Name of a map whose document has no (or a blank) name.
pub const DEFAULT_MAP_NAME: &str = "Untitled";
/// The smallest and largest cells per side a map may have.
pub const MAP_SIZE_RANGE: std::ops::RangeInclusive<u32> = 128..=MAX_MAP_SIZE;
/// The largest map: 2048 cells per side (D117).
pub const MAX_MAP_SIZE: u32 = 2048;

/// Whether a map may have `size` cells per side: a multiple of the renderer's 32-cell
/// terrain chunks (so of the 4-cell blocks too), 128 to [`MAX_MAP_SIZE`].
pub fn valid_size(size: u32) -> bool {
    size.is_multiple_of(32) && MAP_SIZE_RANGE.contains(&size)
}
/// Visible, non-playable border around the playable cells, in cells per side.
pub const MAP_HALO: u32 = 16;
/// The biome of a map that names none, and of new maps: the base game's one biome (D170,
/// the Enchanted Forest since D194).
pub const DEFAULT_BIOME: &str = "enchanted-forest";
/// The base game's biomes (D194: one), the fallbacks of tools that need one and all the
/// editor's biome pickers offer. A map may name any biome of its packages'
/// `landscape/biomes/` ([`crate::Content::biomes`], checked by the map validation): Wood
/// Grave stays for the maps made in it and as the Enchanted Forest's base.
pub const BIOMES: [&str; 1] = [DEFAULT_BIOME];

/// A number that must equal `N` (format and section versions).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Version<const N: u32>;

impl<const N: u32> Serialize for Version<N> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_u32(N)
    }
}

impl<'de, const N: u32> Deserialize<'de> for Version<N> {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = Value::deserialize(deserializer)?;
        if value.as_f64() == Some(f64::from(N)) {
            Ok(Self)
        } else {
            Err(serde::de::Error::custom(format!(
                "expected {N}, got {value}"
            )))
        }
    }
}

/// A value the format still accepts in any form but no longer reads; dropped on load.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Retired;

impl<'de> Deserialize<'de> for Retired {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        serde::de::IgnoredAny::deserialize(deserializer).map(|_| Self)
    }
}

/// Terrain knowledge at match start; never grants current sight of enemies.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum Exploration {
    Explored,
    Hidden,
}

/// Where a player's fort stands. `x`/`z` are navigation cells on half-cell steps.
#[skip_serializing_none]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlayerStart {
    /// 1 to 32 ([`crate::placement::MAX_PLAYERS`]).
    pub player: u8,
    pub x: f64,
    pub z: f64,
    /// Degrees: 0, 90, 180 or 270.
    pub rotation: Option<u32>,
    /// Starting setup id (`rules.startingSetup` or a race's setup); any when empty.
    #[serde(default)]
    pub setup: String,
    /// Placement id of the fort whose loss defeats the player; empty when its setup has
    /// no fort (a start of only units, D198).
    #[serde(default)]
    pub main_fort: String,
    /// The lobby team (1 to 4) this seat plays on, locked; the lobby's choice when absent
    /// (D198).
    pub team: Option<u8>,
}

impl PlayerStart {
    /// `player.N`, the owner of this start's placements.
    pub fn owner(&self) -> crate::placement::Owner {
        crate::placement::Owner::Player(self.player.saturating_sub(1))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum WeatherKind {
    Clear,
    Rain,
    Snow,
    Spores,
    /// Fireflies drifting low over the ground (D92).
    EnchantedForest,
}

/// Unknown keys are dropped, as the old parser's non-strict schema does.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WeatherConditions {
    pub kind: WeatherKind,
}

/// The only environment values a map owns; its look comes from the biome. Unknown keys are
/// dropped, as the old parser's non-strict schema does.
#[skip_serializing_none]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct EnvironmentConditions {
    /// 0 to 24.
    pub hour: f64,
    pub playing: bool,
    pub weather: Option<WeatherConditions>,
    /// Minutes of match time a whole day takes while time passes ([`DAY_MINUTES`] when
    /// absent): a mission that turns slowly from dusk to night sets a long day.
    pub day_minutes: Option<f64>,
    /// The atmosphere the map is seen in (`atmosphere.<name>`, D118); its biome's
    /// default when absent.
    pub atmosphere: Option<String>,
    /// The water its water takes (`water.<name>`, a profile of `landscape/water/`: still
    /// pond, breezy lake, D171); its biome's when absent.
    pub water: Option<String>,
    /// Fog fields over the atmosphere's (`max: 0` turns a fog off).
    pub fog: Option<look::MapFog>,
}

/// Minutes of match time per day when a map does not say (the old game's ten).
pub const DAY_MINUTES: f64 = 10.0;
/// The longest day a map may set: a whole day lasts at most a full real day.
pub const MAX_DAY_MINUTES: f64 = 1440.0;

impl EnvironmentConditions {
    /// Minutes of match time per day.
    pub fn day_minutes(&self) -> f64 {
        self.day_minutes.unwrap_or(DAY_MINUTES)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum DecalKind {
    LeafLitter,
    TinyFlowers,
    Pebbles,
    RootRot,
    MyceliumBed,
}

/// A painted ground detail; world units, rotation in degrees. Unknown keys are accepted and
/// dropped (the old parser passes them through, but nothing reads them).
#[skip_serializing_none]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Decal {
    pub locked: Option<bool>,
    pub id: String,
    pub kind: DecalKind,
    pub x: f64,
    pub z: f64,
    pub size: f64,
    pub rotation: f64,
    pub opacity: f64,
}

/// Saved landscape appearance. Generator inputs (`strokes`, `cover`, rivers, imported
/// terrain) never belong in a saved map.
#[skip_serializing_none]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Landscape {
    pub environment: EnvironmentConditions,
    /// The ground drawn as an Unreal-style landscape (docs/renderer.md, the lighting model, D182):
    /// a landscape asset's id. Without it the blocks' terrain is drawn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ground: Option<String>,
    pub decals: Option<Vec<Decal>>,
    /// Retired per-map water appearance: accepted in any form, always `None` after load.
    #[serde(default, skip_serializing)]
    pub water: Option<Retired>,
}

fn default_name() -> String {
    DEFAULT_MAP_NAME.into()
}

fn is_false(value: &bool) -> bool {
    !value
}

/// A map, normalised as the old parser returns it.
#[skip_serializing_none]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UtcMap {
    pub v: Version<UTCMAP_VERSION>,
    /// Cells per side ([`valid_size`]).
    pub size: u32,
    /// Trimmed; [`DEFAULT_MAP_NAME`] when absent or blank.
    #[serde(default = "default_name")]
    pub name: String,
    /// A biome of the map's packages (`landscape/biomes/<id>.json`); see [`UtcMap::biome`].
    pub biome: Option<String>,
    /// Trimmed; `None` when blank.
    pub description: Option<String>,
    /// Music events, shuffled, played in a match on the map over the player's race's
    /// (D97).
    pub music: Option<Vec<crate::Id>>,
    pub mission: Option<Mission>,
    /// Local, fully revealed testbed: authored entities only, no opponents or victory rules.
    #[serde(default, skip_serializing_if = "is_false")]
    pub sandbox: bool,
    pub initial_exploration: Option<Exploration>,
    /// Placed catalogue assets.
    #[serde(default)]
    pub stamps: Vec<Stamp>,
    /// The map's bases (D167), each a hall spot and its fruit. Loading adds each main
    /// base's start to `player_starts` and every base's fruit site to `entities`
    /// ([`UtcMap::expand_bases`]); [`UtcMap::authored`] takes them out again.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bases: Vec<bases::Base>,
    /// Starts without a base: older maps' and tests' (D167 moved the maps' starts into
    /// `bases`). After loading, also every main base's start.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub player_starts: Vec<PlayerStart>,
    pub entities: Vec<Placement>,
    pub camps: Vec<Camp>,
    pub landscape: Option<Landscape>,
    /// The part of the map play happens in, when it is not the whole map: the cells
    /// around it are scenery (Warcraft III's map margins), seen but never entered.
    pub playable: Option<Playable>,
    /// Committed terrain and placed objects.
    pub authoring: SavedScene,
}

/// A rectangle of cells: `x`, `z` its first cell, `width` and `height` cells across.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Playable {
    pub x: u32,
    pub z: u32,
    pub width: u32,
    pub height: u32,
}

impl Playable {
    /// Whether world (`x`, `z`) lies inside.
    pub fn contains(&self, x: f64, z: f64) -> bool {
        x >= f64::from(self.x)
            && z >= f64::from(self.z)
            && x < f64::from(self.x + self.width)
            && z < f64::from(self.z + self.height)
    }
}

impl UtcMap {
    /// Parses and checks a map document (the JSON form); `file` labels the errors.
    pub fn parse(json: &[u8], file: &str) -> Result<Self, Errors> {
        let value: Value = serde_json::from_slice(json)
            .map_err(|error| Errors(vec![Error::new(file, "", error.to_string())]))?;
        Self::from_value(value, file)
    }

    /// Checks an already parsed JSON document.
    pub fn from_value(mut value: Value, file: &str) -> Result<Self, Errors> {
        let mut errors = Vec::new();
        check::raw(&mut value, file, &mut errors);
        let mut map = match crate::error::parse::<Self>(value, file, "") {
            Ok(map) => map,
            Err(error) => {
                errors.push(error);
                return Err(Errors(errors));
            }
        };
        check::bases(&map, file, &mut errors);
        map.expand_bases();
        check::document(&map, file, &mut errors);
        if errors.is_empty() {
            Ok(map.normalised())
        } else {
            Err(Errors(errors))
        }
    }

    /// The old parser's output: trimmed texts, no default stamp scale, no retired fields.
    pub(crate) fn normalised(mut self) -> Self {
        let name = check::js_trim(&self.name);
        self.name = if name.is_empty() {
            DEFAULT_MAP_NAME.into()
        } else {
            name.into()
        };
        self.description = self
            .description
            .as_deref()
            .map(check::js_trim)
            .filter(|d| !d.is_empty())
            .map(Into::into);
        for stamp in &mut self.stamps {
            if stamp.scale == Some(1.0) {
                stamp.scale = None;
            }
        }
        if let Some(landscape) = &mut self.landscape {
            landscape.water = None;
        }
        self
    }

    /// Skirmishes start surveyed, maps of their own playing by skirmish rules too (D198);
    /// campaign missions keep discovery unless overridden.
    pub fn exploration(&self) -> Exploration {
        let mission = self
            .mission
            .as_ref()
            .is_some_and(|m| m.victory != Some(Victory::Skirmish));
        self.initial_exploration.unwrap_or(if mission {
            Exploration::Hidden
        } else {
            Exploration::Explored
        })
    }

    /// The biome id; [`DEFAULT_BIOME`] when the map names none.
    pub fn biome(&self) -> &str {
        self.biome.as_deref().unwrap_or(DEFAULT_BIOME)
    }

    /// The playable rectangle: [`UtcMap::playable`], or the whole map.
    pub fn playable_area(&self) -> Playable {
        self.playable.unwrap_or(Playable {
            x: 0,
            z: 0,
            width: self.size,
            height: self.size,
        })
    }

    /// Adds what the bases make (D167): each main base's player start, after the starts
    /// without one, and each base's fruit site after the entities. Done once by loading;
    /// a base whose start or fruit is already there adds nothing.
    pub fn expand_bases(&mut self) {
        for base in &self.bases {
            if let Some(start) = base.start()
                && !self.player_starts.iter().any(|s| s.player == start.player)
            {
                self.player_starts.push(start);
            }
            if !self.entities.iter().any(|e| e.id == base.id) {
                self.entities.push(base.fruit_placement());
            }
        }
        self.player_starts.sort_by_key(|s| s.player);
    }

    /// The map as authored: without the starts and fruit sites its bases make (D167).
    pub fn authored(&self) -> Self {
        let mut map = self.clone();
        let made_start = |s: &PlayerStart| {
            self.bases
                .iter()
                .any(|b| b.start().is_some_and(|start| start.player == s.player))
        };
        map.player_starts.retain(|s| !made_start(s));
        map.entities.retain(|e| self.base_of(&e.id).is_none());
        map
    }

    /// The base whose fruit site is placement `id`, if any (D167).
    pub fn base_of(&self, id: &str) -> Option<&bases::Base> {
        self.bases.iter().find(|b| b.id == id)
    }

    pub fn player_start(&self, player: u8) -> Option<&PlayerStart> {
        self.player_starts.iter().find(|s| s.player == player)
    }
}

impl schemars::JsonSchema for Retired {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "Retired".into()
    }

    fn json_schema(generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
        let _ = &generator;
        schemars::json_schema!({"description": "no longer read"})
    }
}

impl<const N: u32> schemars::JsonSchema for Version<N> {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        format!("Version{N}").into()
    }

    fn json_schema(generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
        let _ = &generator;
        schemars::json_schema!({"const": N})
    }
}
