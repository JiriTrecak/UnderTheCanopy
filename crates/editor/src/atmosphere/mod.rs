//! Atmospheres in the editor (D124, D182): what the map panel's picker offers, the
//! atmosphere workbench, and the sun's direction as a compass bearing and a height.

mod fields;
pub mod scopes;
pub mod workbench;

use serde_json::{Value, json};

/// An atmosphere the picker offers: id, name, what it is about.
#[derive(Debug, Clone, PartialEq)]
pub struct AtmosphereInfo {
    pub id: String,
    pub name: String,
    pub description: String,
    /// Its sky, sun and lower hemisphere colours, linear (none where it takes its base's).
    pub colors: [Option<[f32; 3]>; 3],
}

/// Every atmosphere of `content`, by name, for pickers.
pub fn infos(content: &canopy_content::Content) -> Vec<AtmosphereInfo> {
    let mut out: Vec<AtmosphereInfo> = content
        .atmospheres
        .iter()
        .map(|(id, document)| AtmosphereInfo {
            id: id.clone(),
            name: document
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or(id)
                .to_string(),
            description: document
                .get("description")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            colors: ["skyColor", "sunColor", "lowerColor"].map(|key| {
                let c = document.get("light")?.get(key)?.as_array()?;
                let v = |i: usize| c.get(i).and_then(Value::as_f64).map(|v| v as f32);
                Some([v(0)?, v(1)?, v(2)?])
            }),
        })
        .collect();
    out.sort_by_key(|a| a.name.to_lowercase());
    out
}

/// The compass bearing the sun shines from (0 north, 90 east; +x is east, +z south) and
/// its height above the horizon, degrees, from a vector towards it.
pub fn sun_angles(towards: [f64; 3]) -> (f64, f64) {
    let [x, y, z] = towards;
    let length = (x * x + y * y + z * z).sqrt().max(1e-9);
    let bearing = x.atan2(-z).to_degrees().rem_euclid(360.0);
    let height = (y / length).clamp(-1.0, 1.0).asin().to_degrees();
    (bearing, height)
}

/// The unit vector towards a sun at compass `bearing` and `height` degrees, as an
/// atmosphere writes it.
pub fn sun_vector(bearing: f64, height: f64) -> [f64; 3] {
    let (b, h) = (bearing.to_radians(), height.to_radians());
    let round = |v: f64| (v * 1e5).round() / 1e5;
    [
        round(h.cos() * b.sin()),
        round(h.sin()),
        round(-h.cos() * b.cos()),
    ]
}

/// The eight compass points, from north.
const COMPASS: [&str; 8] = [
    "north",
    "north-east",
    "east",
    "south-east",
    "south",
    "south-west",
    "west",
    "north-west",
];

/// An atmosphere's `light` as `atmosphere_info` tells it: the sun's direction also as
/// a bearing and a height, the renderer's defaults filled in, the sky's harmonics and
/// the grade table's entries only counted.
pub fn describe_light(light: Option<&Value>) -> Value {
    let Some(mut light) = light.cloned().filter(Value::is_object) else {
        return Value::Null;
    };
    let towards = light
        .get("sunDirection")
        .and_then(Value::as_array)
        .map(|v| [0, 1, 2].map(|i| v.get(i).and_then(Value::as_f64).unwrap_or(0.0)));
    if let Some(towards) = towards {
        let (bearing, height) = sun_angles(towards);
        light["sun"] = json!({
            "bearing": (bearing * 10.0).round() / 10.0,
            "height": (height * 10.0).round() / 10.0,
            "from": COMPASS[((bearing / 45.0).round() as usize) % 8],
        });
    }
    let defaults = [
        (
            "dynamicShadowDistance",
            json!(canopy_render::environment::DEFAULT_SHADOW_DISTANCE),
        ),
        (
            "shadowCeiling",
            json!(canopy_render::environment::DEFAULT_SHADOW_CEILING),
        ),
        ("shadowCascades", {
            let c = canopy_render::environment::Cascades::default();
            json!({"resolution": c.resolution, "exponent": c.exponent, "transition": c.transition})
        }),
        ("vignette", json!(0.0)),
    ];
    for (key, value) in defaults {
        if light.get(key).is_none() {
            light[key] = value;
        }
    }
    if let Some(sh) = light.get("skySh").and_then(Value::as_array) {
        light["skySh"] = json!(format!("{} coefficients", sh.len()));
    }
    if let Some(rgb) = light.pointer("/lut/rgb").and_then(Value::as_str) {
        light["lut"]["rgb"] = json!(format!("{} entries", rgb.len() / 6));
    }
    light
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A bearing and a height make the vector they are read back from.
    #[test]
    fn the_sun_turns_into_a_vector_and_back() {
        for (bearing, height) in [(80.0, 22.0), (0.0, 45.0), (270.0, 10.0), (135.0, 85.0)] {
            let v = sun_vector(bearing, height);
            let length = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
            assert!((length - 1.0).abs() < 1e-4);
            let (b, h) = sun_angles(v);
            assert!((b - bearing).abs() < 0.01, "{b} {bearing}");
            assert!((h - height).abs() < 0.01, "{h} {height}");
        }
        // East is +x, north −z.
        let (b, _) = sun_angles([1.0, 0.5, 0.0]);
        assert!((b - 90.0).abs() < 1e-6);
        let (b, _) = sun_angles([0.0, 0.5, -1.0]);
        assert!(b.abs() < 1e-6);
    }
}
