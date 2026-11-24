//! What to cook: every runtime output the published data declares, as jobs.
//!
//! The rules read the data's own declarations; no asset id is named here.
//! - Every `.glb` output is a model.
//! - Images of records without geometry (icons, interface art, effect and terrain
//!   textures) are textures. Images of model records are published copies of what the
//!   glb embeds, so only those a render binding shows (`image`, the icons) are cooked.
//! - Channel images of terrain materials whose catalogue entry declares packed runtime
//!   tiles are editor previews; the tiles (`.bin`, gzip RGBA) are cooked instead.
//! - Other `.bin` outputs are data; `.wav` outputs are sounds; `.mp3` and `.ogg` stay as
//!   they are (data the game streams, D97); JSON outputs are data the game reads from
//!   the catalogue.
//! - Map packages' preview images, and one `@scenery` table of every placeable prototype.

use crate::texture::{AlphaPolicy, ColorSpace, Encoding, TextureParams};
use canopy_assets::{Blocker, BlockerShape, PointLight, SceneryPrototype, SceneryTable};
use canopy_content::assets::{
    self, FileRole, IMAGE_FORMATS,
    landscape::LandscapeAsset,
    models::PublishedModel,
    package::{AssetDefinition, AssetIndex},
};
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

#[derive(Debug, Clone, Serialize)]
pub enum Job {
    Model {
        path: String,
        asset: String,
        profile: String,
        faction: bool,
        published: Option<Box<PublishedModel>>,
    },
    Image {
        path: String,
        params: TextureParams,
    },
    /// A gzip-compressed square RGBA8 terrain tile.
    Tile {
        path: String,
        params: TextureParams,
    },
    Data {
        path: String,
    },
    Sound {
        path: String,
    },
    Scenery {
        table: SceneryTable,
    },
    /// The runtime effect table, converted from the published effects when planning; the
    /// job checks the images it samples against the effect budgets.
    Effects {
        table: canopy_assets::EffectTable,
        images: Vec<String>,
        warnings: Vec<String>,
        /// The most bytes the images may keep resident.
        budget: u64,
    },
}

impl Job {
    /// The data-relative files the job reads.
    pub fn sources(&self) -> Vec<&str> {
        match self {
            Self::Model {
                path, published, ..
            } => {
                let mut sources = vec![path.as_str()];
                if let Some(model) = published {
                    sources.extend(model.lods.iter().map(|l| l.geometry.as_str()));
                    let mut images: Vec<&str> = model
                        .textures
                        .iter()
                        .flat_map(|t| t.slots.iter().map(|(_, entry)| entry.as_str()))
                        .collect();
                    images.sort_unstable();
                    images.dedup();
                    sources.extend(images);
                }
                sources
            }
            Self::Image { path, .. }
            | Self::Tile { path, .. }
            | Self::Data { path }
            | Self::Sound { path } => vec![path.as_str()],
            Self::Scenery { .. } => Vec::new(),
            Self::Effects { images, .. } => images.iter().map(String::as_str).collect(),
        }
    }

    /// A short label for messages.
    pub fn label(&self) -> &str {
        match self {
            Self::Scenery { .. } => canopy_assets::SCENERY_ENTRY,
            Self::Effects { .. } => canopy_assets::EFFECTS_ENTRY,
            _ => self.sources()[0],
        }
    }
}

/// Where each pack entry's file is: asset files by their folder, anything else (map
/// previews) by its path in the data folder.
#[derive(Debug, Clone, Default)]
pub struct Locator {
    pub data: std::path::PathBuf,
    pub sources: BTreeMap<String, std::path::PathBuf>,
}

impl Locator {
    pub fn path(&self, entry: &str) -> std::path::PathBuf {
        self.sources
            .get(entry)
            .cloned()
            .unwrap_or_else(|| self.data.join(entry))
    }
}

/// The data the cooker reads.
pub struct Inputs {
    pub locator: Locator,
    /// The asset folders of every package that cooks, and what derives from them.
    pub assets: AssetIndex,
    /// Pack entries of the map packages' preview images.
    pub previews: Vec<String>,
    pub effects: Vec<canopy_content::effects::VisualEffect>,
}

impl Inputs {
    pub fn load(data: &Path) -> Result<Self, String> {
        let mut errors = Vec::new();
        let base = canopy_content::package::Package::open(&data.join(canopy_content::BASE_DIR))
            .map_err(|e| e.to_string())?;
        // The campaigns' own art (backgrounds, loading and story art) cooks into the same
        // pack (docs/campaign.md).
        let mut packages = vec![base];
        match canopy_content::campaign::library(data) {
            Ok(campaigns) => packages.extend(campaigns.into_iter().map(|c| c.package)),
            Err(e) => errors.extend(e.0),
        }
        // A map with art, sound or effects of its own (a map's announcer, D198; its items'
        // effects, D212) cooks them too.
        let maps = canopy_content::map::library(data);
        if let Ok(maps) = &maps {
            for map in maps {
                if map.path.join("assets").is_dir() || map.path.join("effects").is_dir() {
                    match canopy_content::package::Package::open(&map.path) {
                        Ok(package) => packages.push(package),
                        Err(e) => {
                            errors.push(canopy_content::Error::new(&map.file, "", e.to_string()))
                        }
                    }
                }
            }
        }
        let mut index = assets::package::index(&packages, assets::Files::Check, &mut errors);
        let mut previews = Vec::new();
        match maps {
            Ok(maps) => {
                for map in maps {
                    let file = map.path.join(canopy_content::map::package::PREVIEW_FILE);
                    if file.is_file() {
                        let entry = format!(
                            "maps/{}/{}",
                            map.id,
                            canopy_content::map::package::PREVIEW_FILE
                        );
                        index.sources.insert(entry.clone(), file);
                        previews.push(entry);
                    }
                }
            }
            Err(e) => errors.extend(e.0),
        }
        if !errors.is_empty() {
            return Err(canopy_content::Errors(errors).to_string());
        }
        let effects =
            canopy_content::effects::load_packages(&packages).map_err(|e| e.to_string())?;
        let sources = std::mem::take(&mut index.sources);
        Ok(Self {
            locator: Locator {
                data: data.to_path_buf(),
                sources,
            },
            assets: index,
            previews,
            effects,
        })
    }
}

/// A planned cook: jobs, and outputs deliberately left out with the reason.
pub struct Plan {
    pub jobs: Vec<Job>,
    pub skipped: Vec<(String, &'static str)>,
    pub unknown: Vec<String>,
}

pub fn plan(inputs: &Inputs) -> Plan {
    let mut jobs = Vec::new();
    let mut skipped = Vec::new();
    let mut unknown = Vec::new();
    let index = &inputs.assets;
    let render_images: BTreeSet<&str> = index
        .render
        .iter()
        .filter_map(|a| a.image.as_deref())
        .collect();
    let catalogue: BTreeMap<&str, &LandscapeAsset> =
        index.catalogue.iter().map(|a| (a.id.as_str(), a)).collect();
    // Hand-made levels of detail cook into their model's job.
    let lods: BTreeSet<&str> = index
        .models
        .iter()
        .flat_map(|m| &m.lods)
        .map(|l| l.geometry.as_str())
        .collect();
    let mut cooked = BTreeSet::new();
    for asset in &index.assets {
        let is_model = asset.runtime_files().any(|f| f.format == "glb");
        let entry = catalogue.get(asset.id.as_str());
        let packed_tiles = entry
            .and_then(|a| a.terrain.as_ref())
            .and_then(|t| t.runtime.as_ref());
        let previews_of_tiles: BTreeSet<&str> =
            match (packed_tiles, entry.and_then(|a| a.terrain_images.as_ref())) {
                (Some(_), Some(images)) => images.paths().map(String::as_str).collect(),
                _ => BTreeSet::new(),
            };
        let profile = asset.profile();
        for file in asset.runtime_files() {
            let path = asset.entry(file);
            if !cooked.insert(path.clone()) {
                continue;
            }
            let format = file.format.to_ascii_lowercase();
            match format.as_str() {
                "glb" if lods.contains(path.as_str()) => {
                    skipped.push((path, "level of detail, cooked into its model"));
                }
                "glb" => jobs.push(Job::Model {
                    asset: asset.id.to_string(),
                    profile: profile.clone(),
                    faction: asset.race.is_some(),
                    published: published_model(&index.models, &path).map(Box::new),
                    path,
                }),
                image if IMAGE_FORMATS.contains(&image) => {
                    if is_model && !render_images.contains(path.as_str()) {
                        skipped.push((path, "copy of a texture the model's glb embeds"));
                    } else if previews_of_tiles.contains(path.as_str()) {
                        skipped.push((path, "editor preview of packed terrain tiles"));
                    } else {
                        let params = image_params(file.role);
                        jobs.push(Job::Image { path, params });
                    }
                }
                "bin" if profile == "terrain-material" => {
                    let params = tile_params(asset, entry.copied(), file.index);
                    jobs.push(Job::Tile { path, params });
                }
                "bin" => jobs.push(Job::Data { path }),
                "json" => skipped.push((path, "data the game reads from the catalogue")),
                sound => match assets::audio_format(sound) {
                    // Music and voice stay compressed and stream (D97).
                    Some(f) if f.streamed => jobs.push(Job::Data { path }),
                    Some(_) => jobs.push(Job::Sound { path }),
                    None => unknown.push(path),
                },
            }
        }
    }
    for path in &inputs.previews {
        if cooked.insert(path.clone()) {
            jobs.push(Job::Image {
                path: path.clone(),
                params: TextureParams::color(ColorSpace::Srgb),
            });
        }
    }
    jobs.push(Job::Scenery {
        table: scenery(index),
    });
    let effects = crate::effects::convert(&inputs.effects, index);
    jobs.push(Job::Effects {
        table: effects.table,
        images: effects.images,
        warnings: effects.warnings,
        budget: crate::effects::MAX_RESIDENT_BYTES,
    });
    Plan {
        jobs,
        skipped,
        unknown,
    }
}

/// The model index entry of a geometry. Capabilities and levels of detail describe the
/// first geometry; later ones (carried cargo, alternates) share only the authored
/// transform and the texture bindings.
fn published_model(models: &[PublishedModel], path: &str) -> Option<PublishedModel> {
    let model = models
        .iter()
        .find(|m| m.geometry.iter().any(|g| g == path))?;
    if model.geometry.first().is_some_and(|g| g == path) {
        return Some(model.clone());
    }
    Some(PublishedModel {
        capabilities: None,
        ground_contact: None,
        canopy: None,
        scenery: Vec::new(),
        lods: Vec::new(),
        ..model.clone()
    })
}

/// Colour roles are sRGB; normal maps renormalise; team masks stay lossless.
fn image_params(role: FileRole) -> TextureParams {
    match role {
        FileRole::Albedo | FileRole::Image | FileRole::Emissive | FileRole::Preview => {
            TextureParams::color(ColorSpace::Srgb)
        }
        FileRole::Normal => TextureParams {
            normal_map: true,
            ..TextureParams::color(ColorSpace::Linear)
        },
        FileRole::TeamMask => TextureParams {
            color: ColorSpace::Linear,
            alpha: AlphaPolicy::Opaque,
            normal_map: false,
            encoding: Encoding::R8,
        },
        _ => TextureParams::color(ColorSpace::Linear),
    }
}

/// Packed tiles carry data in alpha (roughness, height or metalness). The catalogue says
/// which tile is albedo, normal or occlusion; materials outside it publish an albedo image
/// next to their albedo tile. `index` is the tile's (`data_<index>.bin`).
fn tile_params(
    asset: &AssetDefinition,
    entry: Option<&LandscapeAsset>,
    index: u32,
) -> TextureParams {
    let data = |color, normal_map| TextureParams {
        color,
        alpha: AlphaPolicy::Data,
        normal_map,
        encoding: Encoding::Bc7,
    };
    if let Some(runtime) = entry
        .and_then(|a| a.terrain.as_ref())
        .and_then(|t| t.runtime.as_ref())
    {
        if runtime.albedo_roughness.index == index {
            return data(ColorSpace::Srgb, false);
        }
        if runtime.normal_opacity.index == index {
            return data(ColorSpace::Linear, true);
        }
        return data(ColorSpace::Linear, false);
    }
    let has_albedo = asset.runtime_files().any(|f| f.role == FileRole::Albedo);
    data(
        if has_albedo {
            ColorSpace::Srgb
        } else {
            ColorSpace::Linear
        },
        false,
    )
}

/// Every placeable prototype, grouped by model, drawn as its model's first geometry.
fn scenery(index: &AssetIndex) -> SceneryTable {
    let blocker = |b: &assets::Blocker| Blocker {
        shape: match b.shape {
            Some(assets::BlockerShape::Ellipse) => BlockerShape::Ellipse,
            None => BlockerShape::Box,
        },
        width: b.width as f32,
        depth: b.depth as f32,
        x: b.x.unwrap_or(0.0) as f32,
        z: b.z.unwrap_or(0.0) as f32,
        yaw: b.yaw.unwrap_or(0.0) as f32,
    };
    let geometry = |model: &str| {
        index
            .models
            .iter()
            .find(|m| m.id.as_str() == model)
            .and_then(|m| m.geometry.first().cloned())
            .unwrap_or_default()
    };
    let prototypes = index
        .scenery
        .iter()
        .map(|s| SceneryPrototype {
            id: s.id.to_string(),
            model: geometry(s.model.as_str()),
            light: s.light.as_ref().map(|l| PointLight {
                position: [l.x as f32, l.y as f32, l.z as f32],
                color: hex_color(&l.color),
                intensity: l.intensity as f32,
                range: l.range as f32,
            }),
            blockers: s
                .blocker
                .iter()
                .chain(s.blockers.iter().flatten())
                .map(blocker)
                .collect(),
            hidden: s.editor_hidden == Some(true),
        })
        .collect();
    SceneryTable { prototypes }
}

/// `#rrggbb` as linear RGB.
fn hex_color(text: &str) -> [f32; 3] {
    let hex = text.trim_start_matches('#');
    std::array::from_fn(|i| {
        let c = hex
            .get(i * 2..i * 2 + 2)
            .and_then(|h| u8::from_str_radix(h, 16).ok())
            .unwrap_or(255);
        let c = f64::from(c) / 255.0;
        (if c <= 0.04045 {
            c / 12.92
        } else {
            libm::pow((c + 0.055) / 1.055, 2.4)
        }) as f32
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texture_params_follow_file_roles() {
        assert_eq!(image_params(FileRole::TeamMask).encoding, Encoding::R8);
        assert_eq!(image_params(FileRole::Image).color, ColorSpace::Srgb);
        assert!(image_params(FileRole::Normal).normal_map);
    }

    #[test]
    fn hex_colours_are_linear() {
        assert_eq!(hex_color("#ffffff"), [1.0; 3]);
        assert_eq!(hex_color("#000000"), [0.0; 3]);
    }
}
