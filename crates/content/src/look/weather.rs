//! Weathers (`landscape/weather/<name>.json`, id `weather.<name>`): what drifts through the
//! air of a map, as data: the motes the renderer draws round the view (`canopy_render::motes`),
//! each kind with its count and colour. A map names its weather (`landscape.environment.weather`),
//! else its atmosphere's default holds; the weather never changes the light.

use crate::{error::Error, package::Package};
use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeMap;

/// A weather: its motes, at most one set of each kind.
#[derive(Debug, Clone, PartialEq, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WeatherFile {
    /// `weather.<name>`.
    pub id: String,
    pub name: String,
    pub motes: Vec<Mote>,
}

/// Motes of one kind round the view.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Mote {
    pub kind: MoteKind,
    /// How many drift in the field round the view, 1 to [`MAX_MOTES`].
    pub count: u32,
    /// Linear colour: what snow and rain tint the light falling on them by, and the glow of
    /// fireflies (their cores run whiter).
    pub color: [f32; 3],
}

/// What a mote is and how it moves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum MoteKind {
    /// Soft flakes drifting down, swaying in a breeze.
    Snow,
    /// Thin streaks falling fast, slanted by the wind.
    Rain,
    /// Sparks wandering low over the ground in loose swarms, blinking (D92).
    Fireflies,
}

/// Most motes of one kind.
pub const MAX_MOTES: u32 = 20_000;

impl WeatherFile {
    /// What the types cannot say: the id's form, one set a kind, counts and colours.
    pub fn problems(&self) -> Vec<(String, String)> {
        let mut out = Vec::new();
        if !self.id.starts_with("weather.") {
            out.push(("id".into(), "must be weather.<name>".into()));
        }
        for (i, m) in self.motes.iter().enumerate() {
            if self.motes[..i].iter().any(|o| o.kind == m.kind) {
                out.push((format!("motes[{i}]"), "one set of motes a kind".into()));
            }
            if !(1..=MAX_MOTES).contains(&m.count) {
                out.push((
                    format!("motes[{i}].count"),
                    format!("must be within 1–{MAX_MOTES}"),
                ));
            }
            if m.color
                .iter()
                .any(|c| !(c.is_finite() && (0.0..=64.0).contains(c)))
            {
                out.push((
                    format!("motes[{i}].color"),
                    "components must be within 0–64".into(),
                ));
            }
        }
        out
    }
}

/// The weathers of `packages`, checked, by id.
pub(crate) fn read(
    packages: &[Package],
    files: &mut BTreeMap<String, String>,
    errors: &mut Vec<Error>,
) -> BTreeMap<String, WeatherFile> {
    let mut out = BTreeMap::new();
    for element in crate::load::elements(&crate::collections::WEATHER, packages, files, errors) {
        let file = element.file.clone();
        if let Some(weather) = element.parse::<WeatherFile>(errors) {
            for (at, message) in weather.problems() {
                errors.push(Error::new(&file, at, message));
            }
            out.insert(weather.id.clone(), weather);
        }
    }
    out
}

/// Atmospheres' default weathers name weathers that exist.
pub(crate) fn check_defaults(
    atmospheres: &BTreeMap<String, Value>,
    weathers: &BTreeMap<String, WeatherFile>,
    files: &BTreeMap<String, String>,
    errors: &mut Vec<Error>,
) {
    for (id, atmosphere) in atmospheres {
        if let Some(weather) = atmosphere.get("weather").and_then(Value::as_str)
            && !weathers.contains_key(weather)
        {
            let file = files.get(id).map_or(id.as_str(), String::as_str);
            errors.push(Error::new(
                file,
                "weather",
                format!("unknown weather {weather}"),
            ));
        }
    }
}
