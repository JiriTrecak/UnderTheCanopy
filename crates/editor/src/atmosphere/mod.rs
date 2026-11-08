//! Atmospheres in the editor (D124): what the map panel's picker offers, and the
//! atmosphere workbench.

mod fields;
pub mod scopes;
pub mod workbench;

use canopy_render::environment::{
    Daylight, DaylightChoice, LightingConfig, linear_to_srgb, srgb_to_linear,
};
use glam::Vec3;
use serde_json::Value;

use crate::world::settings::AtmosphereInfo;

/// Samples a strip takes over the day.
pub const STRIP: usize = 48;

/// Every atmosphere of `content`, by name, for pickers.
pub fn infos(content: &canopy_content::Content, lighting: &LightingConfig) -> Vec<AtmosphereInfo> {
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
            strip: strip(document, lighting),
        })
        .collect();
    out.sort_by_key(|a| a.name.to_lowercase());
    out
}

/// `#rrggbb` as linear light; white when it is not one.
pub fn tint(document: &Value, pointer: &str) -> Vec3 {
    document
        .pointer(pointer)
        .and_then(Value::as_str)
        .and_then(|h| {
            let h = h.strip_prefix('#')?;
            let byte = |i: usize| u8::from_str_radix(h.get(i..i + 2)?, 16).ok();
            Some(Vec3::new(
                srgb_to_linear(f32::from(byte(0)?) / 255.0),
                srgb_to_linear(f32::from(byte(2)?) / 255.0),
                srgb_to_linear(f32::from(byte(4)?) / 255.0),
            ))
        })
        .unwrap_or(Vec3::ONE)
}

/// The daylight an atmosphere document uses, from `lighting` when it names a profile.
pub fn daylight(document: &Value, lighting: &LightingConfig) -> Option<Daylight> {
    let choice: DaylightChoice = serde_json::from_value(document.get("daylight")?.clone()).ok()?;
    choice.profile(lighting).cloned()
}

/// Linear light as display sRGB bytes, exposed so `white` shows as white.
pub fn display(c: Vec3, white: f32) -> [u8; 3] {
    let c = (c / white.max(1e-4)).clamp(Vec3::ZERO, Vec3::ONE);
    [c.x, c.y, c.z].map(|v| (linear_to_srgb(v) * 255.0).round() as u8)
}

/// What a sun and an ambient of this much light, as our noon is, show as white.
pub const NOON_WHITE: f32 = 9.0;

/// The light on flat ground over the day (sun from above plus ambient), as display
/// colours: what the strip under an atmosphere's name shows.
pub fn strip(document: &Value, lighting: &LightingConfig) -> Vec<[u8; 3]> {
    let Some(daylight) = daylight(document, lighting) else {
        return Vec::new();
    };
    let number = |p: &str, d: f32| {
        document
            .pointer(p)
            .and_then(Value::as_f64)
            .map_or(d, |v| v as f32)
    };
    let sun_tint = tint(document, "/light/sunTint") * number("/light/sunStrength", 1.0);
    let ambient_tint = tint(document, "/light/ambientTint") * number("/light/ambientStrength", 1.0);
    (0..STRIP)
        .map(|i| {
            let hour = i as f32 * 24.0 / STRIP as f32;
            let s = daylight.at(&lighting.phases, lighting.toning.as_ref(), hour);
            let light =
                s.sun.0 * s.sun.1 * sun_tint * 0.7 + s.ambient.0 * s.ambient.1 * ambient_tint;
            display(light, NOON_WHITE)
        })
        .collect()
}
