//! The map panel's generated previews (D176): a picture of everything it places or
//! paints that has no icon, rendered on a zinc stage by `canopy previews` into the
//! package's `previews/` folder, one small JPEG a key. The keys are here, so the panel
//! and the tool that renders them agree; the editor's tools without a window are here
//! too, for the tool to build its stage with.

use crate::Setup;
use serde_json::Value;

/// The package's folder of previews.
pub const DIR: &str = "previews";

/// A name as a file name: lowercase words joined by hyphens.
pub fn slug(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        if c.is_alphanumeric() {
            out.extend(c.to_lowercase());
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    out.trim_end_matches('-').to_string()
}

/// A piece of scenery (`scenery/<id>`).
pub fn scenery(id: &str) -> String {
    format!("scenery/{id}")
}

/// A patch recipe (`patch.<name>`).
pub fn patch(id: &str) -> String {
    format!("patch/{id}")
}

/// A scatter set (`scatter.<name>`).
pub fn scatter(id: &str) -> String {
    format!("scatter/{id}")
}

/// A ground layer, by its texture asset (`asset.terrain.<name>`).
pub fn soil(texture: &str) -> String {
    format!("soil/{texture}")
}

/// A grass kind of the biome, by its name.
pub fn grass(name: &str) -> String {
    format!("grass/{}", slug(name))
}

/// A wall face of the biome, by its name.
pub fn wall(name: &str) -> String {
    format!("wall/{}", slug(name))
}

/// A block kind, by its name.
pub fn kind(name: &str) -> String {
    format!("kind/{}", slug(name))
}

/// A water profile (`water.<name>`), or a biome's own water (`biome.<id>`).
pub fn water(id: &str) -> String {
    format!("water/{id}")
}

/// A base: `main` (a player's start) or `expansion`.
pub fn base(kind: &str) -> String {
    format!("base/{kind}")
}

/// What a biome lets the panels paint: its soils (D125: its ground layers, once each, by
/// their texture's name; the water's bed is the water's), its wall faces (its own, then
/// its others, a wall with a cliff kit by its kit's name) and its grass kinds (D127).
#[derive(Debug, Clone, Default)]
pub struct Layers {
    /// (value painted, name, texture asset).
    pub grounds: Vec<(u8, String, String)>,
    /// (value painted, name).
    pub walls: Vec<(u8, String)>,
    pub grasses: Vec<(u8, String)>,
}

impl Layers {
    pub fn of(biome: &canopy_render::environment::BiomeConfig) -> Self {
        let mut grounds: Vec<(u8, String, String)> = Vec::new();
        let mut seen: Vec<&str> = Vec::new();
        for (i, layer) in biome.terrain.ordered().iter().enumerate() {
            if i == 3 || seen.contains(&layer.albedo.as_str()) {
                continue;
            }
            seen.push(&layer.albedo);
            // Named by its words: "forest-soil-02-damp-brown" is Damp brown (a bare
            // "forest-soil-31" keeps its number).
            let id = layer.albedo.trim_start_matches("asset.terrain.");
            let words: Vec<&str> = id.split('-').collect();
            let numbered = words
                .iter()
                .position(|w| w.chars().all(|c| c.is_ascii_digit()));
            let name = match numbered {
                Some(at) if at + 1 < words.len() => words[at + 1..].join(" "),
                _ => words.join(" "),
            };
            let mut name = name.chars();
            let name = name
                .next()
                .map(|c| c.to_uppercase().chain(name).collect())
                .unwrap_or_default();
            grounds.push((i as u8, name, layer.albedo.clone()));
        }
        let walls = biome
            .blocks
            .as_ref()
            .map(|b| {
                let named = |kit: Option<&canopy_render::environment::KitLook>, wall: &str| {
                    kit.map(|k| k.name.clone())
                        .filter(|n| !n.is_empty())
                        .unwrap_or_else(|| wall.to_owned())
                };
                let wall = b
                    .cliff
                    .as_ref()
                    .map(|c| c.name.clone())
                    .filter(|n| !n.is_empty())
                    .unwrap_or_else(|| "The biome's wall".into());
                std::iter::once((0, named(b.kit.as_ref(), &wall)))
                    .chain(
                        b.walls
                            .iter()
                            .enumerate()
                            .map(|(i, w)| (i as u8 + 1, named(w.kit.as_ref(), &w.name))),
                    )
                    .collect()
            })
            .unwrap_or_default();
        let grasses = biome
            .grass
            .iter()
            .enumerate()
            .map(|(i, g)| (i as u8 + 1, g.name.clone()))
            .collect();
        Self {
            grounds,
            walls,
            grasses,
        }
    }
}

/// The editor's tools (its MCP server's) without a window or a GPU, on the package
/// `setup.base`: what a script or a tool runs to build maps as an agent would.
pub struct Tools {
    shell: crate::shell::Shell,
}

impl Tools {
    pub fn open(setup: Setup) -> Result<Self, String> {
        let package =
            canopy_content::package::Package::open(&setup.base).map_err(|e| e.to_string())?;
        Ok(Self {
            shell: crate::shell::Shell::new(Ok(package), setup.user, Some(setup.data)),
        })
    }

    /// Waits until the package has passed its check for the latest edits (the map tools
    /// read what it checked).
    pub fn settle(&mut self) -> Result<(), String> {
        let started = std::time::Instant::now();
        loop {
            self.shell.tick();
            if !self.shell.checking() && self.shell.checked_content().is_some() {
                return Ok(());
            }
            if started.elapsed() > std::time::Duration::from_secs(180) {
                return Err("the package's check did not finish".into());
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }

    /// Runs tool `name` with `args`, as an agent would.
    pub fn run(&mut self, name: &str, args: Value) -> Result<Value, String> {
        self.shell.run_tool(name, args)
    }
}
