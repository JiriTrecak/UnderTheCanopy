//! Effects (`effects/` of a package, one file each: layers of effect graphs, D113) and the
//! bindings that attach effects to ability events.
//!
//! Effects are presentation only: they never change simulation results.

mod rules;

use crate::{abilities::literal::trimmed_name, error::Error, id::Id, load::Element};
use serde::{Deserialize, Serialize};
use serde_with::skip_serializing_none;

/// A point, direction or rotation in effect space.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Vec3 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum LayerAnchor {
    Source,
    #[default]
    Target,
}

/// Where a layer's particles live as its emitter moves.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum Space {
    /// They move with it.
    #[default]
    Local,
    /// They stay where they are born as it moves on (a trail).
    World,
}

fn enabled() -> bool {
    true
}

/// A named effect: layers on a shared timeline of `duration_ticks`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Effect {
    /// Starts with `effect.`.
    pub id: Id,
    #[serde(deserialize_with = "trimmed_name")]
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub duration_ticks: u32,
    #[serde(default, rename = "loop")]
    pub looping: bool,
    /// Effect graphs (D113, docs/effect-graph.md): particle systems built from nodes,
    /// compiled by the cooker.
    #[serde(default)]
    pub layers: Vec<Layer>,
}

/// A layer: where and when it plays, and its graph.
#[skip_serializing_none]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Layer {
    /// Unique among the effect's layers.
    pub id: String,
    pub name: Option<String>,
    #[serde(default = "enabled")]
    pub enabled: bool,
    /// Ticks after the effect starts before this layer's clock starts.
    #[serde(default)]
    pub start_tick: u32,
    #[serde(default)]
    pub anchor: LayerAnchor,
    /// Particles move with the bound actor (default) rather than stay where it was.
    pub follow: Option<bool>,
    /// Metres from the anchor (y up).
    pub offset: Option<Vec3>,
    /// Plays as long as its cue lasts (a status, a finite binding's end) rather than the
    /// effect's duration.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub sustain: bool,
    /// `world`: the emitter moves through a still world, so particles stay where they are
    /// born as it moves on (a trail behind a walking unit); `local` (default): they move
    /// with it.
    #[serde(default, skip_serializing_if = "is_local")]
    pub space: Space,
    /// The emitter travels from the caster to the target.
    pub travel: Option<Travel>,
    pub graph: canopy_fx::Graph,
}

fn is_local(space: &Space) -> bool {
    *space == Space::Local
}

/// An emitter travelling from the caster to the target over `duration_ticks` (a
/// delivery's flight when the binding takes its duration from it), `arc_height` metres
/// high at the middle, or falling onto the target from `drop_height` metres above it; a
/// delivery in flight carries it where the missile is.
#[skip_serializing_none]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Travel {
    pub duration_ticks: u32,
    pub arc_height: Option<f64>,
    pub drop_height: Option<f64>,
}

impl Layer {
    /// The asset ids its renderers draw with.
    pub fn textures(&self) -> impl Iterator<Item = &str> {
        self.graph
            .nodes
            .iter()
            .filter_map(|n| match n.inputs.get("texture") {
                Some(canopy_fx::Value::Text(asset)) => Some(asset.as_str()),
                _ => None,
            })
    }

    /// The asset ids its Mesh nodes draw, with which of the asset's models.
    pub fn models(&self) -> impl Iterator<Item = (&str, u32)> {
        self.graph
            .nodes
            .iter()
            .filter(|n| n.kind == "mesh")
            .filter_map(|n| match n.inputs.get("model") {
                Some(canopy_fx::Value::Text(asset)) => {
                    let index = match n.inputs.get("index") {
                        Some(canopy_fx::Value::Number(i)) => (*i).max(1.0) as u32,
                        _ => 1,
                    };
                    Some((asset.as_str(), index))
                }
                _ => None,
            })
    }

    /// The sound events its Sound nodes play.
    pub fn sounds(&self) -> impl Iterator<Item = &str> {
        self.graph
            .nodes
            .iter()
            .filter(|n| n.kind == "sound")
            .filter_map(|n| match n.inputs.get("sound") {
                Some(canopy_fx::Value::Text(event)) => Some(event.as_str()),
                _ => None,
            })
    }
}

/// The ability event an effect plays on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum EffectEvent {
    SplitStarted,
    SplitEnded,
    Returned,
    Interval,
    Accepted,
    Released,
    Healed,
    Damaged,
    Cancelled,
    WaveStarted,
    Wave,
    Finished,
    Projectile,
    Impact,
    StatusApplied,
    Dispelled,
    Summoned,
    Drained,
    ManaRestored,
    Teleported,
    VisionCreated,
    CriticalStrike,
    Evaded,
    Cleaved,
    WeaponEnhanced,
    EnhancedHit,
    WeaponRelease,
    WeaponOrdered,
    WeaponOrderCancelled,
    Death,
    Kill,
    Resurrected,
    RevivalStarted,
    Revived,
    RevivalCancelled,
    Converted,
    Contained,
    ReleasedContained,
    Digested,
    Sacrificed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum BindingAnchor {
    Caster,
    Target,
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "camelCase")]
pub enum BindingLifetime {
    #[default]
    Finite,
    /// Lasts as long as the applied status; needs a target `statusApplied` binding.
    Status,
}

/// The literal `"delivery"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum FromDelivery {
    Delivery,
}

/// Plays an effect when an ability event happens.
#[skip_serializing_none]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EffectBinding {
    pub id: String,
    pub effect: Id,
    pub status_id: Option<String>,
    pub event: EffectEvent,
    pub anchor: BindingAnchor,
    #[serde(default)]
    pub lifetime: BindingLifetime,
    /// A travelling layer flies as long as the delivery does.
    pub duration_from: Option<FromDelivery>,
}

/// Parses every effect (sorted by id) and checks the format's rules.
pub(crate) fn read(elements: Vec<Element>, errors: &mut Vec<Error>) -> Option<Vec<Effect>> {
    let before = errors.len();
    let files: std::collections::BTreeMap<String, String> = elements
        .iter()
        .map(|e| (e.id.clone(), e.file.clone()))
        .collect();
    let effects: Vec<Effect> = elements
        .into_iter()
        .filter_map(|e| e.parse(errors))
        .collect();
    if errors.len() != before {
        return None;
    }
    rules::check(&effects, &files, errors);
    Some(effects)
}

/// Reads and checks the effects of `packages` together (the base game, then campaigns and
/// maps with effects of their own, D212): the cooker converts them into the one effect table
/// every match plays from, so a package's effects take ids of their own.
pub fn load_packages(packages: &[crate::package::Package]) -> Result<Vec<Effect>, crate::Errors> {
    let mut errors = Vec::new();
    let mut files = std::collections::BTreeMap::new();
    let elements = crate::load::elements(
        &crate::collections::EFFECTS,
        packages,
        &mut files,
        &mut errors,
    );
    match read(elements, &mut errors) {
        Some(effects) if errors.is_empty() => Ok(effects),
        _ => Err(crate::Errors(errors)),
    }
}
