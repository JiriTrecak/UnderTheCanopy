//! A ground texture's pictures for the Assets workbench's inspector: its colour tiled, and
//! its normal, roughness and height, read from the pair's tiles on disk (`data.bin`), so a
//! texture just written shows before any cook.

use std::io::Read;
use std::path::Path;

/// A ground texture pair's pictures.
pub struct Picture {
    /// The colour, repeating (drawn tiled).
    pub albedo: egui::TextureHandle,
    pub normal: egui::TextureHandle,
    pub roughness: egui::TextureHandle,
    pub height: egui::TextureHandle,
    /// The tiles' side in texels.
    pub size: u32,
}

/// The raw RGBA8 tile in `folder`'s `data.bin` and its side.
fn tile(folder: &Path) -> Result<(Vec<u8>, u32), String> {
    let path = folder.join("data.bin");
    let file = std::fs::File::open(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut raw = Vec::new();
    flate2::read::GzDecoder::new(file)
        .read_to_end(&mut raw)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    let side = ((raw.len() / 4) as f64).sqrt() as u32;
    if side == 0 || (side * side * 4) as usize != raw.len() {
        return Err(format!("{} is not a square RGBA tile", path.display()));
    }
    Ok((raw, side))
}

/// The pictures of the ground texture whose document is `document` (either of the pair's
/// `asset.json`), under the package at `root`.
pub fn load(ctx: &egui::Context, root: &Path, document: &str) -> Result<Picture, String> {
    let _span = tracing::info_span!("ground_picture_load").entered();
    let folder = root
        .join(document)
        .parent()
        .map(Path::to_path_buf)
        .ok_or("no folder")?;
    let name = folder
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let base = name.strip_suffix("-normal").unwrap_or(&name).to_string();
    let parent = folder.parent().ok_or("no folder")?;
    let (albedo, size) = tile(&parent.join(&base))?;
    let (normal, normal_size) = tile(&parent.join(format!("{base}-normal")))?;
    if normal_size != size {
        return Err(format!(
            "the colour is {size}² and the normal {normal_size}²"
        ));
    }
    let side = size as usize;
    let image = |rgba: &[u8], pick: &dyn Fn(&[u8]) -> [u8; 4]| {
        let pixels: Vec<u8> = rgba.chunks_exact(4).flat_map(pick).collect();
        egui::ColorImage::from_rgba_unmultiplied([side, side], &pixels)
    };
    let load = |label: &str, picture: egui::ColorImage, options| {
        ctx.load_texture(format!("ground-picture-{label}"), picture, options)
    };
    let linear = egui::TextureOptions::LINEAR;
    Ok(Picture {
        albedo: load(
            "albedo",
            image(&albedo, &|p| [p[0], p[1], p[2], 255]),
            egui::TextureOptions::LINEAR_REPEAT,
        ),
        normal: load(
            "normal",
            image(&normal, &|p| [p[0], p[1], p[2], 255]),
            linear,
        ),
        roughness: load(
            "roughness",
            image(&albedo, &|p| [p[3], p[3], p[3], 255]),
            linear,
        ),
        height: load(
            "height",
            image(&normal, &|p| [p[3], p[3], p[3], 255]),
            linear,
        ),
        size,
    })
}
