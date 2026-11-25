//! Where the headless tools and `canopy check` find what they play and check: the data
//! folder's base package (its maps and campaigns), the player's campaigns (the user
//! folder's `campaigns/`, which the game's tools name) and the packages named on the
//! command line (`--package`): a campaign, a map, or a folder of maps such as the user
//! folder's `maps/`. Maps are found by id or by path, and play on the packages a match
//! layers ([`crate::kinds::match_packages`]). Campaigns are listed by
//! [`campaign::installed`], for the game's menus too (its `Paths::sources`).

use crate::{
    Content, Error, Errors,
    assets::Files,
    campaign::{self, Installed, Origin},
    map::{self, MAP_GROUPS, MapFile},
    package::{CAMPAIGN_EXTENSION, FORMAT, MAP_EXTENSION, Package},
};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

/// The group of a map found through a named package.
pub const NAMED_GROUP: &str = "package";

/// The data folder and the packages named beside it.
#[derive(Debug, Clone)]
pub struct Sources {
    pub data: PathBuf,
    /// Campaign packages, map packages and folders of map packages, in the order named.
    pub packages: Vec<PathBuf>,
    /// The folder of the player's installed campaigns (the user folder's `campaigns/`).
    pub player_campaigns: Option<PathBuf>,
}

impl Sources {
    pub fn new(data: impl Into<PathBuf>) -> Self {
        Self {
            data: data.into(),
            packages: Vec::new(),
            player_campaigns: None,
        }
    }

    /// The campaigns as the game lists them, with the named ones among the player's ahead
    /// of the installed ones: a named working copy wins over an installed campaign of its
    /// id.
    pub fn campaigns(&self) -> Result<Installed, Errors> {
        let mut player: Vec<PathBuf> = self
            .packages
            .iter()
            .filter(|p| has_extension(p, CAMPAIGN_EXTENSION))
            .cloned()
            .collect();
        if let Some(folder) = &self.player_campaigns {
            player.extend(campaign::package_folders(folder)?);
        }
        campaign::installed(&self.data, &player)
    }

    /// Every map: the base package's, then each named package's (a campaign's missions, a
    /// map, the maps below a folder). A named map with the id of an earlier one is an
    /// error: a tool would not know which is meant.
    pub fn maps(&self) -> Result<Vec<MapFile>, Errors> {
        let mut maps = map::library(&self.data)?;
        for path in &self.packages {
            let found = if has_extension(path, CAMPAIGN_EXTENSION) {
                campaign::open(path, Origin::Player)?.missions
            } else if has_extension(path, MAP_EXTENSION) {
                vec![named_map(path)?]
            } else if path.is_dir() {
                map::folder(path, NAMED_GROUP)?
            } else {
                return Err(Errors(vec![Error::new(
                    &path.display().to_string(),
                    "",
                    "not a campaign (.utcc), a map (.utcm) or a folder of maps",
                )]));
            };
            for file in found {
                if let Some(earlier) = maps.iter().find(|m| m.id == file.id) {
                    return Err(Errors(vec![Error::new(
                        &file.file,
                        "",
                        format!("map id {} is also used by {}", file.id, earlier.file),
                    )]));
                }
                maps.push(file);
            }
        }
        Ok(maps)
    }

    /// The map `name`: a map package's path, or the id of one of [`Self::maps`]. A map
    /// not found says which folders of the base's `maps/` the game does not read.
    pub fn map(&self, name: &str) -> Result<MapFile, String> {
        let path = Path::new(name);
        if has_extension(path, MAP_EXTENSION) && path.is_dir() {
            return named_map(path).map_err(|e| e.to_string());
        }
        let maps = self.maps().map_err(|e| format!("maps: {e}"))?;
        if let Some(found) = maps.into_iter().find(|m| m.id == name) {
            return Ok(found);
        }
        let mut message = format!("no map {name}");
        if !self.packages.is_empty() {
            message.push_str(" in the base or the named packages");
        }
        for folder in unread_groups(&self.data) {
            message.push_str(&format!(
                "\nnote: {folder} is not read (maps go in base/maps/{}, or pass the folder or map with --package)",
                MAP_GROUPS.join(", base/maps/")
            ));
        }
        Err(message)
    }

    /// The content a match on `map` plays: the base with the map's campaign and the map
    /// layered over it, or `base` when they change nothing. A load failure ends with
    /// [`build_note`].
    pub fn content_for(
        &self,
        map: &Path,
        base: &Arc<Content>,
        files: Files,
    ) -> Result<Arc<Content>, String> {
        let packages = crate::kinds::match_packages(&self.data, map).map_err(|e| e.to_string())?;
        match Content::layered(&packages, files) {
            None => Ok(base.clone()),
            Some(loaded) => loaded
                .map(Arc::new)
                .map_err(|e| format!("{}\n{}", e.to_string().trim_end(), build_note(&packages[0]))),
        }
    }

    /// The content a match on `map` plays, loaded on its own (one map, no base shared with
    /// others); a load failure ends with [`build_note`].
    pub fn content_of(&self, map: &Path, files: Files) -> Result<Arc<Content>, String> {
        let packages = crate::kinds::match_packages(&self.data, map).map_err(|e| e.to_string())?;
        Content::from_packages(&packages, files)
            .map(Arc::new)
            .map_err(|e| format!("{}\n{}", e.to_string().trim_end(), build_note(&packages[0])))
    }

    /// The base content alone; a load failure ends with [`build_note`].
    pub fn base_content(&self, files: Files) -> Result<Content, String> {
        let base = Package::open(&self.data.join(crate::BASE_DIR)).map_err(|e| e.to_string())?;
        Content::from_packages(std::slice::from_ref(&base), files)
            .map_err(|e| format!("{}\n{}", e.to_string().trim_end(), build_note(&base)))
    }

    /// What `canopy check <path>` checks of the campaign or map package at `path`, loaded
    /// as a match loads it: the campaign's own rules ([`campaign::validate`]) and each of
    /// its missions, or the map. The map checks that need the simulation are its
    /// (`canopy_sim::package_check`).
    pub fn target(&self, path: &Path, base: &Arc<Content>, files: Files) -> Target {
        let label = path.display().to_string();
        let mut target = Target {
            label: label.clone(),
            problems: Vec::new(),
            maps: Vec::new(),
        };
        let maps = if has_extension(path, CAMPAIGN_EXTENSION) {
            match campaign::open(path, Origin::Player) {
                Ok(c) => {
                    target
                        .problems
                        .extend(campaign::validate(&c, base).iter().map(Error::to_string));
                    c.missions
                }
                Err(errors) => {
                    target
                        .problems
                        .extend(errors.0.iter().map(Error::to_string));
                    return target;
                }
            }
        } else if has_extension(path, MAP_EXTENSION) {
            match named_map(path) {
                Ok(file) => vec![file],
                Err(errors) => {
                    target
                        .problems
                        .extend(errors.0.iter().map(Error::to_string));
                    return target;
                }
            }
        } else {
            target.problems.push(format!(
                "{label}: not a campaign (.utcc) or a map (.utcm) package"
            ));
            return target;
        };
        for file in maps {
            let loaded = file
                .load()
                .map_err(|e| e.to_string())
                .and_then(|map| Ok((map, self.content_for(&file.path, base, files)?)));
            target.maps.push((file, loaded));
        }
        target
    }
}

/// A map loaded with the content it plays on.
pub type Loaded = (map::UtcMap, Arc<Content>);

/// A package [`Sources::target`] opened for checking.
pub struct Target {
    /// The package's path as named.
    pub label: String,
    /// What is wrong with the package itself: its manifest, its campaign's rules.
    pub problems: Vec<String>,
    /// Its maps (a campaign's missions, or the map), each loaded with the content it plays
    /// on, or why it did not load.
    pub maps: Vec<(MapFile, Result<Loaded, String>)>,
}

fn has_extension(path: &Path, extension: &str) -> bool {
    path.extension().is_some_and(|e| e == extension)
}

/// The map package at `path`, found by name.
fn named_map(path: &Path) -> Result<MapFile, Errors> {
    let package = Package::open(path).map_err(|e| Errors(vec![e]))?;
    Ok(MapFile {
        id: package.id().to_string(),
        group: NAMED_GROUP,
        file: path.display().to_string(),
        path: path.to_path_buf(),
    })
}

/// The folders of the base package's `maps/` that are no map group ([`MAP_GROUPS`]):
/// the game and the tools never read the maps in them.
pub fn unread_groups(data: &Path) -> Vec<String> {
    let maps = data.join(crate::BASE_DIR).join("maps");
    let Ok(entries) = std::fs::read_dir(&maps) else {
        return Vec::new();
    };
    let mut unread: Vec<String> = entries
        .flatten()
        .filter(|e| e.path().is_dir())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|name| !name.starts_with('.') && !MAP_GROUPS.contains(&name.as_str()))
        .map(|name| format!("{}/maps/{name}", crate::BASE_DIR))
        .collect();
    unread.sort();
    unread
}

/// What a content load failure adds: the package format and game version this build
/// reads, and the base package's. A tool built before its data changed fails to load it
/// with errors about fields and variants it does not know; this names the mismatch when
/// the versions show it.
pub fn build_note(base: &Package) -> String {
    let built = env!("CARGO_PKG_VERSION");
    let found = &base.manifest;
    let mut note = format!(
        "note: this build reads package format {FORMAT} (game {built}); the data's base package is format {}, version {}",
        found.format, found.version
    );
    if found.version != built {
        note.push_str(": the build and the data are of different versions, so use the tools of the same release, or rebuild them");
    } else {
        note.push_str(": if the errors name fields or values the docs list, the build is older than the data, so rebuild it");
    }
    note
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest(dir: &Path, id: &str, kind: &str) {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(
            dir.join(crate::package::MANIFEST),
            format!(r#"{{"format": 1, "id": "{id}", "kind": "{kind}", "name": "{id}", "version": "1.0.0"}}"#),
        )
        .unwrap();
    }

    /// A map in a folder the game does not read is named when it is looked for, and a
    /// named package's maps are found by id and by path.
    #[test]
    fn maps_outside_the_groups_are_named_or_found() {
        let data = std::env::temp_dir().join(format!("canopy-sources-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data);
        manifest(&data.join("base"), "base", "base");
        manifest(&data.join("base/maps/skirmish/lake.utcm"), "lake", "map");
        manifest(&data.join("base/maps/mine/pond.utcm"), "pond", "map");
        let elsewhere = data.join("mine");
        manifest(&elsewhere.join("pool.utcm"), "pool", "map");
        let mut sources = Sources::new(&data);
        assert_eq!(sources.map("lake").unwrap().id, "lake");
        let missing = sources.map("pond").unwrap_err();
        assert!(missing.contains("base/maps/mine is not read"), "{missing}");
        assert!(sources.map("pool").is_err());
        sources.packages.push(elsewhere.clone());
        assert_eq!(
            sources.map("pool").unwrap().path,
            elsewhere.join("pool.utcm")
        );
        let by_path = elsewhere.join("pool.utcm");
        assert_eq!(
            Sources::new(&data)
                .map(by_path.to_str().unwrap())
                .unwrap()
                .id,
            "pool"
        );
        std::fs::remove_dir_all(&data).unwrap();
    }
}
