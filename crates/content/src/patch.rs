//! Patch recipes (D169): what a map's patch (`map::patch`) makes inside its outline,
//! `landscape/patches/<name>.json`, id `patch.<name>`.
//!
//! A recipe is **bands** by the distance from the patch's edge inwards, in metres: each
//! lays its pieces (scenery, or a scatter set's) at a cover between `from` and `to`, its
//! ends blending softly into the next band's, so a patch is light at its edge and fuller
//! and bigger towards its core, and a small patch never reaches its core band. **Ground**
//! bands lay the biome's ground details (D133: soft stains, moss) the same way, the
//! patch's soft ground. `wander` jitters the distance so the bands' borders wander, and
//! `fade` thins everything out to nothing at the very edge.

use crate::assets::package::SceneryDefinition;
use crate::error::Error;
use crate::package::Collection;
use crate::scatter::{ScatterPiece, ScatterSet};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Where patch recipes live in a package.
pub const PATCHES: Collection = Collection::files("landscape/patches");

/// Metres a band's ends blend over when it says nothing.
pub const BLEND: f64 = 4.0;
/// Metres the bands' borders wander when the recipe says nothing.
pub const WANDER: f64 = 3.0;
/// Metres everything thins out over at the edge when the recipe says nothing.
pub const FADE: f64 = 2.0;

/// One patch recipe.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PatchRecipe {
    /// `patch.<name>`.
    pub id: String,
    /// What the Patch tool's picker calls it.
    pub name: String,
    /// The pieces it lays, by distance from the edge.
    pub bands: Vec<Band>,
    /// The biome's ground details it lays under itself, by distance from the edge.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ground: Vec<GroundBand>,
    /// A soil it paints under itself, cell by cell, from a depth in; the soil's own fade
    /// (the biome's) carries it softly out to the edge.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub soil: Option<Soil>,
    /// How far, in metres, the bands' borders wander in and out (default 3).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wander: Option<f64>,
    /// Over how many metres from the edge everything thins out to nothing (default 2).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fade: Option<f64>,
}

/// Pieces laid between two distances from the edge.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Band {
    /// Metres in from the edge where it begins.
    #[serde(default)]
    pub from: f64,
    /// Metres in from the edge where it ends (none: all the way in).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<f64>,
    /// Over how many metres each end blends in (default 4).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blend: Option<f64>,
    /// Its scenery, each as often as its weight against the others'.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pieces: Vec<ScatterPiece>,
    /// Or a scatter set's pieces (`scatter.<name>`), with the set's own scale unless the
    /// band names one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub set: Option<String>,
    /// How much of the ground its pieces' footprints cover where it is whole, 0–1.
    pub cover: f64,
    /// The scale its pieces are laid at (default the set's, else 0.7–1.3).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scale: Option<[f64; 2]>,
    /// 0–1: how much the scale follows the depth into the band (small at its start, large
    /// at its end) rather than chance.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grow: Option<f64>,
    /// 0–1: how much its pieces gather in clumps, with clearings between.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clump: Option<f64>,
    /// Metres: neighbours within about this share one kind of piece (none: each its own).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub groups: Option<f64>,
}

/// Ground details laid between two distances from the edge.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GroundBand {
    /// The detail set (one of the map's biome's `details`); a biome without it lays none.
    pub set: String,
    /// The set's group whose pieces it lays, mixed.
    pub group: String,
    #[serde(default)]
    pub from: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blend: Option<f64>,
    /// How much of the ground the details cover where it is whole, 0–1 (they may lie
    /// over each other: stains are soft).
    pub cover: f64,
    /// Their size against the pieces' own range, 0 the smallest to 1 the largest
    /// (default [0, 1]); details near the edge lie smaller.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<[f64; 2]>,
}

/// The soil a patch paints.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Soil {
    /// A ground texture of the map's biome (its layer's `albedo`, `asset.terrain.<name>`);
    /// a biome without it paints none.
    pub texture: String,
    /// Metres in from the edge where the painted cells begin (the depth wanders as the
    /// bands' does).
    #[serde(default)]
    pub from: f64,
}

/// A distance window: where a band is whole, and how softly it ends.
pub trait Window {
    fn from(&self) -> f64;
    fn to(&self) -> Option<f64>;
    fn blend(&self) -> Option<f64>;

    /// How whole it is at `d` metres from the edge, 0–1: smooth over `blend` at each end.
    fn weight(&self, d: f64) -> f64 {
        let half = self.blend().unwrap_or(BLEND).max(0.0) * 0.5;
        let rise = |edge: f64| {
            if half <= 0.0 {
                if d >= edge { 1.0 } else { 0.0 }
            } else {
                smoothstep(edge - half, edge + half, d)
            }
        };
        let start = if self.from() <= 0.0 {
            1.0
        } else {
            rise(self.from())
        };
        let end = self.to().map_or(1.0, |to| 1.0 - rise(to));
        start * end
    }
}

fn smoothstep(e0: f64, e1: f64, x: f64) -> f64 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

impl Window for Band {
    fn from(&self) -> f64 {
        self.from
    }
    fn to(&self) -> Option<f64> {
        self.to
    }
    fn blend(&self) -> Option<f64> {
        self.blend
    }
}

impl Window for GroundBand {
    fn from(&self) -> f64 {
        self.from
    }
    fn to(&self) -> Option<f64> {
        self.to
    }
    fn blend(&self) -> Option<f64> {
        self.blend
    }
}

impl PatchRecipe {
    pub fn wander(&self) -> f64 {
        self.wander.unwrap_or(WANDER)
    }

    pub fn fade(&self) -> f64 {
        self.fade.unwrap_or(FADE)
    }
}

impl Band {
    /// Its pieces and scale: its own, or its set's.
    pub fn resolved<'a>(
        &'a self,
        sets: &'a BTreeMap<String, ScatterSet>,
    ) -> Option<(&'a [ScatterPiece], [f64; 2])> {
        match &self.set {
            Some(id) => {
                let set = sets.get(id)?;
                Some((&set.pieces, self.scale.unwrap_or(set.scale())))
            }
            None => Some((&self.pieces, self.scale.unwrap_or(crate::scatter::SCALE))),
        }
    }
}

/// The recipes of `packages`, checked against the scenery and the scatter sets, by id.
pub(crate) fn read(
    packages: &[crate::package::Package],
    scenery: &[SceneryDefinition],
    sets: &BTreeMap<String, ScatterSet>,
    files: &mut BTreeMap<String, String>,
    errors: &mut Vec<Error>,
) -> BTreeMap<String, PatchRecipe> {
    let known: std::collections::BTreeSet<&str> = scenery
        .iter()
        .filter(|s| s.kind != crate::assets::SceneryType::Water)
        .map(|s| s.id.as_str())
        .collect();
    let mut out = BTreeMap::new();
    for element in crate::load::elements(&PATCHES, packages, files, errors) {
        let file = element.file.clone();
        let Some(recipe) = element.parse::<PatchRecipe>(errors) else {
            continue;
        };
        for (at, message) in problems(&recipe, &known, sets) {
            errors.push(Error::new(&file, at, message));
        }
        out.insert(recipe.id.clone(), recipe);
    }
    out
}

/// What is wrong with `recipe`, by field; `scenery` are the ground pieces there are.
fn problems(
    recipe: &PatchRecipe,
    scenery: &std::collections::BTreeSet<&str>,
    sets: &BTreeMap<String, ScatterSet>,
) -> Vec<(String, String)> {
    let mut found = Vec::new();
    let mut fail = |at: String, message: &str| found.push((at, message.to_string()));
    if !recipe.id.starts_with("patch.") {
        fail("id".into(), "must be patch.<name>");
    }
    if recipe.bands.is_empty() {
        fail("bands".into(), "a recipe needs at least one band");
    }
    let metres = |v: f64| (0.0..=512.0).contains(&v);
    if !recipe.wander.is_none_or(metres) {
        fail("wander".into(), "0 to 512 metres");
    }
    if !recipe.fade.is_none_or(metres) {
        fail("fade".into(), "0 to 512 metres");
    }
    let window = |at: &str,
                  from: f64,
                  to: Option<f64>,
                  blend: Option<f64>,
                  fail: &mut dyn FnMut(String, &str)| {
        if !metres(from) {
            fail(format!("{at}.from"), "0 to 512 metres");
        }
        if to.is_some_and(|to| !(metres(to) && to > from)) {
            fail(format!("{at}.to"), "beyond from, at most 512 metres");
        }
        if !blend.is_none_or(metres) {
            fail(format!("{at}.blend"), "0 to 512 metres");
        }
    };
    if let Some(soil) = &recipe.soil {
        if soil.texture.is_empty() {
            fail("soil.texture".into(), "a ground texture");
        }
        if !metres(soil.from) {
            fail("soil.from".into(), "0 to 512 metres");
        }
    }
    let share = |v: Option<f64>| v.is_none_or(|v| (0.0..=1.0).contains(&v));
    for (i, band) in recipe.bands.iter().enumerate() {
        let at = format!("bands[{i}]");
        window(&at, band.from, band.to, band.blend, &mut fail);
        if !(band.cover > 0.0 && band.cover <= 1.0) {
            fail(format!("{at}.cover"), "above 0, at most 1");
        }
        if !(share(band.grow) && share(band.clump)) {
            fail(at.clone(), "grow and clump are 0 to 1");
        }
        if band.groups.is_some_and(|g| !(g > 0.0 && g <= 512.0)) {
            fail(format!("{at}.groups"), "above 0, at most 512 metres");
        }
        if band.scale.is_some_and(|[low, high]| {
            !((0.05..=100.0).contains(&low) && (low..=100.0).contains(&high))
        }) {
            fail(
                format!("{at}.scale"),
                "two scales from 0.05 to 100, the smaller first",
            );
        }
        match (&band.set, band.pieces.is_empty()) {
            (Some(_), false) => fail(at.clone(), "pieces or a set, not both"),
            (None, true) => fail(at.clone(), "pieces or a set"),
            (Some(id), true) if !sets.contains_key(id) => {
                fail(format!("{at}.set"), &format!("unknown scatter set {id}"))
            }
            _ => {}
        }
        for (j, piece) in band.pieces.iter().enumerate() {
            if !scenery.contains(piece.scenery.as_str()) {
                fail(
                    format!("{at}.pieces[{j}].scenery"),
                    &format!("unknown ground scenery {}", piece.scenery),
                );
            }
            if !(piece.weight() > 0.0 && piece.weight().is_finite()) {
                fail(format!("{at}.pieces[{j}].weight"), "a weight above 0");
            }
            if piece.radius.is_some_and(|r| !(r > 0.0 && r <= 64.0)) {
                fail(format!("{at}.pieces[{j}].radius"), "above 0, at most 64 m");
            }
        }
    }
    for (i, band) in recipe.ground.iter().enumerate() {
        let at = format!("ground[{i}]");
        window(&at, band.from, band.to, band.blend, &mut fail);
        if !(band.cover > 0.0 && band.cover <= 1.0) {
            fail(format!("{at}.cover"), "above 0, at most 1");
        }
        if band.set.is_empty() || band.group.is_empty() {
            fail(at.clone(), "a detail set and its group");
        }
        if band
            .size
            .is_some_and(|[low, high]| !((0.0..=1.0).contains(&low) && (low..=1.0).contains(&high)))
        {
            fail(
                format!("{at}.size"),
                "two shares from 0 to 1, the smaller first",
            );
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_band_is_whole_between_its_ends_and_soft_at_them() {
        let band: Band = serde_json::from_value(json!({
            "from": 10, "to": 30, "blend": 4, "cover": 0.5, "pieces": [{"scenery": "scenery.a"}]
        }))
        .unwrap();
        assert_eq!(band.weight(0.0), 0.0);
        assert_eq!(band.weight(20.0), 1.0);
        assert!((band.weight(10.0) - 0.5).abs() < 1e-9);
        assert!((band.weight(30.0) - 0.5).abs() < 1e-9);
        assert_eq!(band.weight(40.0), 0.0);
        // A band from the edge is whole there; one without an end, all the way in.
        let edge: Band = serde_json::from_value(json!({"cover": 0.5, "set": "scatter.x"})).unwrap();
        assert_eq!(edge.weight(0.0), 1.0);
        assert_eq!(edge.weight(500.0), 1.0);
    }

    #[test]
    fn a_recipe_is_checked_against_the_scenery_and_sets() {
        let scenery: std::collections::BTreeSet<&str> = ["scenery.a"].into();
        let sets: BTreeMap<String, ScatterSet> = [(
            "scatter.s".to_string(),
            serde_json::from_value(
                json!({"id": "scatter.s", "name": "S", "pieces": [{"scenery": "scenery.a"}]}),
            )
            .unwrap(),
        )]
        .into();
        let recipe = |bands: serde_json::Value| -> PatchRecipe {
            serde_json::from_value(json!({"id": "patch.t", "name": "T", "bands": bands})).unwrap()
        };
        let good = recipe(json!([
            {"to": 6, "cover": 0.3, "pieces": [{"scenery": "scenery.a"}]},
            {"from": 6, "cover": 0.5, "set": "scatter.s", "grow": 0.5}
        ]));
        assert!(problems(&good, &scenery, &sets).is_empty());
        let bad = recipe(json!([
            {"from": 8, "to": 4, "cover": 0.3, "pieces": [{"scenery": "scenery.nope"}]},
            {"cover": 0, "set": "scatter.nope"},
            {"cover": 0.2}
        ]));
        let found = problems(&bad, &scenery, &sets);
        assert_eq!(found.len(), 5, "{found:?}");
    }
}
