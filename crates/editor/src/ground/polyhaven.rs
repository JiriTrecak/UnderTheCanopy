//! Poly Haven ground textures (Assets › + › Import Poly Haven ground texture): the zip
//! polyhaven.com gives for a texture, checked strictly and made into one of the package's
//! ground textures, packed as [`outside`](super::outside) packs any outside set. Poly Haven's
//! textures are CC0, so no licence warning stands between the zip and the package (D172);
//! the source and licence are still written into the asset.
//!
//! The zip must hold one set at 2K (2048²) with these four maps, named as the site names
//! them: `<name>_diff_2k.jpg|png` (colour), `<name>_disp_2k.png` (height, 16-bit),
//! `<name>_nor_gl_2k.png` or `<name>_nor_dx_2k.png` (normal), `<name>_rough_2k.jpg|png`
//! (roughness). Anything else in it (an AO map, a .blend or .gltf) is passed over.

use super::outside::{self, Found};
use std::io::Read;
use std::path::{Path, PathBuf};

/// The size every map must have.
pub const SIDE: u32 = 2048;

/// A map the zip must hold: its role word(s) in the file name and the formats taken.
struct Wanted {
    label: &'static str,
    roles: &'static [&'static str],
    formats: &'static [&'static str],
}

const WANTED: [Wanted; 4] = [
    Wanted {
        label: "Diffuse",
        roles: &["diff"],
        formats: &["jpg", "png"],
    },
    Wanted {
        label: "Displacement",
        roles: &["disp"],
        formats: &["png"],
    },
    Wanted {
        label: "Normal",
        roles: &["nor_gl", "nor_dx"],
        formats: &["png"],
    },
    Wanted {
        label: "Rough",
        roles: &["rough"],
        formats: &["jpg", "png"],
    },
];

/// A map read from the zip.
pub struct Map {
    /// Its file name in the zip, without folders.
    pub file: String,
    pub bytes: Vec<u8>,
}

/// A zip that passed the check: the set's name and its four maps.
pub struct Set {
    /// Poly Haven's id of the texture (`grass_ground`).
    pub name: String,
    pub diffuse: Map,
    pub height: Map,
    pub normal: Map,
    /// Whether the normal map is OpenGL's (green up the picture).
    pub gl: bool,
    pub rough: Map,
}

/// A file of the set's pattern: `<set>_<role>_<size>.<format>`.
struct Entry {
    /// Its index in the zip and its file name, without folders.
    index: usize,
    file: String,
    set: String,
    wanted: &'static Wanted,
    role: &'static str,
    size: String,
    format: String,
}

/// A file name of the set's pattern taken apart: set, map, role, size and format.
fn parse(file: &str) -> Option<(String, &'static Wanted, &'static str, String, String)> {
    let (stem, ext) = file.rsplit_once('.')?;
    let (rest, size) = stem.rsplit_once('_')?;
    let ext = ext.to_lowercase();
    for wanted in &WANTED {
        for role in wanted.roles {
            if let Some(name) = rest.strip_suffix(&format!("_{role}"))
                && !name.is_empty()
            {
                return Some((name.to_string(), wanted, role, size.to_lowercase(), ext));
            }
        }
    }
    None
}

/// Reads and checks the Poly Haven zip at `path`.
pub fn read(path: &Path) -> Result<Set, String> {
    let _span = tracing::info_span!("polyhaven_read").entered();
    let file = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut zip = zip::ZipArchive::new(file)
        .map_err(|e| format!("{} is not a zip: {e}", display_name(path)))?;
    let mut maps = Vec::new();
    for index in 0..zip.len() {
        let entry = zip.by_index(index).map_err(|e| e.to_string())?;
        if entry.is_dir() {
            continue;
        }
        let name = entry.name().map_err(|e| e.to_string())?;
        let file = name.rsplit('/').next().unwrap_or_default().to_string();
        if let Some((set, wanted, role, size, format)) = parse(&file) {
            maps.push(Entry {
                index,
                file,
                set,
                wanted,
                role,
                size,
                format,
            });
        }
    }
    let mut sets: Vec<String> = maps.iter().map(|m| m.set.clone()).collect();
    sets.sort();
    sets.dedup();
    let name = match sets.as_slice() {
        [] => {
            return Err(
                "No Poly Haven maps in the zip: download the texture from polyhaven.com with Diffuse, Displacement, Normal and Rough"
                    .into(),
            );
        }
        [one] => one.clone(),
        many => {
            return Err(format!(
                "The zip holds more than one texture ({}): download one at a time",
                many.join(", ")
            ));
        }
    };
    let mut problems = Vec::new();
    let mut chosen: Vec<&Entry> = Vec::new();
    for wanted in &WANTED {
        let candidates: Vec<_> = maps
            .iter()
            .filter(|m| std::ptr::eq(m.wanted, wanted))
            .collect();
        let good = candidates
            .iter()
            .filter(|m| m.size == "2k" && wanted.formats.contains(&m.format.as_str()))
            // OpenGL's normal first: the one the site ticks by default.
            .min_by_key(|m| (m.role != "nor_gl", m.file.clone()));
        match good {
            Some(m) => chosen.push(m),
            None => {
                let formats = wanted
                    .formats
                    .iter()
                    .map(|f| f.to_uppercase())
                    .collect::<Vec<_>>()
                    .join(" or ");
                problems.push(match candidates.first() {
                    None => format!("{} is missing", wanted.label),
                    Some(m) if m.size != "2k" => format!(
                        "{} is {} ({}): download the 2K set",
                        wanted.label,
                        m.size.to_uppercase(),
                        m.file
                    ),
                    Some(m) => format!(
                        "{} is {} ({}): download it as {formats}",
                        wanted.label,
                        m.format.to_uppercase(),
                        m.file
                    ),
                });
            }
        }
    }
    if !problems.is_empty() {
        return Err(problems.join("; "));
    }
    let mut read_map = |at: &Entry| -> Result<Map, String> {
        let file = at.file.clone();
        let mut entry = zip.by_index(at.index).map_err(|e| e.to_string())?;
        let mut bytes = Vec::with_capacity(entry.size() as usize);
        entry
            .read_to_end(&mut bytes)
            .map_err(|e| format!("{file}: {e}"))?;
        let (w, h) = image::ImageReader::new(std::io::Cursor::new(&bytes))
            .with_guessed_format()
            .map_err(|e| format!("{file}: {e}"))?
            .into_dimensions()
            .map_err(|e| format!("{file} is not a picture: {e}"))?;
        if (w, h) != (SIDE, SIDE) {
            return Err(format!("{file} is {w} × {h}, not {SIDE} × {SIDE}"));
        }
        Ok(Map { file, bytes })
    };
    let [diffuse, height, normal, rough] = chosen[..] else {
        unreachable!("one map of each kind, or a problem above");
    };
    Ok(Set {
        name,
        gl: normal.role == "nor_gl",
        diffuse: read_map(diffuse)?,
        height: read_map(height)?,
        normal: read_map(normal)?,
        rough: read_map(rough)?,
    })
}

/// A zip's name for messages.
fn display_name(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    )
}

/// Poly Haven's id as a title: `grass_ground` → "Grass Ground".
pub fn title(name: &str) -> String {
    name.split(['_', '-'])
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut chars = w.chars();
            chars.next().map_or_else(String::new, |c| {
                c.to_uppercase().collect::<String>() + chars.as_str()
            })
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// What an import wrote.
pub struct Imported {
    pub title: String,
    /// The albedo's asset id and its document (`assets/terrain/<name>/asset.json`).
    pub albedo: String,
    pub document: String,
}

/// Packs `set` into the terrain's two tiles at `size`² and writes them into `assets`
/// (the package's `assets/` folder) as `terrain/<name>/` and `terrain/<name>-normal/`.
pub fn import(set: &Set, assets: &Path, size: u32) -> Result<Imported, String> {
    let _span = tracing::info_span!("polyhaven_import").entered();
    let slug = outside::slug(&set.name);
    if slug.is_empty() {
        return Err(format!("{} gives no asset name", set.name));
    }
    if assets.join("terrain").join(&slug).exists() {
        return Err(format!(
            "{} is imported already (assets/terrain/{slug})",
            title(&set.name)
        ));
    }
    // The packer reads files: the four maps go to a folder of their own a moment.
    let scratch =
        std::env::temp_dir().join(format!("canopy-polyhaven-{}-{slug}", std::process::id()));
    let _ = std::fs::remove_dir_all(&scratch);
    std::fs::create_dir_all(&scratch).map_err(|e| format!("{}: {e}", scratch.display()))?;
    let result = (|| {
        let put = |map: &Map| -> Result<PathBuf, String> {
            let path = scratch.join(&map.file);
            std::fs::write(&path, &map.bytes).map_err(|e| format!("{}: {e}", path.display()))?;
            Ok(path)
        };
        let found = Found {
            name: set.name.clone(),
            albedo: Some(put(&set.diffuse)?),
            normal: Some((put(&set.normal)?, set.gl)),
            roughness: Some((put(&set.rough)?, false)),
            occlusion: None,
            height: Some(put(&set.height)?),
            skipped: Vec::new(),
        };
        let (albedo, normal) = outside::pack(&found, size, set.gl)?;
        let title = title(&set.name);
        let license = format!(
            "CC0 1.0 (public domain) · Poly Haven, https://polyhaven.com/a/{}",
            set.name
        );
        let (albedo_id, _) = outside::write_asset(
            assets,
            &slug,
            &title,
            &license,
            &["polyhaven"],
            outside::Tiles {
                albedo: &albedo,
                normal: &normal,
                size,
            },
        )?;
        Ok(Imported {
            title,
            albedo: albedo_id,
            document: format!("assets/terrain/{slug}/asset.json"),
        })
    })();
    let _ = std::fs::remove_dir_all(&scratch);
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn png(side: u32, gray16: bool) -> Vec<u8> {
        let mut out = std::io::Cursor::new(Vec::new());
        if gray16 {
            image::ImageBuffer::<image::Luma<u16>, _>::from_fn(side, side, |x, y| {
                image::Luma([((x * 31 + y * 17) % 65535) as u16])
            })
            .write_to(&mut out, image::ImageFormat::Png)
            .unwrap();
        } else {
            image::RgbImage::from_fn(side, side, |x, y| image::Rgb([x as u8, y as u8, 128]))
                .write_to(&mut out, image::ImageFormat::Png)
                .unwrap();
        }
        out.into_inner()
    }

    fn zip_of(files: &[(&str, Vec<u8>)]) -> PathBuf {
        let path = std::env::temp_dir().join(format!(
            "canopy-polyhaven-test-{}-{}.zip",
            std::process::id(),
            files.len()
        ));
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
        for (name, bytes) in files {
            zip.start_file(*name, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(bytes).unwrap();
        }
        zip.finish().unwrap();
        path
    }

    #[test]
    fn names_are_taken_apart() {
        let (name, wanted, role, size, ext) = parse("grass_ground_nor_gl_2k.png").unwrap();
        assert_eq!(
            (
                name.as_str(),
                wanted.label,
                role,
                size.as_str(),
                ext.as_str()
            ),
            ("grass_ground", "Normal", "nor_gl", "2k", "png")
        );
        assert_eq!(parse("brown_mud_leaves_01_diff_4k.jpg").unwrap().3, "4k");
        assert!(parse("grass_ground_ao_2k.jpg").is_none());
        assert!(parse("grass_ground.blend").is_none());
        assert_eq!(title("brown_mud_leaves_01"), "Brown Mud Leaves 01");
    }

    /// A zip the site gives passes, a wrong one says what is wrong, and the import writes
    /// a ground texture pair.
    #[test]
    fn a_zip_is_checked_and_imported() {
        // The real check wants 2048²; the test's maps are small, so it checks the refusal.
        let small = zip_of(&[
            ("textures/test_ground_diff_2k.png", png(8, false)),
            ("textures/test_ground_disp_2k.png", png(8, true)),
            ("textures/test_ground_nor_gl_2k.png", png(8, false)),
            ("textures/test_ground_rough_2k.png", png(8, true)),
        ]);
        let error = read(&small).err().unwrap();
        assert!(error.contains("not 2048 × 2048"), "{error}");
        let _ = std::fs::remove_file(&small);

        let missing = zip_of(&[
            ("textures/test_ground_diff_4k.jpg", png(8, false)),
            ("textures/test_ground_nor_gl_2k.exr", vec![0; 4]),
            ("test_ground.blend", vec![0; 4]),
        ]);
        let error = read(&missing).err().unwrap();
        assert!(error.contains("Diffuse is 4K"), "{error}");
        assert!(error.contains("Displacement is missing"), "{error}");
        assert!(error.contains("Normal is EXR"), "{error}");
        assert!(error.contains("Rough is missing"), "{error}");
        let _ = std::fs::remove_file(&missing);

        let set = Set {
            name: "test_ground".into(),
            diffuse: Map {
                file: "test_ground_diff_2k.png".into(),
                bytes: png(16, false),
            },
            height: Map {
                file: "test_ground_disp_2k.png".into(),
                bytes: png(16, true),
            },
            normal: Map {
                file: "test_ground_nor_gl_2k.png".into(),
                bytes: png(16, false),
            },
            gl: true,
            rough: Map {
                file: "test_ground_rough_2k.png".into(),
                bytes: png(16, true),
            },
        };
        let root = std::env::temp_dir().join(format!("canopy-polyhaven-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let imported = import(&set, &root, 8).unwrap();
        assert_eq!(imported.albedo, "asset.terrain.test-ground");
        assert_eq!(imported.title, "Test Ground");
        let text = std::fs::read_to_string(root.join("terrain/test-ground/asset.json")).unwrap();
        assert!(text.contains("polyhaven.com/a/test_ground"), "{text}");
        assert!(root.join("terrain/test-ground-normal/data.bin").exists());
        assert!(import(&set, &root, 8).is_err());
        let _ = std::fs::remove_dir_all(&root);
    }
}
