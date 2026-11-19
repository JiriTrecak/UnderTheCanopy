//! An outside ground texture (Poliigon's and the like) made into the terrain's two tiles
//! in memory (D172): its maps found by their names, squared and resized to the tiles'
//! size, packed as the ground's tiles are (`tools/terrain/pack_ground.py`: albedo with
//! roughness in alpha, a normal with height in alpha) and encoded as the pack stores them.
//! Nothing is written anywhere unless the user keeps it ([`write_asset`]).

use canopy_assets::TextureFormat;
use canopy_render::terrain::{TileImage, TilePair};
use std::path::{Path, PathBuf};

/// A map of a texture set, by what it holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Albedo,
    /// A normal map; `gl` when its green points up the picture (OpenGL's convention).
    Normal {
        gl: bool,
    },
    Roughness,
    /// Glossiness: roughness the other way round.
    Gloss,
    Occlusion,
    Height,
}

/// The pictures the image reader takes.
const EXTENSIONS: [&str; 4] = ["png", "jpg", "jpeg", "webp"];

/// What a file's name says it holds: its words (split at `_`, `-`, `.` and spaces) are
/// matched against the common names (`*_COL_*`, `*_NRM_*`, `*_NormalGL_*`, `*_ROUGH_*`,
/// `*_AO_*`, `*_DISP_*`, `basecolor`, `nor_gl`, …).
pub fn role_of(name: &str) -> Option<Role> {
    let stem = Path::new(name).file_stem()?.to_str()?.to_uppercase();
    let words: Vec<&str> = stem
        .split(['_', '-', '.', ' '])
        .filter(|w| !w.is_empty())
        .collect();
    let has = |names: &[&str]| words.iter().any(|w| names.contains(w));
    let joined = words.concat();
    if has(&["NORMALGL", "NRMGL"]) || has(&["NRM", "NORMAL", "NOR", "NORMALS"]) && has(&["GL"]) {
        return Some(Role::Normal { gl: true });
    }
    if has(&["NORMALDX", "NRMDX"]) || has(&["NRM", "NORMAL", "NOR", "NORMALS"]) && has(&["DX"]) {
        return Some(Role::Normal { gl: false });
    }
    if has(&["NRM", "NORMAL", "NOR", "NORMALS"]) {
        // Unmarked normals are OpenGL's in most libraries (Poliigon's, Blender's).
        return Some(Role::Normal { gl: true });
    }
    if has(&["AO", "AMBIENTOCCLUSION", "OCC", "OCCLUSION"]) || joined.contains("AMBIENTOCCLUSION") {
        return Some(Role::Occlusion);
    }
    if has(&["ROUGH", "ROUGHNESS", "RGH"]) {
        return Some(Role::Roughness);
    }
    if has(&["GLOSS", "GLOSSINESS"]) {
        return Some(Role::Gloss);
    }
    if has(&["DISP", "DISPLACEMENT", "HEIGHT", "BUMP", "HGT"]) {
        return Some(Role::Height);
    }
    if has(&[
        "COL",
        "COLOR",
        "COLOUR",
        "ALBEDO",
        "BASECOLOR",
        "BASECOLOUR",
        "DIFFUSE",
        "DIFF",
    ]) || joined.contains("BASECOLOR")
    {
        return Some(Role::Albedo);
    }
    None
}

/// The maps of one texture set found among some files.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Found {
    /// The set's name: the folder's, or the albedo's without its role and size.
    pub name: String,
    pub albedo: Option<PathBuf>,
    pub normal: Option<(PathBuf, bool)>,
    pub roughness: Option<(PathBuf, bool)>,
    pub occlusion: Option<PathBuf>,
    pub height: Option<PathBuf>,
    /// Pictures the image reader cannot take (TIFF, EXR), passed over.
    pub skipped: Vec<String>,
}

impl Found {
    /// The maps found, as their roles' short names.
    pub fn summary(&self) -> String {
        let mut out = Vec::new();
        if self.albedo.is_some() {
            out.push("albedo".to_string());
        }
        if let Some((_, gl)) = &self.normal {
            out.push(format!(
                "normal ({})",
                if *gl { "OpenGL" } else { "DirectX" }
            ));
        }
        if let Some((_, gloss)) = &self.roughness {
            out.push(if *gloss { "gloss" } else { "roughness" }.to_string());
        }
        if self.occlusion.is_some() {
            out.push("AO".to_string());
        }
        if self.height.is_some() {
            out.push("height".to_string());
        }
        out.join(", ")
    }
}

/// The size a file's name gives (`_2K`), for choosing among sizes: 2K first, then the
/// nearest.
fn size_rank(path: &Path) -> u32 {
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_uppercase();
    stem.split(['_', '-', '.', ' '])
        .find_map(|w| w.strip_suffix('K')?.parse::<u32>().ok())
        .map_or(5, |k| k.abs_diff(2))
}

/// The texture set in `paths`: files, or a folder (its files, not below).
pub fn find(paths: &[PathBuf]) -> Result<Found, String> {
    let mut files = Vec::new();
    let mut name = None;
    for path in paths {
        if path.is_dir() {
            name.get_or_insert_with(|| {
                path.file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default()
            });
            let entries =
                std::fs::read_dir(path).map_err(|e| format!("{}: {e}", path.display()))?;
            files.extend(entries.flatten().map(|e| e.path()).filter(|p| p.is_file()));
        } else if path.is_file() {
            files.push(path.clone());
        } else {
            return Err(format!("{} is not a file or a folder", path.display()));
        }
    }
    files.sort();
    files.sort_by_key(|p| size_rank(p));
    let mut found = Found::default();
    for file in files {
        let file_name = file
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let Some(role) = role_of(&file_name) else {
            continue;
        };
        let extension = file
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        if !EXTENSIONS.contains(&extension.as_str()) {
            found.skipped.push(file_name);
            continue;
        }
        match role {
            Role::Albedo => {
                found.albedo.get_or_insert(file);
            }
            Role::Normal { gl } => {
                found.normal.get_or_insert((file, gl));
            }
            // A roughness map wins over a gloss map.
            Role::Roughness if found.roughness.as_ref().is_none_or(|r| r.1) => {
                found.roughness = Some((file, false));
            }
            Role::Gloss => {
                found.roughness.get_or_insert((file, true));
            }
            Role::Roughness => {}
            Role::Occlusion => {
                found.occlusion.get_or_insert(file);
            }
            Role::Height => {
                found.height.get_or_insert(file);
            }
        }
    }
    let albedo = found
        .albedo
        .as_ref()
        .ok_or("no albedo among the files (a name with COL, Color, Albedo or BaseColor)")?;
    found.name = name.unwrap_or_else(|| {
        let stem = albedo
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        stem.split(['_', '-'])
            .take_while(|w| role_of(&format!("{w}.png")).is_none())
            .collect::<Vec<_>>()
            .join("_")
    });
    Ok(found)
}

/// The formats, size and mip count the terrain's tiles have.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Target {
    pub albedo: TextureFormat,
    pub normal: TextureFormat,
    pub size: u32,
    pub mips: usize,
}

impl Default for Target {
    /// The cooker's ground tiles: 1024², BC7, mips down to one texel.
    fn default() -> Self {
        Self {
            albedo: TextureFormat::Bc7RgbaUnormSrgb,
            normal: TextureFormat::Bc7RgbaUnorm,
            size: 1024,
            mips: 11,
        }
    }
}

/// A texture set made into tiles: the tiles as the terrain takes them, and the top
/// levels as RGBA8 (what [`write_asset`] keeps, and the window's picture).
pub struct Made {
    pub found: Found,
    pub tiles: TilePair,
    /// sRGB colour with roughness in alpha.
    pub albedo: Vec<u8>,
    /// Normal (`0.5 + n / 2`, green down the picture as the terrain reads it) with
    /// height in alpha.
    pub normal: Vec<u8>,
    pub size: u32,
}

/// Roughness where a set has no map of it (`pack_ground.py`'s default).
const ROUGHNESS: f32 = 0.92;
/// The slope a height map's normal is made with when the set has no normal map
/// (`pack_ground.py`'s `--normal`).
const NORMAL_STRENGTH: f32 = 2.5;

fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn linear_to_srgb(c: f32) -> f32 {
    let c = c.clamp(0.0, 1.0);
    if c <= 0.003_130_8 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

fn unorm(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

/// A picture read, cut to its middle square and resized to `size`².
fn read(path: &Path, size: u32) -> Result<image::DynamicImage, String> {
    let image = image::ImageReader::open(path)
        .and_then(|r| r.with_guessed_format())
        .map_err(|e| format!("{}: {e}", path.display()))?
        .decode()
        .map_err(|e| format!("{}: {e}", path.display()))?;
    let (w, h) = (image.width(), image.height());
    let side = w.min(h);
    let square = image.crop_imm((w - side) / 2, (h - side) / 2, side, side);
    Ok(if side == size {
        square
    } else {
        square.resize_exact(size, size, image::imageops::FilterType::Triangle)
    })
}

/// One channel of a picture, 0–1.
fn gray(path: &Path, size: u32) -> Result<Vec<f32>, String> {
    Ok(read(path, size)?
        .to_luma16()
        .pixels()
        .map(|p| f32::from(p.0[0]) / 65535.0)
        .collect())
}

/// A box blur of `radius` texels that wraps (the tile repeats).
fn blur(values: &[f32], size: usize, radius: usize) -> Vec<f32> {
    let pass = |src: &[f32], horizontal: bool| -> Vec<f32> {
        let mut out = vec![0.0; src.len()];
        let n = (2 * radius + 1) as f32;
        for a in 0..size {
            for b in 0..size {
                let mut sum = 0.0;
                for k in 0..=2 * radius {
                    let c = (b + size + k - radius) % size;
                    sum += if horizontal {
                        src[a * size + c]
                    } else {
                        src[c * size + a]
                    };
                }
                let at = if horizontal {
                    a * size + b
                } else {
                    b * size + a
                };
                out[at] = sum / n;
            }
        }
        out
    };
    pass(&pass(values, true), false)
}

/// Makes `found` into tiles for `target`. `flip` turns the normal map's green over (an
/// OpenGL map: the terrain reads green down the picture, as DirectX does).
pub fn make(found: Found, target: Target, flip: bool) -> Result<Made, String> {
    let _span = tracing::info_span!("ground_outside_make").entered();
    let size = target.size;
    let (albedo, normal) = pack(&found, size, flip)?;
    let tiles = TilePair {
        albedo: tile(&albedo, size, target.albedo, target.mips, Kind::Color),
        normal: tile(&normal, size, target.normal, target.mips, Kind::Normal),
    };
    Ok(Made {
        found,
        tiles,
        albedo,
        normal,
        size,
    })
}

/// The top levels of `found`'s two tiles at `size`², as RGBA8: sRGB colour with roughness
/// in alpha, and the normal (green down the picture; `flip` turns an OpenGL map's over)
/// with height in alpha.
pub fn pack(found: &Found, size: u32, flip: bool) -> Result<(Vec<u8>, Vec<u8>), String> {
    let _span = tracing::info_span!("ground_outside_pack").entered();
    let n = (size * size) as usize;
    let albedo_path = found.albedo.clone().ok_or("no albedo")?;
    let color = read(&albedo_path, size)?.to_rgb8();
    let mut linear: Vec<[f32; 3]> = color
        .pixels()
        .map(|p| p.0.map(|c| srgb_to_linear(f32::from(c) / 255.0)))
        .collect();
    // No occlusion is drawn on the ground's tiled layers: a set's AO darkens its colour.
    if let Some(path) = &found.occlusion {
        for (c, ao) in linear.iter_mut().zip(gray(path, size)?) {
            *c = c.map(|v| v * ao);
        }
    }
    let roughness = match &found.roughness {
        Some((path, gloss)) => gray(path, size)?
            .into_iter()
            .map(|r| if *gloss { 1.0 - r } else { r })
            .collect(),
        None => vec![ROUGHNESS; n],
    };
    let height = match &found.height {
        Some(path) => gray(path, size)?,
        None => {
            // The colour's light, softened, as `pack_ground.py` makes its height.
            let lum: Vec<f32> = linear
                .iter()
                .map(|c| 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2])
                .collect();
            blur(&lum, size as usize, 2)
        }
    };
    let (low, high) = height
        .iter()
        .fold((f32::MAX, f32::MIN), |(a, b), &h| (a.min(h), b.max(h)));
    let height: Vec<f32> = height
        .iter()
        .map(|h| (h - low) / (high - low).max(1e-6))
        .collect();
    let normals: Vec<[f32; 3]> = match &found.normal {
        Some((path, _)) => read(path, size)?
            .to_rgb8()
            .pixels()
            .map(|p| {
                let [x, y, z] = p.0.map(|c| f32::from(c) / 255.0 * 2.0 - 1.0);
                let v = [x, if flip { -y } else { y }, z];
                let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt().max(1e-6);
                v.map(|c| c / l)
            })
            .collect(),
        None => {
            let s = size as usize;
            (0..n)
                .map(|i| {
                    let (x, y) = (i % s, i / s);
                    let at = |x: usize, y: usize| height[(y % s) * s + x % s];
                    let dx = (at(x + 1, y) - at(x + s - 1, y)) * NORMAL_STRENGTH;
                    let dz = (at(x, y + 1) - at(x, y + s - 1)) * NORMAL_STRENGTH;
                    let l = (dx * dx + dz * dz + 1.0).sqrt();
                    [-dx / l, -dz / l, 1.0 / l]
                })
                .collect()
        }
    };
    let albedo: Vec<u8> = linear
        .iter()
        .zip(&roughness)
        .flat_map(|(c, r)| {
            let [a, b, d] = c.map(|v| unorm(linear_to_srgb(v)));
            [a, b, d, unorm(*r)]
        })
        .collect();
    let normal: Vec<u8> = normals
        .iter()
        .zip(&height)
        .flat_map(|(v, h)| {
            let [a, b, d] = v.map(|c| unorm(c * 0.5 + 0.5));
            [a, b, d, unorm(*h)]
        })
        .collect();
    Ok((albedo, normal))
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Color,
    Normal,
}

/// The next level down of an RGBA8 level `size`²: colour averaged in linear light, a
/// normal averaged and made unit again, alpha averaged.
fn halve(level: &[u8], size: u32, kind: Kind) -> Vec<u8> {
    let (s, h) = (size as usize, (size / 2).max(1) as usize);
    let mut out = Vec::with_capacity(h * h * 4);
    for y in 0..h {
        for x in 0..h {
            let mut sum = [0.0f32; 4];
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let i = ((2 * y + dy).min(s - 1) * s + (2 * x + dx).min(s - 1)) * 4;
                for c in 0..4 {
                    let v = f32::from(level[i + c]) / 255.0;
                    sum[c] += match (kind, c) {
                        (Kind::Color, 0..=2) => srgb_to_linear(v),
                        (Kind::Normal, 0..=2) => v * 2.0 - 1.0,
                        _ => v,
                    } / 4.0;
                }
            }
            match kind {
                Kind::Color => {
                    for c in &mut sum[..3] {
                        *c = linear_to_srgb(*c);
                    }
                }
                Kind::Normal => {
                    let l = (sum[0] * sum[0] + sum[1] * sum[1] + sum[2] * sum[2])
                        .sqrt()
                        .max(1e-6);
                    for c in &mut sum[..3] {
                        *c = *c / l * 0.5 + 0.5;
                    }
                }
            }
            out.extend(sum.map(unorm));
        }
    }
    out
}

/// An RGBA8 picture `size`² as a tile of `format` with `mips` levels.
fn tile(top: &[u8], size: u32, format: TextureFormat, mips: usize, kind: Kind) -> TileImage {
    let mut levels = Vec::with_capacity(mips);
    let mut level = top.to_vec();
    let mut side = size;
    for i in 0..mips {
        if i > 0 {
            level = halve(&level, side, kind);
            side = (side / 2).max(1);
        }
        levels.push(if format.is_compressed() {
            bc7(&level, side)
        } else {
            level.clone()
        });
    }
    TileImage {
        format,
        width: size,
        height: size,
        levels,
    }
}

/// BC7 blocks of an RGBA8 level `side`² (padded to whole blocks by repeating its edge),
/// encoded in strips on the machine's cores.
fn bc7(level: &[u8], side: u32) -> Vec<u8> {
    use block_compression::{BC7Settings, CompressionVariant, encode::compress_rgba8};
    let padded = side.div_ceil(4) * 4;
    let mut texels = Vec::with_capacity((padded * padded * 4) as usize);
    for y in 0..padded {
        let row = y.min(side - 1) as usize * side as usize * 4;
        for x in 0..padded {
            let i = row + x.min(side - 1) as usize * 4;
            texels.extend_from_slice(&level[i..i + 4]);
        }
    }
    let variant = CompressionVariant::BC7(BC7Settings::alpha_very_fast());
    let row_bytes = padded as usize * 4;
    let block_row = variant.blocks_byte_size(padded, 4);
    let mut out = vec![0u8; variant.blocks_byte_size(padded, padded)];
    let threads = std::thread::available_parallelism().map_or(1, usize::from);
    let rows = (padded / 4) as usize;
    let per = rows.div_ceil(threads).max(1);
    std::thread::scope(|scope| {
        for (blocks, pixels) in out
            .chunks_mut(block_row * per)
            .zip(texels.chunks(row_bytes * 4 * per))
        {
            scope.spawn(move || {
                let height = (pixels.len() / row_bytes) as u32;
                compress_rgba8(variant, pixels, blocks, padded, height, padded * 4);
            });
        }
    });
    out
}

/// A name fit for an asset folder: lower case words joined by `-`.
pub fn slug(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    out.trim_end_matches('-').to_string()
}

/// A pair's top levels as RGBA8 ([`pack`]'s), `size`² each.
pub struct Tiles<'a> {
    pub albedo: &'a [u8],
    pub normal: &'a [u8],
    pub size: u32,
}

/// Writes a made set into `assets` (the package's `assets/` folder) as the terrain
/// textures `terrain/<name>/` and `terrain/<name>-normal/`, as `pack_ground.py` writes
/// them: each tile a gzip of raw RGBA8 (`data.bin`), the albedo's picture beside it.
/// Returns the albedo's and the normal's asset ids. Refuses a name already taken.
pub fn write_asset(
    assets: &Path,
    name: &str,
    title: &str,
    license: &str,
    tags: &[&str],
    tiles: Tiles,
) -> Result<(String, String), String> {
    use std::io::Write;
    let Tiles {
        albedo,
        normal,
        size,
    } = tiles;
    let folder = assets.join("terrain").join(name);
    let normal_folder = assets.join("terrain").join(format!("{name}-normal"));
    if folder.exists() || normal_folder.exists() {
        return Err(format!("assets/terrain/{name} already exists"));
    }
    let gzip = |rgba: &[u8]| -> Result<Vec<u8>, String> {
        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
        encoder.write_all(rgba).map_err(|e| e.to_string())?;
        encoder.finish().map_err(|e| e.to_string())
    };
    let (albedo_id, normal_id) = (
        format!("asset.terrain.{name}"),
        format!("asset.terrain.{name}-normal"),
    );
    let asset = |id: &str, what: &str, files: &[(&str, &str)]| {
        let resources: Vec<serde_json::Value> = files
            .iter()
            .map(|(role, format)| serde_json::json!({"role": role, "index": 1, "format": format}))
            .collect();
        let value = serde_json::json!({
            "id": id,
            "name": format!("{title} · {what}"),
            "kind": "terrain-material",
            "tags": tags,
            "resources": resources,
            "license": license,
        });
        serde_json::to_string_pretty(&value).map(|t| t + "\n")
    };
    let write = |path: PathBuf, bytes: &[u8]| {
        std::fs::write(&path, bytes).map_err(|e| format!("{}: {e}", path.display()))
    };
    for f in [&folder, &normal_folder] {
        std::fs::create_dir_all(f).map_err(|e| format!("{}: {e}", f.display()))?;
    }
    write(folder.join("data.bin"), &gzip(albedo)?)?;
    let rgb: Vec<u8> = albedo
        .chunks_exact(4)
        .flat_map(|p| [p[0], p[1], p[2]])
        .collect();
    image::RgbImage::from_raw(size, size, rgb)
        .ok_or("the albedo is not its size")?
        .save(folder.join("albedo.png"))
        .map_err(|e| e.to_string())?;
    let text = asset(
        &albedo_id,
        "albedo/roughness",
        &[("albedo", "png"), ("data", "bin")],
    )
    .map_err(|e| e.to_string())?;
    write(folder.join("asset.json"), text.as_bytes())?;
    write(normal_folder.join("data.bin"), &gzip(normal)?)?;
    let text = asset(&normal_id, "normal/height", &[("data", "bin")]).map_err(|e| e.to_string())?;
    write(normal_folder.join("asset.json"), text.as_bytes())?;
    Ok((albedo_id, normal_id))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn common_names_are_recognised() {
        let cases = [
            ("GroundForest003_COL_VAR1_2K.jpg", Some(Role::Albedo)),
            (
                "GroundForest003_NRM_2K.jpg",
                Some(Role::Normal { gl: true }),
            ),
            ("Ground054_2K_NormalGL.png", Some(Role::Normal { gl: true })),
            (
                "Ground054_2K_NormalDX.png",
                Some(Role::Normal { gl: false }),
            ),
            (
                "forest_ground_nor_gl_1k.png",
                Some(Role::Normal { gl: true }),
            ),
            ("GroundForest003_ROUGH_2K.jpg", Some(Role::Roughness)),
            ("GroundForest003_GLOSS_2K.jpg", Some(Role::Gloss)),
            ("GroundForest003_AO_2K.jpg", Some(Role::Occlusion)),
            ("GroundForest003_DISP_2K.jpg", Some(Role::Height)),
            ("Ground054_2K_BaseColor.png", Some(Role::Albedo)),
            ("Ground054_2K_AmbientOcclusion.png", Some(Role::Occlusion)),
            ("GroundForest003_Sphere.png", None),
        ];
        for (name, role) in cases {
            assert_eq!(role_of(name), role, "{name}");
        }
    }

    /// Keep writes what the cooker and the asset loader read.
    #[test]
    fn a_kept_texture_is_a_terrain_material() {
        use std::io::Read;
        let root = std::env::temp_dir().join(format!("canopy-keep-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let size = 8;
        let rgba = vec![128u8; (size * size * 4) as usize];
        let (albedo, normal) = write_asset(
            &root,
            "test-ground",
            "Test ground",
            "CC0",
            &["outside"],
            Tiles {
                albedo: &rgba,
                normal: &rgba,
                size,
            },
        )
        .unwrap();
        assert_eq!(albedo, "asset.terrain.test-ground");
        for (folder, id) in [("test-ground", &albedo), ("test-ground-normal", &normal)] {
            let dir = root.join("terrain").join(folder);
            let text = std::fs::read_to_string(dir.join("asset.json")).unwrap();
            let asset: canopy_content::assets::package::AssetDefinition =
                serde_json::from_str(&text).unwrap();
            assert_eq!(asset.id.as_str(), id);
            let mut raw = Vec::new();
            flate2::read::GzDecoder::new(std::fs::File::open(dir.join("data.bin")).unwrap())
                .read_to_end(&mut raw)
                .unwrap();
            assert_eq!(raw, rgba);
        }
        assert!(
            write_asset(
                &root,
                "test-ground",
                "Test",
                "CC0",
                &["outside"],
                Tiles {
                    albedo: &rgba,
                    normal: &rgba,
                    size,
                },
            )
            .is_err()
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_tile_has_every_level_in_blocks() {
        let size = 16;
        let top: Vec<u8> = (0..size * size * 4).map(|i| (i * 7 % 251) as u8).collect();
        let t = tile(&top, size, TextureFormat::Bc7RgbaUnorm, 5, Kind::Normal);
        assert_eq!(t.levels.len(), 5);
        for (i, level) in t.levels.iter().enumerate() {
            let side = (size >> i).max(1);
            assert_eq!(
                level.len(),
                TextureFormat::Bc7RgbaUnorm.level_size(side, side, 1)
            );
        }
    }
}
