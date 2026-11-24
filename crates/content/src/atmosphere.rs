//! Atmospheres (D118): how a place feels, apart from what it is made of (its biome).
//! `landscape/atmospheres/*.json`, id `atmosphere.<name>`, layered across packages like
//! other content. A biome names its default atmosphere; a map may choose another and
//! override its fog (`map::look`). [`AtmosphereFile`] is the one type of the document:
//! its parts are [`crate::look`]'s, which the renderer resolves.
//!
//! An atmosphere holds the inputs of the one lighting model (docs/renderer.md, D182):
//! Unreal's directional sun in lux, its sky light, a fixed exposure and what follows the
//! tone curve, with bloom, the world fog and a default weather.

use crate::{
    error::Error,
    look::{Bloom, Fog, FogStyle, Light},
    map::WeatherKind,
    package::Package,
};
use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeMap;

/// An atmosphere: its light, bloom, fog and default weather.
#[derive(Debug, Clone, PartialEq, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AtmosphereFile {
    /// `atmosphere.<name>`.
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    /// The atmosphere it derives from (D124): this file holds only its differences,
    /// merged over the base's document (objects field by field, `null` removes).
    pub base: Option<String>,
    pub light: Light,
    /// Bloom of highlights (added before the exposure); none when absent.
    #[serde(default)]
    pub bloom: Option<Bloom>,
    /// Distance and height fog over the whole world; none when absent.
    #[serde(default)]
    pub fog: Option<Fog>,
    /// The weather of maps that set none.
    #[serde(default)]
    pub weather: Option<WeatherKind>,
}

/// The atmospheres of `packages`, checked, by id.
pub(crate) fn read(
    packages: &[Package],
    files: &mut BTreeMap<String, String>,
    errors: &mut Vec<Error>,
) -> BTreeMap<String, Value> {
    let mut out = BTreeMap::new();
    for element in crate::load::elements(&crate::collections::ATMOSPHERES, packages, files, errors)
    {
        let (id, file, value) = (
            element.id.clone(),
            element.file.clone(),
            element.value.clone(),
        );
        if let Some(atmosphere) = element.parse::<AtmosphereFile>(errors) {
            if !atmosphere.id.starts_with("atmosphere.") {
                errors.push(Error::new(&file, "id", "must be atmosphere.<name>"));
            }
            for (at, message) in atmosphere.problems() {
                errors.push(Error::new(&file, at, message));
            }
        }
        out.insert(id, value);
    }
    out
}

/// Whether `text` is `#rrggbb`.
pub fn is_hex_color(text: &str) -> bool {
    text.strip_prefix('#')
        .is_some_and(|h| h.len() == 6 && h.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// Collected problems: (location, message).
#[derive(Debug, Default)]
pub(crate) struct Check {
    pub problems: Vec<(String, String)>,
}

impl Check {
    pub fn color(&mut self, at: &str, color: Option<&str>) {
        if let Some(c) = color.filter(|c| !is_hex_color(c)) {
            self.problems
                .push((at.to_string(), format!("{c:?} is not #rrggbb")));
        }
    }

    pub fn range(&mut self, at: &str, value: Option<f64>, min: f64, max: f64) {
        if let Some(v) = value.filter(|v| !(v.is_finite() && (min..=max).contains(v))) {
            self.problems.push((
                at.to_string(),
                format!("must be within {min}–{max}, got {v}"),
            ));
        }
    }
}

impl Check {
    /// A linear colour: finite components within 0–`max`.
    pub fn linear(&mut self, at: &str, color: [f64; 3], max: f64) {
        if color
            .iter()
            .any(|v| !(v.is_finite() && (0.0..=max).contains(v)))
        {
            self.problems
                .push((at.to_string(), format!("components must be within 0–{max}")));
        }
    }
}

impl AtmosphereFile {
    /// What the types cannot say: the light's ranges, bloom's, the fog's colours, ranges
    /// and shape.
    pub fn problems(&self) -> Vec<(String, String)> {
        let mut c = Check::default();
        if let Err(message) = self.light.check() {
            c.problems.push(("light".into(), message));
        }
        let l = &self.light;
        let v = |x: f32| Some(f64::from(x));
        c.range(
            "light.reflectionAverage",
            l.reflection_average.map(f64::from),
            0.0,
            1000.0,
        );
        if let Some(o) = &l.ambient_occlusion {
            let at = |field: &str| format!("light.ambientOcclusion.{field}");
            c.range(&at("radius"), v(o.radius), 0.1, 500.0);
            c.range(&at("power"), v(o.power), 0.1, 8.0);
            c.range(&at("bias"), v(o.bias), 0.0, 10.0);
            c.range(&at("fadeDistance"), v(o.fade_distance), 0.0, 100_000.0);
            c.range(&at("fadeRadius"), v(o.fade_radius), 0.0, 100_000.0);
            c.range(&at("mipBlend"), v(o.mip_blend), 0.0, 1.0);
            c.range(&at("mipScale"), v(o.mip_scale), 0.5, 4.0);
            c.range(&at("mipThreshold"), v(o.mip_threshold), 0.0, 0.1);
        }
        if let Some(f) = &l.fog_of_war {
            let at = |field: &str| format!("light.fogOfWar.{field}");
            c.linear(&at("color"), f.color.map(f64::from), 4.0);
            c.range(&at("ring"), v(f.ring), 0.0, 10.0);
            c.range(&at("noiseTile"), v(f.noise_tile), 0.01, 1000.0);
            c.range(
                &at("strengthMultiplier"),
                v(f.strength_multiplier),
                0.0,
                10.0,
            );
            c.range(&at("strengthSum"), v(f.strength_sum), -1.0, 1.0);
        }
        if let Some(f) = &l.finish {
            let at = |field: &str| format!("light.finish.{field}");
            c.range(&at("sharpenIntensity"), v(f.sharpen_intensity), 0.0, 10.0);
            c.range(&at("sharpenClamp"), v(f.sharpen_clamp), 0.0, 1.0);
            c.range(&at("sharpenRelaxation"), v(f.sharpen_relaxation), 0.0, 1.0);
            c.range(
                &at("sharpenDepthThreshold"),
                v(f.sharpen_depth_threshold),
                0.0,
                1000.0,
            );
        }
        if let Some(lut) = &l.lut {
            c.range("light.lut.intensity", v(lut.intensity), 0.0, 1.0);
        }
        if let Some(b) = &self.bloom {
            c.range("bloom.strength", v(b.strength), 0.0, 8.0);
            c.range("bloom.threshold", v(b.threshold), 0.0, 8.0);
            c.range("bloom.knee", v(b.knee), 0.0, 2.0);
            c.range("bloom.radius", v(b.radius), 0.0, 8.0);
        }
        if let Some(f) = &self.fog {
            if let Err(message) = f.validate() {
                c.problems.push(("fog".into(), message));
            }
            if let Some(d) = &f.distance {
                c.range("fog.distance.max", v(d.max), 0.0, 1.0);
                if d.style == FogStyle::Linear && d.end <= d.start {
                    c.problems.push((
                        "fog.distance.end".into(),
                        "linear fog must end after it starts".into(),
                    ));
                }
            }
            if let Some(h) = &f.height {
                c.range("fog.height.falloff", v(h.falloff), 0.1, 1000.0);
                c.range("fog.height.max", v(h.max), 0.0, 1.0);
                if h.color.is_none() && f.distance.is_none() {
                    c.problems.push((
                        "fog.height.color".into(),
                        "height fog needs a colour when there is no distance fog".into(),
                    ));
                }
            }
        }
        c.problems
    }
}
