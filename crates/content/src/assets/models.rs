//! The model index the cooker reads, built from asset folders ([`super::package`]): each
//! model's transform, capabilities and geometry.

use super::{AuthoringId, ResourceRef, package::AssetIndex};
use crate::abilities::literal::True;
use crate::{error::Error, game::Dimensions};
use serde::{Deserialize, Serialize};
use serde_with::skip_serializing_none;
use std::collections::BTreeSet;

/// An asset with geometry, as the cooker reads it.
#[skip_serializing_none]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PublishedModel {
    pub id: AuthoringId,
    pub transform: ModelTransform,
    /// Copy of `capabilities.groundContact.mode`.
    pub ground_contact: Option<GroundContactMode>,
    /// Giant overhanging foliage whose crown dissolves around units behind it.
    pub canopy: Option<True>,
    /// Absent when the asset declares none.
    pub capabilities: Option<Capabilities>,
    /// Published geometry paths, in resource order (levels of detail aside).
    pub geometry: Vec<String>,
    /// Scenery ids bound to this model.
    pub scenery: Vec<AuthoringId>,
    /// Hand-made levels of detail of the first geometry, finest first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lods: Vec<PublishedLod>,
    /// Textures its materials take from other assets, as pack entries.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub textures: Vec<PublishedTextures>,
}

/// A hand-made level of detail: its geometry's pack entry and when it is drawn.
#[skip_serializing_none]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PublishedLod {
    pub geometry: String,
    /// Drawn while the model covers less than this share of the view's height; without
    /// it, by its measured deviation like a cooked level.
    pub screen_size: Option<f64>,
}

/// A material's textures taken from another asset (`asset.json` `textures`).
#[skip_serializing_none]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PublishedTextures {
    /// The glTF material; absent, every material without a binding of its own.
    pub material: Option<String>,
    pub slots: TextureSlots,
}

/// An image per material texture slot. In `asset.json` each names a file of the binding's
/// asset by its stem (`albedo_2`); published, by its pack entry.
#[skip_serializing_none]
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TextureSlots {
    pub base_color: Option<String>,
    pub normal: Option<String>,
    pub metallic_roughness: Option<String>,
    pub occlusion: Option<String>,
    pub emissive: Option<String>,
    /// A layered rock's overlay mask (metallic, roughness, occlusion, blend height).
    pub overlay_mask: Option<String>,
}

impl TextureSlots {
    /// Every set slot as (its `asset.json` name, value).
    pub fn iter(&self) -> impl Iterator<Item = (&'static str, &String)> {
        [
            ("baseColor", &self.base_color),
            ("normal", &self.normal),
            ("metallicRoughness", &self.metallic_roughness),
            ("occlusion", &self.occlusion),
            ("emissive", &self.emissive),
            ("overlayMask", &self.overlay_mask),
        ]
        .into_iter()
        .filter_map(|(slot, value)| value.as_ref().map(|v| (slot, v)))
    }

    /// The same slots with each value replaced (`None` drops it).
    pub fn map(&self, f: impl Fn(&String) -> Option<String>) -> Self {
        Self {
            base_color: self.base_color.as_ref().and_then(&f),
            normal: self.normal.as_ref().and_then(&f),
            metallic_roughness: self.metallic_roughness.as_ref().and_then(&f),
            occlusion: self.occlusion.as_ref().and_then(&f),
            emissive: self.emissive.as_ref().and_then(&f),
            overlay_mask: self.overlay_mask.as_ref().and_then(&f),
        }
    }
}

/// The authored transform; placement scale and rotation apply outside it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModelTransform {
    pub scale: f64,
    pub pivot: [f64; 3],
    pub up: Up,
    pub forward: Forward,
}

impl ModelTransform {
    /// Unit scale, no pivot offset, Y up, facing +Z.
    pub fn identity() -> Self {
        Self {
            scale: 1.0,
            pivot: [0.0; 3],
            up: Up::Y,
            forward: Forward::PlusZ,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub enum Up {
    Y,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub enum Forward {
    #[serde(rename = "+Z")]
    PlusZ,
    #[serde(rename = "-Z")]
    MinusZ,
}

#[skip_serializing_none]
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Capabilities {
    pub dimensions: Option<Dimensions>,
    pub wind: Option<Wind>,
    pub team_color: Option<TeamColor>,
    pub animations: Option<Vec<Animation>>,
    pub sockets: Option<Vec<Attachment>>,
    pub blocker: Option<ModelBlocker>,
    pub vegetation_clearance: Option<f64>,
    pub canopy: Option<True>,
    pub ground_contact: Option<GroundContact>,
    pub walkable: Option<Walkable>,
    pub harvesting: Option<HarvestingCapability>,
    /// Per-material overrides of the model's own (glTF) materials: blending, faces, emissive
    /// pulse, texture scroll (D118).
    pub materials: Option<Vec<MaterialOverride>>,
}

/// How a material covers what is behind it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum MaterialBlend {
    /// Solid.
    Opaque,
    /// Alpha-tested at `alphaCutoff` (glTF `MASK`).
    Cutout,
    /// Alpha-blended over the scene (glTF `BLEND`).
    Alpha,
    /// Adds its colour × alpha to the scene, unlit: glow cards, light shafts.
    Additive,
    /// Multiplies the scene by its colour (faded to white by alpha), unlit: stains, shade.
    Modulate,
    /// A water drop (D227): the scene behind it seen through it as through a lens, the sky
    /// reflected at its rim; its colour tints what shows through, its emission glows.
    Drop,
}

/// One material's overrides, by its glTF material name. Unset fields keep the glTF's.
#[skip_serializing_none]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MaterialOverride {
    /// The glTF material's name.
    pub material: String,
    pub blend: Option<MaterialBlend>,
    /// Alpha below which a cutout material is cut, 0–1.
    pub alpha_cutoff: Option<f64>,
    pub double_sided: Option<bool>,
    /// Whether the material casts a shadow (blended materials never do).
    pub casts_shadow: Option<bool>,
    pub emissive_pulse: Option<EmissivePulse>,
    /// Texture lengths per second every texture of the material scrolls, along U and V.
    pub uv_scroll: Option<[f64; 2]>,
}

/// A looping change of a material's emission (an additive material's whole colour): its
/// strength runs from `min` to `max` and back over `period` seconds, along `curve` when
/// given (evenly spaced 0–1 values over one period, looped) or a sine.
#[skip_serializing_none]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EmissivePulse {
    /// Seconds per cycle.
    pub period: f64,
    pub min: f64,
    pub max: f64,
    /// 2–8 values 0–1 (0 is `min`, 1 `max`), evenly spaced over the period.
    pub curve: Option<Vec<f64>>,
    /// Every placement pulses in step; by default each starts at its own point.
    pub sync: Option<bool>,
}

/// Most values an [`EmissivePulse::curve`] holds.
pub const PULSE_CURVE_MAX: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum WindMode {
    Tree,
    Foliage,
    Grass,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Wind {
    pub mode: WindMode,
    pub strength: f64,
    pub speed: f64,
    pub stiffness: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum TeamColorMode {
    Material,
    Mask,
}

#[skip_serializing_none]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TeamColor {
    pub mode: TeamColorMode,
    /// Material slots that take the player colour.
    pub slots: Vec<String>,
    pub mask: Option<ResourceRef>,
}

#[skip_serializing_none]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Animation {
    pub semantic: AuthoringId,
    pub clip: String,
    #[serde(rename = "loop")]
    pub looping: bool,
    pub nominal_speed: Option<f64>,
    pub events: Vec<AnimationEvent>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AnimationEvent {
    pub name: AuthoringId,
    /// Seconds into the clip.
    pub time: f64,
}

/// A named attachment point on a model node.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Attachment {
    pub name: AuthoringId,
    pub node: String,
    pub offset: [f64; 3],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum ModelBlockerShape {
    Box,
    Ellipse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModelBlocker {
    pub shape: ModelBlockerShape,
    pub size: [f64; 2],
    pub offset: [f64; 2],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum GroundContactMode {
    Pivot,
    Terrain,
    Water,
    Free,
}

#[skip_serializing_none]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GroundContact {
    pub mode: GroundContactMode,
    pub underlay: Option<ResourceRef>,
    pub ambient_radius: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Walkable {
    pub surface: ResourceRef,
    pub connectors: Vec<Connector>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Connector {
    pub name: AuthoringId,
    pub position: [f64; 3],
    pub width: f64,
}

/// A harvestable model is replaced by `replacement` once felled.
#[skip_serializing_none]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HarvestingCapability {
    pub replacement: AuthoringId,
    pub definition: Option<AuthoringId>,
}

impl MaterialOverride {
    /// The rules of the numbers (the cooker checks the names against the glTF).
    pub fn check(&self) -> Result<(), String> {
        if let Some(c) = self.alpha_cutoff
            && !(c > 0.0 && c < 1.0)
        {
            return Err(format!("alphaCutoff {c} must be between 0 and 1"));
        }
        if let Some(scroll) = self.uv_scroll
            && scroll.iter().any(|v| !v.is_finite() || v.abs() > 100.0)
        {
            return Err("uvScroll must be finite, at most 100 per second".into());
        }
        if let Some(p) = &self.emissive_pulse {
            if !(p.period.is_finite() && p.period >= 0.05) {
                return Err(format!(
                    "emissivePulse.period {} must be at least 0.05 s",
                    p.period
                ));
            }
            if !(p.min.is_finite() && p.max.is_finite() && p.min >= 0.0 && p.max >= 0.0) {
                return Err("emissivePulse min and max must be 0 or more".into());
            }
            if let Some(curve) = &p.curve
                && (curve.len() < 2
                    || curve.len() > PULSE_CURVE_MAX
                    || curve.iter().any(|v| !(0.0..=1.0).contains(v)))
            {
                return Err(format!(
                    "emissivePulse.curve needs 2–{PULSE_CURVE_MAX} values from 0 to 1"
                ));
            }
        }
        Ok(())
    }
}

/// Model rules against the asset folders: every model is an asset with at least one geometry
/// file, its files are runtime files of assets, and its scenery ids are pieces of scenery.
pub fn validate(index: &AssetIndex, errors: &mut Vec<Error>) {
    let assets: BTreeSet<&str> = index.assets.iter().map(|a| a.id.as_str()).collect();
    let scenery: BTreeSet<&str> = index.scenery.iter().map(|s| s.id.as_str()).collect();
    let outputs: BTreeSet<String> = index
        .assets
        .iter()
        .flat_map(|a| a.runtime_files().map(|f| a.entry(f)))
        .collect();
    for model in &index.models {
        let location = model.id.to_string();
        let mut fail = |message: String| errors.push(Error::new("models", &location, message));
        if !assets.contains(model.id.as_str()) {
            fail("not an asset".into());
        }
        if model.geometry.is_empty() {
            fail("needs geometry".into());
        }
        for path in model
            .geometry
            .iter()
            .chain(model.lods.iter().map(|l| &l.geometry))
        {
            if !outputs.contains(path.as_str()) {
                fail(format!("geometry {path} is not a runtime file of an asset"));
            }
        }
        for (_, path) in model.textures.iter().flat_map(|t| t.slots.iter()) {
            if !outputs.contains(path.as_str()) {
                fail(format!("texture {path} is not a runtime file of an asset"));
            }
        }
        for id in &model.scenery {
            if !scenery.contains(id.as_str()) {
                fail(format!("unknown scenery {id}"));
            }
        }
        let mode = model
            .capabilities
            .as_ref()
            .and_then(|c| c.ground_contact.as_ref())
            .map(|g| g.mode);
        if model.ground_contact != mode {
            fail("groundContact must copy capabilities.groundContact.mode".into());
        }
        let canopy = model.capabilities.as_ref().and_then(|c| c.canopy);
        if model.canopy != canopy {
            fail("canopy must copy capabilities.canopy".into());
        }
        let overrides = model
            .capabilities
            .as_ref()
            .and_then(|c| c.materials.as_ref());
        let mut named = BTreeSet::new();
        for o in overrides.into_iter().flatten() {
            if let Err(message) = o.check() {
                fail(format!("material {:?}: {message}", o.material));
            }
            if !named.insert(o.material.as_str()) {
                fail(format!("material {:?} is overridden twice", o.material));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn material_overrides_check_their_numbers() {
        let parse = |value: serde_json::Value| -> MaterialOverride {
            serde_json::from_value(value).unwrap()
        };
        let good = parse(json!({"material": "glow", "blend": "additive",
            "emissivePulse": {"period": 1.5, "min": 0.2, "max": 2.0, "curve": [0.0, 1.0, 0.3]},
            "uvScroll": [0.0, -0.5]}));
        assert_eq!(good.check(), Ok(()));
        let pulse = |extra: serde_json::Value| {
            let mut p = json!({"period": 1.0, "min": 0.0, "max": 1.0});
            for (k, v) in extra.as_object().unwrap() {
                p[k] = v.clone();
            }
            json!({"material": "a", "emissivePulse": p})
        };
        for bad in [
            json!({"material": "a", "alphaCutoff": 1.0}),
            json!({"material": "a", "uvScroll": [0.0, 1000.0]}),
            pulse(json!({"period": 0.0})),
            pulse(json!({"min": -1.0})),
            pulse(json!({"curve": [0.5]})),
            pulse(json!({"curve": [0.5, 1.5]})),
        ] {
            assert!(parse(bad.clone()).check().is_err(), "{bad}");
        }
    }
}
