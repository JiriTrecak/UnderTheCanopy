//! Scatter sets (D164): named lists of scenery the editor's Scatter brush lays at a
//! density instead of one by one, `landscape/scatter/<name>.json`, id `scatter.<name>`.
//!
//! A set is ground cover: clover, moss, ferns, pebbles, pieces standing on the ground.
//! What the brush lays is ordinary scenery: the set only says what to pick from, how
//! often, and how near the pieces may lie.

use crate::assets::package::SceneryDefinition;
use crate::error::Error;
use crate::package::Collection;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Where scatter sets live in a package.
pub const SCATTER: Collection = Collection::files("landscape/scatter");

/// The scale a set lays its pieces at when it names none: the pieces' allowed range.
pub const SCALE: [f64; 2] = [0.7, 1.3];

/// One scatter set.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ScatterSet {
    /// `scatter.<name>`.
    pub id: String,
    /// What the brush's picker calls it.
    pub name: String,
    /// The scenery it lays, each as often as its weight against the others'.
    pub pieces: Vec<ScatterPiece>,
    /// The scale each piece is laid at, picked between the two (default 0.7–1.3); a
    /// piece with its own `scale` takes that instead.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scale: Option<[f64; 2]>,
    /// Lays on closed ground too (rock, the frame's tops), never on water or the void:
    /// a set for decorating what nobody walks on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_closed: Option<bool>,
}

/// One piece of a set.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ScatterPiece {
    /// A scenery id.
    pub scenery: String,
    /// How often it is picked against the set's others (default 1).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weight: Option<f64>,
    /// How far, in metres at scale 1, other pieces keep from its middle (default: half
    /// the widest side of its largest blocker, or 1 m without any).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub radius: Option<f64>,
    /// The scale this piece is laid at, picked between the two, in place of the set's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scale: Option<[f64; 2]>,
}

impl ScatterPiece {
    pub fn weight(&self) -> f64 {
        self.weight.unwrap_or(1.0)
    }

    /// The scale range it is laid at in `set`: its own, or the set's.
    pub fn scale_in(&self, set: &ScatterSet) -> [f64; 2] {
        self.scale.unwrap_or(set.scale())
    }
}

impl ScatterSet {
    /// The scale range it lays its pieces at.
    pub fn scale(&self) -> [f64; 2] {
        self.scale.unwrap_or(SCALE)
    }

    /// Whether it lays on closed ground too.
    pub fn on_closed(&self) -> bool {
        self.on_closed.unwrap_or(false)
    }
}

/// How far a piece of `scenery` keeps others from its middle at scale 1, metres: half
/// the widest side of its largest blocker (where a blocker lies off the origin, as a
/// frond's does, the piece's own size, not how far it reaches), or 1 m without any.
pub fn reach(scenery: &SceneryDefinition) -> f64 {
    let reach = scenery
        .blocker
        .iter()
        .chain(scenery.blockers.iter().flatten())
        .map(|b| b.width.max(b.depth) / 2.0)
        .fold(0.0f64, f64::max);
    if reach > 0.0 { reach } else { 1.0 }
}

/// The scatter sets of `packages`, checked against the scenery, by id.
pub(crate) fn read(
    packages: &[crate::package::Package],
    scenery: &[SceneryDefinition],
    files: &mut BTreeMap<String, String>,
    errors: &mut Vec<Error>,
) -> BTreeMap<String, ScatterSet> {
    let by_id: BTreeMap<&str, &SceneryDefinition> =
        scenery.iter().map(|s| (s.id.as_str(), s)).collect();
    let mut out = BTreeMap::new();
    for element in crate::load::elements(&SCATTER, packages, files, errors) {
        let file = element.file.clone();
        let Some(set) = element.parse::<ScatterSet>(errors) else {
            continue;
        };
        for (at, message) in problems(&set, &by_id) {
            errors.push(Error::new(&file, at, message));
        }
        out.insert(set.id.clone(), set);
    }
    out
}

/// What is wrong with `set`, by field.
fn problems(
    set: &ScatterSet,
    scenery: &BTreeMap<&str, &SceneryDefinition>,
) -> Vec<(String, String)> {
    let mut found = Vec::new();
    if !set.id.starts_with("scatter.") {
        found.push(("id".into(), "must be scatter.<name>".into()));
    }
    if set.pieces.is_empty() {
        found.push(("pieces".into(), "a set needs at least one piece".into()));
    }
    let sane =
        |[low, high]: [f64; 2]| (0.05..=100.0).contains(&low) && (low..=100.0).contains(&high);
    if !sane(set.scale()) {
        found.push((
            "scale".into(),
            "two scales from 0.05 to 100, the smaller first".into(),
        ));
    }
    for (i, piece) in set.pieces.iter().enumerate() {
        let at = |field: &str| format!("pieces[{i}].{field}");
        if !scenery.contains_key(piece.scenery.as_str()) {
            found.push((at("scenery"), format!("unknown scenery {}", piece.scenery)));
        }
        if !(piece.weight() > 0.0 && piece.weight().is_finite()) {
            found.push((at("weight"), "a weight above 0".into()));
        }
        if piece.radius.is_some_and(|r| !(r > 0.0 && r <= 64.0)) {
            found.push((at("radius"), "a radius above 0, at most 64 m".into()));
        }
        if piece.scale.is_some_and(|s| !sane(s)) {
            found.push((
                at("scale"),
                "two scales from 0.05 to 100, the smaller first".into(),
            ));
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scenery(id: &str, kind: &str, blockers: serde_json::Value) -> SceneryDefinition {
        let mut value = serde_json::json!({
            "id": id, "name": id, "category": "foliage", "type": kind, "model": "asset.m",
        });
        if !blockers.is_null() {
            value["blockers"] = blockers;
        }
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn a_set_is_checked_against_the_scenery() {
        let clover = scenery(
            "scenery.clover",
            "prop",
            serde_json::json!([{"width": 2.0, "depth": 1.0, "x": 0.5}]),
        );
        let pebble = scenery("scenery.pebble", "prop", serde_json::Value::Null);
        assert_eq!(reach(&clover), 1.0);
        assert_eq!(reach(&pebble), 1.0);
        let by_id: BTreeMap<&str, &SceneryDefinition> =
            [("scenery.clover", &clover), ("scenery.pebble", &pebble)].into();
        let set = |pieces: serde_json::Value| -> ScatterSet {
            serde_json::from_value(serde_json::json!({
                "id": "scatter.test", "name": "Test", "pieces": pieces,
            }))
            .unwrap()
        };
        let good = set(serde_json::json!([{"scenery": "scenery.clover", "weight": 2}]));
        assert!(problems(&good, &by_id).is_empty());
        let bad = set(serde_json::json!([
            {"scenery": "scenery.clover"}, {"scenery": "scenery.pebble", "weight": 0},
            {"scenery": "scenery.nope"}, {"scenery": "scenery.clover", "scale": [2.0, 1.0]}
        ]));
        let found = problems(&bad, &by_id);
        assert_eq!(found.len(), 3, "{found:?}");
        assert_eq!(found[2].0, "pieces[3].scale");
        // A piece's own scale replaces the set's for it alone.
        let own = set(serde_json::json!([
            {"scenery": "scenery.clover", "scale": [2.0, 3.0]}, {"scenery": "scenery.pebble"}
        ]));
        assert!(problems(&own, &by_id).is_empty());
        assert_eq!(own.pieces[0].scale_in(&own), [2.0, 3.0]);
        assert_eq!(own.pieces[1].scale_in(&own), SCALE);
    }
}
