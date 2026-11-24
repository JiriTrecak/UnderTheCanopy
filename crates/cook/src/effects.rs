//! Authored effects (one file each under a package's `effects/`) compiled into the
//! runtime effect table (`@effects`, [`canopy_assets::EffectTable`]): every layer's graph
//! to GPU kernels and what the CPU plays of it ([`crate::graphs`]), its textures and
//! models bound to pack entries.
//!
//! The effect images' budgets are checked here, where a problem can be fixed in the
//! editor: each file at most 8 MB and 2048 px a side, all of them together at most
//! [`MAX_RESIDENT_BYTES`] on the GPU.

use canopy_assets::{CookedEffect, EffectTable};
use canopy_content::{
    assets::{FileRole, package::AssetIndex},
    effects::Effect,
    game::AUTHORED_TICK_MS,
};

/// Largest side of an effect image (old `EFFECT_IMAGE_LIMITS.maxDimension`).
pub const MAX_IMAGE_SIDE: u32 = 2048;
/// Largest effect image with its mips at 4 bytes a texel (old `maxBytes`).
pub const MAX_IMAGE_BYTES: u64 = 8 * 1024 * 1024;

/// Seconds of a duration in authored 25 ms ticks.
pub fn seconds(ticks: u32) -> f32 {
    (f64::from(ticks) * f64::from(AUTHORED_TICK_MS) / 1000.0) as f32
}

/// The converted table, the image entries it samples and problems found.
pub struct Converted {
    pub table: EffectTable,
    pub images: Vec<String>,
    pub warnings: Vec<String>,
}

/// Converts every effect (enabled layers only), sorted by id.
pub fn convert(effects: &[Effect], assets: &AssetIndex) -> Converted {
    let _span = tracing::info_span!("convert_effects").entered();
    let mut images = Vec::new();
    let mut warnings = Vec::new();
    let mut out: Vec<CookedEffect> = effects
        .iter()
        .map(|effect| {
            let cooked = crate::graphs::cook_effect_layers(
                effect,
                |asset| assets.file(asset, FileRole::Image, 1),
                |asset, index| assets.file(asset, FileRole::Geometry, index),
            );
            warnings.extend(
                cooked
                    .problems
                    .iter()
                    .map(|p| format!("{}/layers/{p}", effect.id)),
            );
            let textures = cooked.layers.iter().flat_map(|g| &g.renderers);
            for entry in textures.filter_map(|r| r.texture.as_ref()) {
                if !images.contains(entry) {
                    images.push(entry.clone());
                }
            }
            CookedEffect {
                id: effect.id.to_string(),
                duration: seconds(effect.duration_ticks.max(1)),
                looping: effect.looping,
                layers: cooked.layers,
            }
        })
        .collect();
    out.sort_by(|a, b| a.id.cmp(&b.id));
    images.sort();
    Converted {
        table: EffectTable { effects: out },
        images,
        warnings,
    }
}

/// GPU bytes of an effect image as the cook stores it: BC7 (16 bytes a 4×4 block) with
/// its full mip chain, the source size rounded to whole blocks as the cook rounds it.
fn resident_bytes(width: u32, height: u32) -> u64 {
    let whole = |size: u32| ((size + 2) / 4 * 4).max(4);
    let (mut w, mut h) = (whole(width), whole(height));
    let mut bytes = 0;
    loop {
        bytes += u64::from(w.div_ceil(4)) * u64::from(h.div_ceil(4)) * 16;
        if w == 1 && h == 1 {
            return bytes;
        }
        (w, h) = ((w / 2).max(1), (h / 2).max(1));
    }
}

/// The problem with an effect image file of `file_bytes` and this size, if any (old
/// `EFFECT_IMAGE_LIMITS`: at most 8 MB published, 2048 px a side).
fn image_problem(width: u32, height: u32, file_bytes: u64) -> Option<String> {
    if width == 0 || height == 0 || width > MAX_IMAGE_SIDE || height > MAX_IMAGE_SIDE {
        return Some(format!(
            "effect image of {width}×{height} exceeds {MAX_IMAGE_SIDE} px a side"
        ));
    }
    (file_bytes > MAX_IMAGE_BYTES)
        .then(|| format!("effect image file of {file_bytes} bytes exceeds {MAX_IMAGE_BYTES}"))
}

/// GPU bytes every effect image may take together, compressed as stored.
pub const MAX_RESIDENT_BYTES: u64 = 128 * 1024 * 1024;

/// The problems of the effect images at `images` (read by `read`): each image's size and
/// file, and all of them together against `budget` resident bytes.
pub fn check_images(
    images: &[String],
    budget: u64,
    read: impl Fn(&str) -> anyhow::Result<Vec<u8>>,
) -> anyhow::Result<Vec<String>> {
    let mut problems = Vec::new();
    let mut resident = 0;
    for path in images {
        let bytes = read(path)?;
        let size = image::ImageReader::new(std::io::Cursor::new(&bytes))
            .with_guessed_format()
            .ok()
            .and_then(|r| r.into_dimensions().ok());
        match size {
            Some((w, h)) => {
                if let Some(problem) = image_problem(w, h, bytes.len() as u64) {
                    problems.push(format!("{path}: {problem}"));
                }
                resident += resident_bytes(w, h);
            }
            None => problems.push(format!("{path}: undecodable effect image")),
        }
    }
    if resident > budget {
        problems.push(format!(
            "effect images need {resident} GPU bytes (at most {budget})"
        ));
    }
    Ok(problems)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn image_budgets_count_compressed_bytes() {
        // A 4×4 image is one block, its 2×2 and 1×1 mips one block each.
        assert_eq!(resident_bytes(4, 4), 48);
        // 256²: 4096 blocks, then a quarter each level down to one block a level.
        assert_eq!(
            resident_bytes(256, 256),
            (4096 + 1024 + 256 + 64 + 16 + 4 + 1 + 1 + 1) * 16
        );
    }
}
