//! The shell's answers to MCP's map tools: the same placing, brushes and documents as the
//! map view, on the map's session, each as one undo step.

use super::*;
use crate::map::tools::Tier;
use crate::map::view::{self as map_view, Docs};
use crate::mcp::{MapCreateArgs, MapPlaceArgs, Tool};
use serde_json::json;

mod curves;
mod patch;

impl Shell {
    pub(super) fn answer_map(&mut self, tool: Tool) -> Result<Value, String> {
        match tool {
            Tool::MapCreate(args) => self.create_map(args),
            Tool::MapInfo { map } => self.map_info(&map),
            Tool::MapPicture { map, scale } => {
                let root = self.map_root(&map)?;
                let colours = self
                    .data
                    .as_deref()
                    .map(crate::map::preview::player_colours)
                    .unwrap_or_default();
                let map = self.loaded_map(&root)?;
                let scale = scale.unwrap_or((1024 / map.size).max(1)).clamp(1, 4);
                let png = crate::map::picture::png(map, scale, &colours)?;
                use base64::Engine;
                Ok(json!({ "png": base64::engine::general_purpose::STANDARD.encode(png) }))
            }
            Tool::MapBlocks(args) => self.map_blocks(args),
            Tool::MapRamps(args) => self.map_ramps(args),
            Tool::MapOutlines(args) => self.map_outlines(args),
            Tool::MapRivers(args) => self.map_rivers(args),
            Tool::MapHills(args) => self.map_hills(args),
            Tool::MapShape(args) => self.map_shape(args),
            Tool::MapPaint(args) => self.map_paint(args),
            Tool::MapDetails(args) => self.map_details(args),
            Tool::MapScatter(args) => self.map_scatter(args),
            Tool::MapPatch(args) => self.map_patch(args),
            Tool::MapLights(args) => self.map_lights(args),
            Tool::MapPreview { map } => {
                let root = self.map_root(&map)?;
                let image = self.write_preview(&root)?;
                let mut png = Vec::new();
                image
                    .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
                    .map_err(|e| e.to_string())?;
                use base64::Engine;
                Ok(json!({ "png": base64::engine::general_purpose::STANDARD.encode(png) }))
            }
            Tool::MapPlace(args) => self.map_place(args),
            Tool::MapConvertBases(args) => self.map_convert_bases(args),
            Tool::MapRemove(args) => {
                let root = self.map_root(&args.map)?;
                self.loaded_map(&root)?;
                let docs = self.map_docs(&root)?;
                let what: Vec<&str> = match &args.what {
                    Some(what) => what.iter().map(String::as_str).collect(),
                    None => vec!["bases", "starts", "entities", "trees"],
                };
                let session = self.maps.get(&root).expect("loaded");
                match map_view::remove_area(session, &docs, args.x, args.z, args.radius, &what) {
                    Some(edit) => self.run_map_edit(&root, edit, false),
                    None => Ok(json!({ "removed": 0 })),
                }
            }
            Tool::MapAtmosphere(args) => {
                let root = self.map_root(&args.map)?;
                if let Some(id) = &args.atmosphere {
                    let content = self.content()?;
                    if !content.atmospheres.contains_key(id) {
                        let known: Vec<&String> = content.atmospheres.keys().collect();
                        return Err(format!("No atmosphere {id}; there are {known:?}"));
                    }
                }
                self.loaded_map(&root)?;
                let docs = self.map_docs(&root)?;
                let session = self.maps.get(&root).expect("loaded");
                let edit = crate::world::settings::environment_edit(
                    session,
                    &docs,
                    "Atmosphere",
                    &[("atmosphere", args.atmosphere.clone().map(Value::String))],
                );
                self.run_map_edit(&root, edit, false)
            }
            Tool::AtmosphereInfo { atmosphere } => self.atmosphere_info(&atmosphere),
            _ => Err("not a map tool".into()),
        }
    }

    /// What `atmosphere_info` answers.
    fn atmosphere_info(&mut self, id: &str) -> Result<Value, String> {
        let content = self.content()?;
        let document = content
            .atmospheres
            .get(id)
            .ok_or_else(|| format!("No atmosphere {id}"))?;
        // The file as written (a derived one names its base).
        let raw_base = content
            .files
            .get(id)
            .and_then(|f| std::fs::read(f).ok())
            .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
            .and_then(|v| v.get("base").cloned());
        let package = self.package.as_ref().map_err(Clone::clone)?.root.clone();
        let mut used_by = Vec::new();
        for group in std::fs::read_dir(package.join("maps"))
            .into_iter()
            .flatten()
            .flatten()
        {
            for entry in std::fs::read_dir(group.path())
                .into_iter()
                .flatten()
                .flatten()
            {
                let map = entry.path().join("map.json");
                let Some(value) = std::fs::read(&map)
                    .ok()
                    .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
                else {
                    continue;
                };
                let chosen = value
                    .pointer("/landscape/environment/atmosphere")
                    .and_then(Value::as_str);
                if chosen == Some(id) {
                    used_by.push(
                        entry
                            .file_name()
                            .to_string_lossy()
                            .trim_end_matches(".utcm")
                            .to_string(),
                    );
                }
            }
        }
        let biomes: Vec<&String> = content
            .biomes
            .iter()
            .filter(|(_, biome)| biome.get("atmosphere").and_then(Value::as_str) == Some(id))
            .map(|(b, _)| b)
            .collect();
        Ok(json!({
            "id": id,
            "name": document.get("name"),
            "description": document.get("description"),
            "base": raw_base,
            "light": crate::atmosphere::describe_light(document.get("light")),
            "bloom": document.get("bloom"),
            "fog": document.get("fog"),
            "weather": document.get("weather"),
            "defaultOfBiomes": biomes,
            "chosenByMaps": used_by,
        }))
    }

    /// Writes the preview of the map at `root` (as the editor holds it) into its package
    /// as `preview.webp`, at once.
    pub(crate) fn write_preview(&mut self, root: &str) -> Result<image::RgbaImage, String> {
        let trees = self
            .content()
            .map(|c| crate::map::tools::tree_kinds(&c))
            .unwrap_or_default();
        let package = self.package.as_ref().map_err(Clone::clone)?.root.clone();
        let data = self.data.clone();
        let map = self.loaded_map(root)?.clone();
        // The ground its biome generates from the blocks, as the game shows it.
        let map = data
            .zip(self.checked_content())
            .and_then(|(data, content)| {
                canopy_scene::Look::of_biome(&data, &content, map.biome.as_deref()).ok()
            })
            .and_then(|look| canopy_scene::generate::generate(&map, &look.biome))
            .map_or(map, |generated| generated.map);
        let is_tree = |asset: &str| {
            trees.iter().any(|t| t == asset) || asset.contains("pine") || asset.contains("tree")
        };
        let colours = self
            .data
            .as_deref()
            .map(crate::map::preview::player_colours)
            .unwrap_or_default();
        let image = crate::map::preview::render(&map, &colours, &is_tree)?;
        let bytes = crate::map::preview::webp(&image)?;
        let dir = package.join(root);
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        std::fs::write(dir.join("preview.webp"), bytes).map_err(|e| e.to_string())?;
        Ok(image)
    }

    /// The package path of the map an agent named by id or path.
    fn map_root(&self, name: &str) -> Result<String, String> {
        let name = name.trim_end_matches('/').trim_end_matches("/map.json");
        let workspace = self.workspaces.get(&Kind::Maps).ok_or("No maps library")?;
        let mut elements = Vec::new();
        workspace
            .library
            .nodes
            .iter()
            .for_each(|n| n.elements(&mut elements));
        elements
            .iter()
            .find(|e| e.id == name || e.path == name)
            .map(|e| e.path.clone())
            .ok_or_else(|| format!("No map {name}; list_elements with editor maps lists them"))
    }

    /// The map at `root`, loaded into its session.
    fn loaded_map(&mut self, root: &str) -> Result<&canopy_content::map::UtcMap, String> {
        self.load_map(root);
        let session = self.maps.get(root).ok_or("The map has no session")?;
        match (&session.map, &session.error) {
            (Some(map), _) => Ok(map),
            (None, Some(error)) => Err(error.clone()),
            (None, None) => Err("The map does not load".into()),
        }
    }

    fn map_docs(&mut self, root: &str) -> Result<Docs, String> {
        let store = self.store.as_mut().ok_or("No package")?;
        let mut get = |file: &str| {
            store
                .get(&format!("{root}/{file}"))
                .ok()
                .flatten()
                .cloned()
                .ok_or_else(|| format!("{root}/{file} does not read"))
        };
        Ok(Docs {
            map: get("map.json")?,
            scenery: get("scenery.json")?,
            package: get("package.json").unwrap_or(Value::Null),
            details: get(canopy_content::map::package::DETAILS_FILE).is_ok(),
            patches: get(canopy_content::map::package::PATCHES_FILE).is_ok(),
            script: get(canopy_content::map::package::MISSION_SCRIPT)
                .ok()
                .and_then(|v| v.as_str().map(str::to_string)),
        })
    }

    pub(super) fn content(&self) -> Result<Arc<canopy_content::Content>, String> {
        self.checker
            .as_ref()
            .and_then(|c| c.content().cloned())
            .ok_or_else(|| "The package has not passed a check yet; see problems".into())
    }

    /// Runs a map step; `own` when the session already shows it (strokes).
    fn run_map_edit(&mut self, root: &str, edit: Edit, own: bool) -> Result<Value, String> {
        let label = edit.label.clone();
        let commands = edit.commands.len();
        let store = self.store.as_mut().ok_or("No package")?;
        let result = store.run_merging(&edit.label, edit.context, edit.commands, None);
        if let Err(error) = result {
            // The session may hold a change the store refused: load it again.
            if let Some(session) = self.maps.get_mut(root) {
                session.own = false;
                session.loaded_at = None;
            }
            return Err(error.to_string());
        }
        if !own && let Some(session) = self.maps.get_mut(root) {
            session.own = false;
            // An edit after which the map no longer loads is not done: it is taken back
            // and the reason given, never answered as a success.
            let loaded_before = session.error.is_none() && session.map.is_some();
            self.load_map(root);
            if let Some(error) = self
                .maps
                .get(root)
                .and_then(|s| s.error.clone())
                .filter(|_| loaded_before)
            {
                self.undo();
                self.load_map(root);
                return Err(format!(
                    "{label} was taken back: the map would no longer load ({error})"
                ));
            }
        }
        Ok(json!({ "done": label, "commands": commands }))
    }

    fn create_map(&mut self, args: MapCreateArgs) -> Result<Value, String> {
        let content = self.content()?;
        let folder = args.folder.unwrap_or_else(|| "skirmish".into());
        let folder = folder.trim_matches('/');
        let root = format!("maps/{folder}/{}.utcm", args.id);
        let store = self.store.as_mut().ok_or("No package")?;
        if matches!(store.get(&format!("{root}/map.json")), Ok(Some(_))) {
            return Err(format!("{root} already exists"));
        }
        let version = self
            .package
            .as_ref()
            .map(|p| p.manifest.version.to_string())
            .map_err(Clone::clone)?;
        let name = args.name.unwrap_or_else(|| args.id.clone());
        let biome = args
            .biome
            .unwrap_or_else(|| content.rules.default_biome.clone());
        let commands = crate::map::new_map(
            &content,
            &version,
            folder,
            &args.id,
            &name,
            args.size.unwrap_or(512),
            &biome,
        )?;
        let context = Context {
            editor: Kind::Maps,
            document: format!("{root}/map.json"),
            pointer: None,
        };
        store
            .run(&format!("Create map {}", args.id), context, commands)
            .map_err(|e| e.to_string())?;
        if let Ok(package) = self.package.clone() {
            self.refresh_libraries(&package);
        }
        Ok(json!({ "created": root }))
    }

    fn map_blocks(&mut self, args: crate::mcp::MapBlocksArgs) -> Result<Value, String> {
        use crate::world::{BlockOp, BlockTool};
        use canopy_content::map::blocks::{BlockKind, Blocks};
        let root = self.map_root(&args.map)?;
        self.loaded_map(&root)?;
        let session = self.maps.get_mut(&root).expect("loaded");
        if let Some(symmetry) = &args.symmetry {
            use crate::world::Symmetry;
            session.blocks.symmetry = match symmetry.as_str() {
                "off" | "none" => Symmetry::None,
                "point" => Symmetry::Point,
                "x" => Symmetry::MirrorX,
                "z" => Symmetry::MirrorZ,
                other => return Err(format!("No symmetry {other}: off, point, x or z")),
            };
        }
        let op = args.op.to_lowercase();
        let mut note: Option<String> = None;
        let edit = if op == "flat" {
            crate::world::flatten(session)
        } else if op == "ramp" || op == "unramp" {
            use crate::world::ramp::{self, Footprint, Stamp};
            let blocks = crate::world::blocks_of(session).ok_or("The map has no blocks")?;
            let at = args
                .at
                .ok_or("ramp and unramp need at: the world point (x, z) of the ramp")?;
            let reverse = op == "unramp";
            let mut stamp = Stamp::default();
            if let Some(name) = &args.direction {
                stamp.dir = ramp::direction(name)
                    .ok_or_else(|| format!("No direction {name}: n, ne, e, se, s, sw, w or nw"))?;
            } else if !reverse {
                return Err("ramp needs direction: n, ne, e, se, s, sw, w or nw".into());
            }
            stamp.width = args
                .width
                .unwrap_or(stamp.width)
                .clamp(ramp::LEAST, ramp::MOST);
            stamp.length = args
                .length
                .unwrap_or(stamp.length)
                .clamp(ramp::LEAST, ramp::MOST);
            let (x, z) = blocks.column_at(at[0], at[1]);
            if reverse && ramp::region(&blocks, x, z).is_empty() {
                return Err(format!("No ramp at {}, {}", at[0], at[1]));
            }
            if !reverse {
                // Refused with the reason; a twin that does not fit is left out, and said.
                ramp::check(&blocks, &Footprint::at(stamp, at)).map_err(str::to_string)?;
                let symmetry = session.blocks.symmetry;
                if symmetry != crate::world::Symmetry::None {
                    let twin = Footprint::at(stamp, at).mirrored(symmetry, blocks.side as i32);
                    if let Err(why) = ramp::check(&blocks, &twin) {
                        note = Some(format!("The mirror's ramp was left out: {why}"));
                    }
                }
            }
            let column = blocks.column_at(at[0], at[1]);
            crate::world::apply(
                session,
                &BlockOp {
                    reverse,
                    point: Some(at),
                    ramp: stamp,
                    ..BlockOp::new(BlockTool::Ramp, column, column)
                },
            )
        } else {
            let blocks = crate::world::blocks_of(session).ok_or("The map has no blocks")?;
            let column = |p: [f32; 2]| Blocks::column_at(&blocks, p[0], p[1]);
            let mut points = args.points.clone().unwrap_or_default();
            // unslope may name one point on the hill as `at`: the middle of the cell it
            // lies in, which the footprint (cells whose middles are within half a cell)
            // always takes, even for a point on a cell corner.
            if op == "unslope"
                && points.is_empty()
                && let Some(at) = args.at
            {
                points.push([at[0].floor() + 0.5, at[1].floor() + 0.5]);
            }
            // A single block (cut, uncut) may be given as `to` alone.
            let from = args
                .from
                .or_else(|| points.first().copied())
                .or(args.to)
                .ok_or("from (or points, or to) is needed")?;
            let to = args.to.unwrap_or(from);
            let clear = args.kind.as_deref() == Some("none");
            let kind = match args.kind.as_deref().unwrap_or("ground") {
                "none" => BlockKind::Ground,
                "ground" => BlockKind::Ground,
                "wall" | "forest" => BlockKind::Wall,
                "rock" => BlockKind::Rock,
                "shallow" => BlockKind::Shallow,
                "deep" => BlockKind::Deep,
                "ice" => BlockKind::Ice,
                "void" => BlockKind::Void,
                other => {
                    return Err(format!(
                        "No kind {other}: ground, wall, rock, shallow, deep, ice, void or none"
                    ));
                }
            };
            let (tool, reverse) = match op.as_str() {
                "raise" => (BlockTool::Raise, false),
                "lower" => (BlockTool::Raise, true),
                "level" => (BlockTool::Level, false),
                "paint" => (BlockTool::Paint, false),
                "cut" => (BlockTool::Cut, false),
                "uncut" => (BlockTool::Cut, true),
                "cells" | "fill" => (BlockTool::Cells, clear),
                "uncells" => (BlockTool::Cells, true),
                "round" => (BlockTool::Round, false),
                "unround" => (BlockTool::Round, true),
                "slope" => (BlockTool::Slope, false),
                "unslope" => (BlockTool::Slope, true),
                other => {
                    return Err(format!(
                        "No op {other}: flat, raise, lower, level, paint, ramp, unramp, cut, uncut, cells, uncells, fill, round, unround, slope, unslope"
                    ));
                }
            };
            let mode = match args.mode.as_deref() {
                None => crate::world::slope::SlopeMode::default(),
                Some(name) => crate::world::slope::SlopeMode::named(name)
                    .ok_or_else(|| format!("No slope mode {name}: rise, sink or meet"))?,
            };
            if tool == BlockTool::Slope && points.is_empty() {
                return Err("slope needs points (a stroke across an edge, or with fill an outline); unslope points or at (a point on the hill)".into());
            }
            let path = points.clone();
            if tool == BlockTool::Cells && path.is_empty() {
                return Err("cells and fill need points".into());
            }
            let block_op = BlockOp {
                reverse,
                kind,
                level: args.level,
                point: args.corner,
                brush: !points.is_empty(),
                path,
                // unslope levels the hills its points touch, whole; cells brush finely.
                radius: args.radius.unwrap_or(match tool {
                    _ if op == "unslope" => 0.0,
                    BlockTool::Cells => 1.0,
                    _ => 6.0,
                }),
                fill: op == "fill" || args.fill.unwrap_or(false),
                slope: mode,
                ..BlockOp::new(tool, column(from), column(to))
            };
            // What a slope stroke says: why it widened, or why it did nothing.
            if tool == BlockTool::Slope {
                let mut trial = blocks.clone();
                note = crate::world::slope::stroke(&mut trial, &block_op).note;
            }
            crate::world::apply(session, &block_op)
        };
        let result = match edit {
            Some(edit) => self.run_map_edit(&root, edit, true),
            None => Ok(json!({ "done": "nothing changed" })),
        };
        match (result, note) {
            (Ok(Value::Object(mut fields)), Some(note)) => {
                fields.insert("note".into(), Value::String(note));
                Ok(Value::Object(fields))
            }
            (result, _) => result,
        }
    }

    /// The map's ramps (D160): list, place, change, remove, each as the editor does.
    fn map_ramps(&mut self, args: crate::mcp::MapRampsArgs) -> Result<Value, String> {
        use canopy_content::map::ramp::{Edges, Stamp};
        let root = self.map_root(&args.map)?;
        self.loaded_map(&root)?;
        let session = self.maps.get_mut(&root).expect("loaded");
        if let Some(symmetry) = &args.symmetry {
            use crate::world::Symmetry;
            session.blocks.symmetry = match symmetry.as_str() {
                "off" | "none" => Symmetry::None,
                "point" => Symmetry::Point,
                "x" => Symmetry::MirrorX,
                "z" => Symmetry::MirrorZ,
                other => return Err(format!("No symmetry {other}: off, point, x or z")),
            };
        }
        let blocks = crate::world::blocks_of(session).ok_or("The map has no blocks")?;
        let edges = match args.edges.as_deref() {
            None => None,
            Some(name) => Some(
                Edges::named(name)
                    .ok_or_else(|| format!("No edges {name}: straight or natural"))?,
            ),
        };
        let list = |blocks: &canopy_content::map::blocks::Blocks| -> Value {
            blocks
                .ramps
                .iter()
                .enumerate()
                .map(|(i, r)| {
                    let laid = r.laid(blocks);
                    let mut value = serde_json::to_value(r).unwrap_or_default();
                    value["index"] = json!(i);
                    value["levels"] = json!([laid.top, laid.bottom]);
                    value
                })
                .collect()
        };
        // The ramp a change or a removal is about.
        let which = |blocks: &canopy_content::map::blocks::Blocks| -> Result<usize, String> {
            match (args.index, args.at) {
                (Some(i), _) if i < blocks.ramps.len() => Ok(i),
                (Some(i), _) => Err(format!("No ramp {i}: the map has {}", blocks.ramps.len())),
                (None, Some(at)) => blocks
                    .ramp_under(at[0], at[1])
                    .ok_or_else(|| format!("No ramp at {}, {}", at[0], at[1])),
                (None, None) => Err("index or at is needed".into()),
            }
        };
        let op = args.op.to_lowercase();
        let edit = match op.as_str() {
            "list" => return Ok(json!({ "ramps": list(&blocks) })),
            "place" => {
                let at = args
                    .at
                    .ok_or("place needs at: a world point near a cliff's edge")?;
                let defaults = Stamp::default();
                let stamp = Stamp {
                    width: args.width.unwrap_or(defaults.width),
                    length: args.length.unwrap_or(defaults.length),
                    cut: args.cut.unwrap_or(defaults.cut),
                    edges: edges.unwrap_or(defaults.edges),
                };
                match crate::world::ramps::locate(&blocks, at, stamp) {
                    Some((r, Ok(_))) => crate::world::place_ramp(session, r),
                    Some((_, Err(why))) => return Err(why),
                    None => return Err(format!("No cliff edge near {}, {}", at[0], at[1])),
                }
            }
            "change" => {
                let i = which(&blocks)?;
                let old = blocks.ramps[i].stamp();
                let length = args.length.unwrap_or(old.length);
                let stamp = Stamp {
                    width: args.width.unwrap_or(old.width),
                    length,
                    cut: args.cut.unwrap_or(old.cut).min(length),
                    edges: edges.unwrap_or(old.edges),
                };
                crate::world::change_ramp(session, i, stamp)?
            }
            "remove" => {
                let i = which(&blocks)?;
                crate::world::remove_ramp(session, i)
            }
            other => return Err(format!("No op {other}: list, place, change or remove")),
        };
        let result = match edit {
            Some(edit) => self.run_map_edit(&root, edit, true)?,
            None => json!({ "done": "nothing changed" }),
        };
        let session = self.maps.get(&root).expect("loaded");
        let after = crate::world::blocks_of(session).ok_or("The map has no blocks")?;
        let mut result = result;
        result["ramps"] = list(&after);
        Ok(result)
    }

    /// The map's outlines (D191): list, create, change, remove, reorder, reroll, skirt, each as
    /// the editor's Outline tool does.
    fn map_outlines(&mut self, args: crate::mcp::MapOutlinesArgs) -> Result<Value, String> {
        use crate::world::outlines::{self, Change};
        use canopy_content::map::outline::OutlineKind;
        let root = self.map_root(&args.map)?;
        self.loaded_map(&root)?;
        let session = self.maps.get_mut(&root).expect("loaded");
        if let Some(symmetry) = &args.symmetry {
            use crate::world::Symmetry;
            session.blocks.symmetry = match symmetry.as_str() {
                "off" | "none" => Symmetry::None,
                "point" => Symmetry::Point,
                "x" => Symmetry::MirrorX,
                "z" => Symmetry::MirrorZ,
                other => return Err(format!("No symmetry {other}: off, point, x or z")),
            };
        }
        let kind = match args.kind.as_deref() {
            None => None,
            Some(name) => Some(
                OutlineKind::named(name)
                    .ok_or_else(|| format!("No kind {name}: ground, closed, void or water"))?,
            ),
        };
        let list = |session: &crate::map::Session| -> Value {
            let Some(blocks) = crate::world::blocks_of(session) else {
                return json!([]);
            };
            blocks
                .outlines
                .iter()
                .enumerate()
                .map(|(i, o)| {
                    let mut value = serde_json::to_value(o).unwrap_or_default();
                    value["index"] = json!(i);
                    curves::outline_extras(&blocks, o, &mut value);
                    value
                })
                .collect()
        };
        // Lakes and ramps on outlines (D191): their own commits.
        if let Some((edit, made)) = self.map_outline_curves(&root, &args)? {
            let mut result = match edit {
                Some(edit) => self.run_map_edit(&root, edit, true)?,
                None => json!({ "done": "nothing changed" }),
            };
            let session = self.maps.get(&root).expect("loaded");
            result["outlines"] = list(session);
            if let Some(id) = made {
                result["id"] = json!(id);
            }
            return Ok(result);
        }
        let session = self.maps.get_mut(&root).expect("loaded");
        let id = || {
            args.id
                .clone()
                .ok_or_else(|| "id is needed: the outline's, from list".to_string())
        };
        let op = args.op.to_lowercase();
        let mut made = None;
        let edit = match op.as_str() {
            "list" => return Ok(json!({ "outlines": list(session) })),
            "create" => {
                let points = args
                    .points
                    .as_ref()
                    .ok_or("create needs points: at least 3 [x, z] in world metres")?;
                let sharp = args.sharp.clone().unwrap_or_default();
                let (edit, id) = outlines::create(
                    session,
                    points,
                    args.level.unwrap_or(2),
                    kind.unwrap_or_default(),
                    &sharp,
                )?;
                made = Some(id);
                edit
            }
            "change" => {
                let id = id()?;
                let mut changes = Vec::new();
                if let Some(points) = &args.points {
                    changes.push(Change::Points(points.clone()));
                }
                if let Some(sharp) = &args.sharp {
                    changes.push(Change::Corners(sharp.clone()));
                }
                if let Some(level) = args.level {
                    changes.push(Change::Level(level));
                }
                if let Some(kind) = kind {
                    changes.push(Change::Kind(kind));
                }
                if changes.is_empty() {
                    return Err("change needs points, sharp, level or kind".into());
                }
                outlines::change_all(session, &id, changes)?
            }
            "remove" => outlines::remove(session, &id()?)?,
            "reorder" => {
                let to = args.to.ok_or("reorder needs to: the place in the stack")?;
                outlines::reorder(session, &id()?, to)?
            }
            "reroll" => {
                let point = args
                    .point
                    .ok_or("reroll needs point: the control point its stretch runs from")?;
                outlines::change(session, &id()?, Change::Reroll(point))?
            }
            "skirt" => {
                let point = args
                    .point
                    .ok_or("skirt needs point: the control point its stretch runs from")?;
                let on = args.skirt.ok_or("skirt needs skirt: true or false")?;
                outlines::change(session, &id()?, Change::Skirt(point, on))?
            }
            other => {
                return Err(format!(
                    "No op {other}: list, create, change, remove, reorder, reroll, skirt, add_ramp, \
                     change_ramp or remove_ramp"
                ));
            }
        };
        let mut result = match edit {
            Some(edit) => self.run_map_edit(&root, edit, true)?,
            None => json!({ "done": "nothing changed" }),
        };
        let session = self.maps.get(&root).expect("loaded");
        result["outlines"] = list(session);
        if let Some(id) = made {
            result["id"] = json!(id);
        }
        Ok(result)
    }

    fn map_shape(&mut self, args: crate::mcp::MapShapeArgs) -> Result<Value, String> {
        use crate::world::sculpt::{Brush, Sculpt};
        use crate::world::{BlockOp, BlockTool, Symmetry};
        let root = self.map_root(&args.map)?;
        self.loaded_map(&root)?;
        let session = self.maps.get_mut(&root).expect("loaded");
        if let Some(symmetry) = &args.symmetry {
            session.blocks.symmetry = match symmetry.as_str() {
                "off" | "none" => Symmetry::None,
                "point" => Symmetry::Point,
                "x" => Symmetry::MirrorX,
                "z" => Symmetry::MirrorZ,
                other => return Err(format!("No symmetry {other}: off, point, x or z")),
            };
        }
        let op = args.op.to_lowercase();
        let edit = if op == "set" {
            let from = args
                .from
                .ok_or("set needs from (a world point) and values")?;
            let values = args.values.ok_or("set needs values: rows of centimetres")?;
            crate::world::set_shape(session, from, &values)
        } else {
            let brush = Brush::named(&op).ok_or_else(|| {
                format!("No op {op}: raise, lower, smooth, flatten, reset, roughen or set")
            })?;
            let points = args
                .points
                .clone()
                .ok_or("points (the stroke) are needed")?;
            let first = *points.first().ok_or("points (the stroke) are needed")?;
            let blocks = crate::world::blocks_of(session).ok_or("The map has no blocks")?;
            let column = blocks.column_at(first[0], first[1]);
            let sculpt = Sculpt {
                brush,
                amount: args.amount.unwrap_or(100.0),
                strength: args.strength.unwrap_or(1.0),
                falloff: args.falloff.unwrap_or(0.6),
                height: args.height,
                seed: args.seed.unwrap_or(1),
                noise: 0.0,
            };
            crate::world::apply(
                session,
                &BlockOp {
                    path: points,
                    brush: true,
                    radius: args.radius.unwrap_or(12.0),
                    sculpt: Some(sculpt),
                    ..BlockOp::new(BlockTool::Shape, column, column)
                },
            )
        };
        match edit {
            Some(edit) => self.run_map_edit(&root, edit, true),
            None => Ok(json!({ "done": "nothing changed" })),
        }
    }

    /// The soils the Ground brush paints on the map at `root` (value painted, name,
    /// texture): the panel's, or read as a scene would read the biome.
    fn ground_layers(&mut self, root: &str) -> Result<Vec<(u8, String, String)>, String> {
        let content = self.content()?;
        let data = self.data.clone();
        let session = self.maps.get(root).ok_or("The map has no session")?;
        if !session.blocks.grounds.is_empty() {
            return Ok(session.blocks.grounds.clone());
        }
        let map = session.map.as_ref().ok_or("The map does not load")?;
        let data = data.ok_or("No data folder")?;
        let look = canopy_scene::Look::for_map(&data, &content, map, None, None)
            .map_err(|e| e.to_string())?;
        Ok(crate::previews::Layers::of(&look.biome).grounds)
    }

    /// The Ground brush's tool (D188): the biome's soils, or a soil painted along a stroke
    /// or inside a polygon (or everything taken back towards the base), as the brush does;
    /// one undo step.
    fn map_paint(&mut self, args: crate::mcp::MapPaintArgs) -> Result<Value, String> {
        use crate::world::sculpt::Sculpt;
        use crate::world::{BlockOp, BlockTool, Symmetry};
        let root = self.map_root(&args.map)?;
        self.loaded_map(&root)?;
        let layers = self.ground_layers(&root)?;
        if args
            .op
            .as_deref()
            .is_some_and(|o| o.eq_ignore_ascii_case("list"))
        {
            let soils: Vec<Value> = layers
                .iter()
                .map(|(v, name, texture)| json!({ "layer": v, "name": name, "texture": texture }))
                .collect();
            return Ok(json!({
                "soils": soils,
                "note": "layer 0 is the base: it takes whatever the painted soils leave",
            }));
        }
        let erase = args.erase.unwrap_or(false);
        let layer: u8 = match &args.layer {
            None if erase => 0,
            None => return Err("layer is needed (op list names the soils)".into()),
            Some(v) => {
                let named = |n: &str| {
                    layers.iter().find(|(_, name, texture)| {
                        texture == n
                            || name.eq_ignore_ascii_case(n)
                            || texture
                                .trim_start_matches("asset.terrain.")
                                .eq_ignore_ascii_case(n)
                    })
                };
                match v {
                    Value::Number(n) => {
                        let i = n.as_u64().ok_or("layer: a whole number")?;
                        if i != 0 && !layers.iter().any(|(v, ..)| u64::from(*v) == i) {
                            return Err(format!("No soil layer {i}; op list names them"));
                        }
                        i as u8
                    }
                    Value::String(n) => named(n)
                        .map(|(v, ..)| *v)
                        .ok_or_else(|| format!("No soil {n}; op list names them"))?,
                    _ => return Err("layer: an index or a texture id or name".into()),
                }
            }
        };
        let (path, fill) = match (&args.fill, &args.points) {
            (Some(polygon), _) if polygon.len() >= 3 => (polygon.clone(), true),
            (Some(_), _) => return Err("fill needs at least 3 points".into()),
            (None, Some(points)) if !points.is_empty() => (points.clone(), false),
            _ => return Err("points (the stroke) or fill (a polygon) are needed".into()),
        };
        let session = self.maps.get_mut(&root).expect("loaded");
        if let Some(symmetry) = &args.symmetry {
            session.blocks.symmetry = match symmetry.as_str() {
                "off" | "none" => Symmetry::None,
                "point" => Symmetry::Point,
                "x" => Symmetry::MirrorX,
                "z" => Symmetry::MirrorZ,
                other => return Err(format!("No symmetry {other}: off, point, x or z")),
            };
        }
        let op = BlockOp {
            path,
            brush: !fill,
            fill,
            radius: args.radius.unwrap_or(3.0).clamp(0.25, 64.0),
            reverse: erase,
            ground: layer,
            sculpt: Some(Sculpt {
                strength: args.strength.unwrap_or(0.5).clamp(0.0, 1.0),
                falloff: args.falloff.unwrap_or(0.6).clamp(0.0, 1.0),
                noise: args.noise.unwrap_or(0.0).clamp(0.0, 1.0),
                ..Sculpt::default()
            }),
            ..BlockOp::new(BlockTool::Ground, (0, 0), (0, 0))
        };
        match crate::world::apply(session, &op) {
            Some(edit) => self.run_map_edit(&root, edit, true),
            None => Ok(json!({ "done": "nothing changed" })),
        }
    }

    /// The Detail brush's tool (D133): the biome's sets, a stroke laid or erased as the
    /// brush does, or details placed exactly; one undo step.
    fn map_details(&mut self, args: crate::mcp::MapDetailsArgs) -> Result<Value, String> {
        use crate::world::Symmetry;
        use crate::world::detail::{self, Brush, Pick};
        let content = self.content()?;
        let root = self.map_root(&args.map)?;
        self.loaded_map(&root)?;
        let exists = self.map_docs(&root)?.details;
        let data = self.data.clone();
        let session = self.maps.get_mut(&root).expect("loaded");
        if let Some(symmetry) = &args.symmetry {
            session.blocks.symmetry = match symmetry.as_str() {
                "off" | "none" => Symmetry::None,
                "point" => Symmetry::Point,
                "x" => Symmetry::MirrorX,
                "z" => Symmetry::MirrorZ,
                other => return Err(format!("No symmetry {other}: off, point, x or z")),
            };
        }
        let map = session.map.as_ref().ok_or("The map does not load")?;
        // The biome's sets: the built scene's, else read as a scene would read them.
        let sets = match detail::sets(session) {
            Some(scene) => scene.light.biome.details.clone(),
            None => {
                let data = data.ok_or("No data folder")?;
                canopy_scene::Look::for_map(&data, &content, map, None, None)
                    .map_err(|e| e.to_string())?
                    .biome
                    .details
            }
        };
        let before = &map.authoring.details;
        let op = args.op.to_lowercase();
        if op == "list" {
            let sets: Vec<Value> = sets
                .iter()
                .map(|set| {
                    let groups: Vec<Value> = set
                        .groups()
                        .into_iter()
                        .map(|group| {
                            let pieces: Vec<Value> = set
                                .pieces
                                .iter()
                                .filter(|p| p.group == group)
                                .map(|p| json!({ "name": p.name, "size": p.size }))
                                .collect();
                            json!({ "group": group, "pieces": pieces })
                        })
                        .collect();
                    json!({ "id": set.id, "name": set.name, "groups": groups })
                })
                .collect();
            return Ok(json!({ "sets": sets, "details": before.len() }));
        }
        if let Some(id) = &args.set
            && !sets.iter().any(|s| s.id == *id)
        {
            let known: Vec<&str> = sets.iter().map(|s| s.id.as_str()).collect();
            return Err(format!("No detail set {id}: {}", known.join(", ")));
        }
        let mut brush = Brush {
            set: args.set.clone().unwrap_or_default(),
            pick: Pick::Eraser,
            radius: args.radius.unwrap_or(2.0).max(0.0),
            density: args.density.unwrap_or(0.2).clamp(0.0, 1.0),
            size: args.size.unwrap_or(1.0).clamp(0.1, 10.0),
            vary: args.vary.unwrap_or(1.0).clamp(0.0, 1.0),
            turn: args.turn.unwrap_or(180.0).clamp(0.0, 180.0),
            seed: args.seed.unwrap_or(1),
            ..Brush::default()
        };
        let set = brush
            .set(&sets)
            .ok_or("This map's biome has no ground details")?;
        if let Some(pick) = &args.pick {
            let group = set
                .groups()
                .into_iter()
                .find(|g| g.eq_ignore_ascii_case(pick));
            brush.pick = match group {
                Some(group) => Pick::Group(group.to_string()),
                None if set.piece(pick).is_some() => Pick::Piece(pick.clone()),
                None => {
                    return Err(format!(
                        "No group or piece {pick} in {}: its groups are {} (list names the pieces)",
                        set.id,
                        set.groups().join(", ")
                    ));
                }
            };
        }
        let details = match op.as_str() {
            "scatter" | "erase" => {
                let erase = op == "erase";
                if !erase && args.pick.is_none() {
                    return Err("scatter needs pick: a group or a piece (list names them)".into());
                }
                let points = args.points.clone().unwrap_or_default();
                let last = *points.last().ok_or("points (the stroke) are needed")?;
                let (symmetry, size) = (session.blocks.symmetry, map.size);
                let mirror =
                    |p: [f32; 2]| (symmetry != Symmetry::None).then(|| symmetry.point(p, size));
                detail::after(&brush, &sets, before, &points, last, erase, mirror)
                    .ok_or("This map's biome has no ground details")?
            }
            "place" => {
                let items = args.items.as_deref().unwrap_or_default();
                if items.is_empty() {
                    return Err("place needs items: {piece, x, z, yaw, size}".into());
                }
                let round = |v: f64| (v * 100.0).round() / 100.0;
                let mut details = before.clone();
                for item in items {
                    let (_, piece) = set
                        .piece(&item.piece)
                        .ok_or_else(|| format!("No piece {} in {}", item.piece, set.id))?;
                    let middle = f64::from(piece.size[0] + piece.size[1]) * 0.5;
                    let yaw = item.yaw.unwrap_or(0.0).rem_euclid(360.0);
                    let yaw = if yaw > 180.0 { yaw - 360.0 } else { yaw };
                    details.push(canopy_content::map::Detail {
                        set: set.id.clone(),
                        piece: piece.name.clone(),
                        x: round(item.x),
                        z: round(item.z),
                        yaw: round(yaw.to_radians()),
                        size: round(item.size.unwrap_or(middle).clamp(0.02, 64.0)),
                        patch: None,
                    });
                }
                details
            }
            other => return Err(format!("No op {other}: list, scatter, place or erase")),
        };
        if details.len() > canopy_content::map::MAX_DETAILS {
            return Err(format!(
                "A map holds at most {} details",
                canopy_content::map::MAX_DETAILS
            ));
        }
        if details == *before {
            return Ok(json!({ "done": "nothing changed", "details": before.len() }));
        }
        let (was, now) = (before.len(), details.len());
        let label = if now < was {
            "Erase details"
        } else {
            "Lay details"
        };
        let edit = detail::step(session, label, exists, &details);
        let mut result = self.run_map_edit(&root, edit, false)?;
        if let Value::Object(fields) = &mut result {
            fields.insert("details".into(), json!(now));
            if now >= was {
                fields.insert("laid".into(), json!(now - was));
            } else {
                fields.insert("erased".into(), json!(was - now));
            }
        }
        Ok(result)
    }

    /// The Scatter brush's tool (D164): the sets, or a stroke laid or erased as the brush
    /// does; one undo step.
    fn map_scatter(&mut self, args: crate::mcp::MapScatterArgs) -> Result<Value, String> {
        use crate::world::Symmetry;
        use crate::world::scatter::{self, Brush, Ground, Lay, Mode};
        let content = self.content()?;
        let op = args.op.to_lowercase();
        let infos = scatter::infos(&content);
        if op == "list" {
            let sets: Vec<Value> = infos
                .iter()
                .map(|s| {
                    let set = &content.scatter[&s.id];
                    json!({
                        "id": s.id,
                        "name": s.name,
                        "scale": set.scale(),
                        "onClosed": set.on_closed(),
                        "pieces": set.pieces.iter().map(|p| json!({
                            "scenery": p.scenery,
                            "weight": p.weight(),
                            "scale": p.scale_in(set),
                        })).collect::<Vec<_>>(),
                    })
                })
                .collect();
            return Ok(json!({ "sets": sets }));
        }
        if op != "scatter" && op != "erase" {
            return Err(format!("No op {op}: list, scatter or erase"));
        }
        let wanted = args
            .set
            .as_deref()
            .ok_or("set is needed (list names them)")?;
        let set = content
            .scatter
            .values()
            .find(|s| s.id == wanted || s.name.eq_ignore_ascii_case(wanted))
            .ok_or_else(|| {
                let known: Vec<&str> = content.scatter.keys().map(String::as_str).collect();
                format!("No scatter set {wanted}: {}", known.join(", "))
            })?;
        let mode = match args.mode.as_deref() {
            None => Mode::Area,
            Some(name) => Mode::named(name)
                .ok_or_else(|| format!("No mode {name}: area, rim, foot or bank"))?,
        };
        let points = args.points.clone().unwrap_or_default();
        if points.is_empty() {
            return Err("points (the stroke) are needed".into());
        }
        let root = self.map_root(&args.map)?;
        self.loaded_map(&root)?;
        let docs = self.map_docs(&root)?;
        let session = self.maps.get_mut(&root).expect("loaded");
        if let Some(symmetry) = &args.symmetry {
            session.blocks.symmetry = match symmetry.as_str() {
                "off" | "none" => Symmetry::None,
                "point" => Symmetry::Point,
                "x" => Symmetry::MirrorX,
                "z" => Symmetry::MirrorZ,
                other => return Err(format!("No symmetry {other}: off, point, x or z")),
            };
        }
        let map = session.map.as_ref().ok_or("The map does not load")?;
        let brush = Brush {
            set: set.id.clone(),
            radius: args.radius.unwrap_or(6.0).clamp(0.5, scatter::WIDEST),
            density: args.density.unwrap_or(0.5).clamp(0.0, 1.0),
            mode,
            reach: args.reach.unwrap_or(3.0).clamp(1.0, scatter::REACH_MOST),
            scale: args.scale,
            seed: args.seed.unwrap_or(1),
            ..Brush::default()
        };
        let lay = Lay::of(&brush, set, &content)?;
        let ground = Ground::of(map, &content)?;
        let (symmetry, size) = (session.blocks.symmetry, map.size);
        let mirror = |p: [f32; 2]| (symmetry != Symmetry::None).then(|| symmetry.point(p, size));
        let objects = docs.scenery["objects"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let erase = op == "erase";
        let stroke = scatter::stroke(&ground, &objects, &content, &lay, &points, erase, mirror);
        let (laid, erased) = (stroke.laid.len(), stroke.erased.len());
        if laid == 0 && erased == 0 {
            return Ok(json!({
                "done": "nothing changed",
                "why": if erase { "none of the set's pieces lie under the stroke" } else { "nothing fits under the stroke: ramps, water, closed ground, starts and other pieces refuse it, or the edge is out of reach" },
            }));
        }
        let mut counts: std::collections::BTreeMap<&str, usize> = Default::default();
        for l in &stroke.laid {
            *counts.entry(l.scenery.as_str()).or_default() += 1;
        }
        let counts = json!(counts);
        let label = if erase {
            "Erase scenery"
        } else {
            "Scatter scenery"
        };
        let after = scatter::objects_after(&objects, &stroke);
        let edit = scatter::step(session, label, after);
        let mut result = self.run_map_edit(&root, edit, false)?;
        if let Value::Object(fields) = &mut result {
            if erase {
                fields.insert("erased".into(), json!(erased));
            } else {
                fields.insert("laid".into(), json!(laid));
                fields.insert("pieces".into(), counts);
            }
        }
        Ok(result)
    }

    /// The light layer's tool (M7): the lights in a box, how many a game view holds;
    /// changes to many lights as one undo step.
    fn map_lights(&mut self, args: crate::mcp::MapLightsArgs) -> Result<Value, String> {
        use crate::world::lights::{self, Field};
        use canopy_content::assets::scenery_look;
        let content = self.content()?;
        let root = self.map_root(&args.map)?;
        self.loaded_map(&root)?;
        let lookup = lights::Lookup::new(&content);
        let within = |v: f64, range: std::ops::RangeInclusive<f64>, what: &str| {
            if range.contains(&v) {
                Ok(v)
            } else {
                Err(format!("{what}: {} to {}", range.start(), range.end()))
            }
        };
        let mut fields = Vec::new();
        if let Some(set) = &args.set {
            if set.reset == Some(true) {
                fields.push(Field::Reset);
            }
            if let Some(color) = &set.color {
                if scenery_look::parse_hex_color(color).is_none() {
                    return Err(format!("color {color}: #rrggbb"));
                }
                fields.push(Field::Color(color.clone()));
            }
            if let Some(v) = set.intensity {
                let max = scenery_look::LIGHT_INTENSITY_MAX;
                fields.push(Field::Intensity(within(v, 0.0..=max, "intensity")?));
            }
            if let Some(v) = set.range {
                if !(v > 0.0 && v <= scenery_look::LIGHT_RANGE_MAX) {
                    return Err(format!(
                        "range: above 0 and at most {}",
                        scenery_look::LIGHT_RANGE_MAX
                    ));
                }
                fields.push(Field::Range(v));
            }
            if let Some(falloff) = &set.falloff {
                let falloff = serde_json::from_value(json!(falloff))
                    .map_err(|_| format!("No falloff {falloff}: warcraft, linear or physical"))?;
                fields.push(Field::Falloff(falloff));
            }
            if let Some(v) = set.flicker_amount {
                fields.push(Field::FlickerAmount(within(v, 0.0..=1.0, "flickerAmount")?));
            }
            if let Some(v) = set.flicker_rate {
                fields.push(Field::FlickerRate(within(v, 0.1..=30.0, "flickerRate")?));
            }
            match set.out {
                Some(true) => fields.push(Field::Out),
                Some(false) => fields.push(Field::Relight),
                None => {}
            }
        }
        let area = match (args.from, args.to) {
            (Some(a), Some(b)) => Some((
                a[0].min(b[0]),
                a[1].min(b[1]),
                a[0].max(b[0]),
                a[1].max(b[1]),
            )),
            (None, None) => None,
            _ => return Err("a box needs both from and to".into()),
        };
        let inside = |s: &lights::Spot| {
            area.is_none_or(|(x0, z0, x1, z1)| {
                let (x, z) = (f64::from(s.at.x), f64::from(s.at.z));
                (x0..=x1).contains(&x) && (z0..=z1).contains(&z)
            })
        };
        // Where the scenery's sockets stand: the view's scene found them, else the pack.
        let sockets = |shell: &Self, map: &canopy_content::map::UtcMap, root: &str| {
            if let Some(scene) = shell.maps.get(root).and_then(|s| s.scene.as_ref()) {
                return scene.built.light_sockets.clone();
            }
            let Some(Ok(resources)) = shell.resources.as_ref() else {
                return lights::Sockets::new();
            };
            let models: std::collections::BTreeMap<String, String> = resources
                .pack
                .scenery()
                .map(|s| s.prototypes.into_iter().map(|p| (p.id, p.model)).collect())
                .unwrap_or_default();
            lights::sockets(
                map,
                &lookup,
                |id| models.get(id).cloned(),
                canopy_scene::socket_finder(&resources.pack),
            )
        };
        let mut done = Value::Null;
        if !fields.is_empty() {
            let docs = self.map_docs(&root)?;
            let map = self.loaded_map(&root)?.clone();
            let spots = lights::spots(&map, &lookup, &sockets(self, &map, &root));
            let ids: Vec<String> = match &args.ids {
                Some(ids) => {
                    let unknown: Vec<&str> = ids
                        .iter()
                        .filter(|id| !spots.iter().any(|s| &s.id == *id))
                        .map(String::as_str)
                        .collect();
                    if !unknown.is_empty() {
                        return Err(format!("No light on {}", unknown.join(", ")));
                    }
                    ids.clone()
                }
                None if !fields.is_empty() && area.is_none() => {
                    return Err("set needs ids, or a box (from and to)".into());
                }
                None => spots
                    .iter()
                    .filter(|s| inside(s))
                    .map(|s| s.id.clone())
                    .collect(),
            };
            let session = self.maps.get(&root).expect("loaded");
            let commands = lights::commands(
                &session.path("scenery.json"),
                &docs.scenery["objects"],
                |asset| lookup.light(asset).cloned(),
                &ids,
                &fields,
            );
            let changed = commands.len();
            done = if commands.is_empty() {
                json!("nothing changed")
            } else {
                let edit = map_view::step(session, "Lights", commands);
                self.run_map_edit(&root, edit, false)?;
                json!({ "lights": changed })
            };
        }
        // The lights as they are now.
        let map = self.loaded_map(&root)?.clone();
        let spots = lights::spots(&map, &lookup, &sockets(self, &map, &root));
        let heat = lights::heat(&spots, map.size, &lights::GameView::farthest());
        let round = |v: f32| (f64::from(v) * 100.0).round() / 100.0;
        let listed: Vec<Value> = spots
            .iter()
            .filter(|s| inside(s))
            .map(|s| {
                json!({
                    "id": s.id,
                    "scenery": s.scenery,
                    "x": round(s.at.x),
                    "z": round(s.at.z),
                    "height": round(s.at.y - s.ground),
                    "color": s.light.color,
                    "intensity": s.light.intensity,
                    "range": s.light.range,
                    "reach": round(s.reach),
                    "falloff": s.light.falloff.unwrap_or_default(),
                    "flicker": s.light.flicker,
                    "out": s.out(),
                    "own": s.own(),
                })
            })
            .collect();
        const MOST: usize = 400;
        let more = listed.len().saturating_sub(MOST);
        Ok(json!({
            "done": done,
            "lights": listed.into_iter().take(MOST).collect::<Vec<_>>(),
            "more": more,
            "total": spots.len(),
            "out": spots.iter().filter(|s| s.out()).count(),
            "budget": lights::BUDGET,
            "densestGameView": heat.densest().map(|(n, x, z)| json!({ "lights": n, "x": x, "z": z })),
        }))
    }

    /// The detail sets of the map's biome: the built scene's, else read as a scene reads them.
    fn biome_sets(
        &mut self,
        root: &str,
    ) -> Result<Vec<canopy_render::environment::DetailSet>, String> {
        let content = self.content()?;
        let data = self.data.clone();
        let session = self.maps.get(root).ok_or("The map has no session")?;
        if let Some(scene) = crate::world::detail::sets(session) {
            return Ok(scene.light.biome.details.clone());
        }
        let map = session.map.as_ref().ok_or("The map does not load")?;
        let data = data.ok_or("No data folder")?;
        Ok(
            canopy_scene::Look::for_map(&data, &content, map, None, None)
                .map_err(|e| e.to_string())?
                .biome
                .details,
        )
    }

    fn map_place(&mut self, args: MapPlaceArgs) -> Result<Value, String> {
        use canopy_content::map::bases::{BaseDecal, BaseKind, Turn};
        let content = self.content()?;
        let root = self.map_root(&args.map)?;
        self.loaded_map(&root)?;
        let kind = match args.kind.to_lowercase().as_str() {
            "main-base" | "main" => BaseKind::Main,
            "expansion" => BaseKind::Expansion,
            "camp" => {
                let docs = self.map_docs(&root)?;
                let session = self.maps.get_mut(&root).expect("loaded");
                // The tier's creeps, picked by the place (the gallery's camps are the
                // panel's).
                session.tools.camp = None;
                if let Some(tier) = &args.tier {
                    session.tools.tier = Tier::ALL
                        .into_iter()
                        .find(|t| t.name() == tier.as_str())
                        .ok_or_else(|| format!("No tier {tier}: easy, medium or hard"))?;
                }
                let edit = map_view::place_camp(session, &content, &docs, args.x, args.z)?;
                return self.run_map_edit(&root, edit, false);
            }
            other => {
                return Err(format!(
                    "Nothing places {other}: main-base, expansion or camp"
                ));
            }
        };
        let turn = match &args.turn {
            Some(t) => Some(
                Turn::ALL
                    .into_iter()
                    .find(|turn| turn.name() == t.to_lowercase())
                    .ok_or_else(|| format!("No turn {t}: n, ne, e, se, s, sw, w or nw"))?,
            ),
            None => None,
        };
        let decal = match &args.decal {
            None => None,
            Some(Value::Null) => Some(None),
            Some(Value::String(s)) if s == "none" => Some(None),
            Some(v) => Some(Some(
                serde_json::from_value::<BaseDecal>(v.clone())
                    .map_err(|e| format!("decal: {e} (give {{\"set\", \"piece\"}} or \"none\")"))?,
            )),
        };
        let sets = self.biome_sets(&root)?;
        let docs = self.map_docs(&root)?;
        let session = self.maps.get_mut(&root).expect("loaded");
        let loaded = session.map.as_ref().ok_or("The map does not load")?;
        // An older map's start of the same player (`playerStarts`) gives way to its main
        // base: a main base and a start of one player may not stand together.
        let player = match (kind, args.player) {
            (BaseKind::Main, Some(p)) => Some(p),
            (BaseKind::Main, None) => crate::world::bases::next_player(loaded),
            (BaseKind::Expansion, _) => None,
        };
        let raw_starts = docs.map["playerStarts"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let replaced: Vec<usize> = raw_starts
            .iter()
            .enumerate()
            .filter(|(_, s)| player.is_some_and(|p| s["player"].as_u64() == Some(u64::from(p))))
            .map(|(i, _)| i)
            .collect();
        let without;
        let map = if replaced.is_empty() {
            loaded
        } else {
            let mut m = loaded.clone();
            m.player_starts.retain(|s| Some(s.player) != player);
            without = m;
            &without
        };
        let spec = crate::world::bases::Spec {
            kind,
            player,
            x: args.x,
            z: args.z,
            turn,
            fruit: args.fruit.clone(),
            nectar: args.nectar,
            decal,
        };
        let base = crate::world::bases::build(map, &content, &spec, &sets)?;
        let terrain =
            canopy_sim::terrain::Terrain::compile(map, &content).map_err(|e| e.to_string())?;
        if let Some(why) = crate::world::bases::problem(map, &content, &terrain, &base) {
            return Err(format!("A base may not stand there: {why}"));
        }
        let label = match base.player {
            Some(p) => format!("Place main base P{p}"),
            None => "Place an expansion".into(),
        };
        let mut edit = crate::world::bases::put(session, &docs, &base, &label);
        for &i in replaced.iter().rev() {
            edit.commands.push(Command::Remove {
                document: session.path("map.json"),
                pointer: format!("/playerStarts/{i}"),
            });
        }
        let mut answer = self.run_map_edit(&root, edit, false)?;
        // Never a success for a base that is not there.
        let placed = self
            .loaded_map(&root)?
            .bases
            .iter()
            .any(|b| b.id == base.id && b.x == base.x && b.z == base.z);
        if !placed {
            self.undo();
            return Err(
                "The base was not placed: the map no longer took it; nothing changed".into(),
            );
        }
        answer["base"] = crate::world::bases::json_of(&base);
        if !replaced.is_empty() {
            answer["replacedStart"] = json!(player);
        }
        Ok(answer)
    }

    fn map_convert_bases(
        &mut self,
        args: crate::mcp::MapConvertBasesArgs,
    ) -> Result<Value, String> {
        let content = self.content()?;
        let root = self.map_root(&args.map)?;
        self.loaded_map(&root)?;
        let sets = self.biome_sets(&root)?;
        let docs = self.map_docs(&root)?;
        let session = self.maps.get(&root).expect("loaded");
        let map = session.map.as_ref().ok_or("The map does not load")?;
        let fruit = match &args.fruit {
            Some(f) => f.clone(),
            None => canopy_content::map::bases::fruit_kinds(&content)
                .first()
                .map(|d| d.id.to_string())
                .ok_or("The content has no fruit kind")?,
        };
        let terrain =
            canopy_sim::terrain::Terrain::compile(map, &content).map_err(|e| e.to_string())?;
        let done = crate::map::convert::convert(
            map,
            &content,
            &terrain,
            &fruit,
            crate::world::bases::default_decal(&sets),
        );
        let map_doc = session.path("map.json");
        let list = |v: &Value| v.as_array().cloned().unwrap_or_default();
        let mut commands = Vec::new();
        let mut gone: Vec<usize> = list(&docs.map["entities"])
            .iter()
            .enumerate()
            .filter(|(_, e)| {
                e["id"]
                    .as_str()
                    .is_some_and(|id| done.removed.iter().any(|r| r == id))
            })
            .map(|(i, _)| i)
            .collect();
        gone.sort_unstable_by(|a, b| b.cmp(a));
        for i in gone {
            commands.push(Command::Remove {
                document: map_doc.clone(),
                pointer: format!("/entities/{i}"),
            });
        }
        let starts = list(&docs.map["playerStarts"]);
        let left: Vec<Value> = starts
            .iter()
            .filter(|s| {
                !s["player"]
                    .as_u64()
                    .is_some_and(|p| done.starts.contains(&(p as u8)))
            })
            .cloned()
            .collect();
        if left.len() != starts.len() {
            commands.push(if left.is_empty() {
                Command::Remove {
                    document: map_doc.clone(),
                    pointer: "/playerStarts".into(),
                }
            } else {
                Command::Set {
                    document: map_doc.clone(),
                    pointer: "/playerStarts".into(),
                    value: Value::Array(left),
                    at: None,
                }
            });
        }
        if !done.bases.is_empty() {
            let mut all = list(&docs.map["bases"]);
            all.extend(done.bases.iter().map(crate::world::bases::json_of));
            commands.push(Command::Set {
                document: map_doc.clone(),
                pointer: "/bases".into(),
                value: Value::Array(all),
                at: None,
            });
        }
        let report = json!({
            "bases": done.bases.iter().map(crate::world::bases::json_of).collect::<Vec<_>>(),
            "removedAmber": done.removed.len(),
            "notes": done.notes,
        });
        if commands.is_empty() {
            return Ok(json!({ "done": "nothing to convert", "report": report }));
        }
        let edit = map_view::step(session, "Convert to bases", commands);
        let mut answer = self.run_map_edit(&root, edit, false)?;
        answer["report"] = report;
        Ok(answer)
    }

    fn map_info(&mut self, name: &str) -> Result<Value, String> {
        let root = self.map_root(name)?;
        let content = self.content().ok();
        let problems: Vec<Value> = self
            .checker
            .as_ref()
            .and_then(|c| c.report())
            .map(|r| {
                r.problems
                    .iter()
                    .filter(|p| {
                        p.file.starts_with(&root)
                            || p.document.as_deref().is_some_and(|d| d.starts_with(&root))
                    })
                    .map(|p| json!({ "location": p.location, "message": p.message }))
                    .collect()
            })
            .unwrap_or_default();
        let map = self.loaded_map(&root)?;
        let terrain = map.authoring.terrain.decode().map_err(|e| e.to_string())?;
        let side = terrain.vertices as usize;
        let halo = canopy_content::map::MAP_HALO as usize;
        let step = (map.size / 32).max(1) as usize;
        let rows: Vec<String> = (0..map.size as usize)
            .step_by(step)
            .map(|z| {
                (0..map.size as usize)
                    .step_by(step)
                    .map(|x| {
                        let i = (z + halo) * side + x + halo;
                        let (h, w) = (terrain.heights[i], terrain.water_heights[i]);
                        if w > h + 0.05 {
                            "  ~".to_string()
                        } else {
                            format!("{:>3}", h.round() as i32)
                        }
                    })
                    .collect::<String>()
            })
            .collect();
        // What armies of player 1 cannot walk to (the map check's own rule and clearance),
        // and Layout's readouts: narrow passages, the walks between the starts.
        let mut unreachable = Vec::new();
        let mut readouts = Value::Null;
        if let Some(content) = &content
            && let Ok(terrain) = canopy_sim::terrain::Terrain::compile(map, content)
        {
            unreachable = canopy_sim::mapcheck::unreachable(map, &terrain)
                .into_iter()
                .map(|u| json!({ "name": u.name, "x": u.x, "z": u.z }))
                .collect();
            readouts = crate::world::layout::readouts_json(&terrain, map, content);
        }
        // The sculpted ground (D122): its range and how much of the map it shapes.
        let shape = canopy_content::map::blocks::Blocks::of(&map.authoring.terrain)
            .and_then(Result::ok)
            .and_then(|b| b.shape)
            .map(|cm| {
                let (lo, hi) = cm
                    .iter()
                    .fold((i16::MAX, i16::MIN), |(lo, hi), &v| (lo.min(v), hi.max(v)));
                let shaped = cm.iter().filter(|&&v| v != 0).count();
                json!({
                    "lowestCm": lo,
                    "highestCm": hi,
                    "shapedCorners": shaped,
                    "corners": cm.len(),
                })
            });
        let member: std::collections::HashSet<&str> = map
            .camps
            .iter()
            .flat_map(|c| c.members.iter().map(String::as_str))
            .collect();
        let neutral: Vec<Value> = map
            .entities
            .iter()
            .filter(|e| !member.contains(e.id.as_str()) && map.base_of(&e.id).is_none())
            .map(|e| json!({ "id": e.id, "definition": e.definition.as_str(), "x": e.position.x, "z": e.position.y }))
            .collect();
        Ok(json!({
            "map": root,
            "name": map.name,
            "size": map.size,
            "biome": map.biome,
            "bases": map.bases.iter().map(|b| {
                let (fx, fz) = b.fruit_at();
                json!({"id": b.id, "kind": b.kind, "player": b.player, "x": b.x, "z": b.z, "turn": b.turn, "fruit": b.fruit.as_str(), "fruitAt": [fx, fz], "nectar": b.nectar, "decal": b.decal})
            }).collect::<Vec<_>>(),
            "starts": map.player_starts.iter().map(|s| json!({"player": s.player, "x": s.x, "z": s.z})).collect::<Vec<_>>(),
            "neutralEntities": neutral,
            "camps": map.camps.iter().map(|c| json!({"id": c.id, "x": c.home.x, "z": c.home.y, "members": c.members.len(), "loot": c.loot_pool.as_ref().map(|l| l.as_str().to_string())})).collect::<Vec<_>>(),
            "trees": map.authoring.objects.len(),
            "paintMaterials": map.authoring.terrain.paint.iter().map(|p| p.material.clone()).collect::<Vec<_>>(),
            "treeKinds": content.as_deref().map(crate::map::tools::tree_kinds).unwrap_or_default(),
            "propKinds": content.as_deref().map(crate::map::tools::prop_kinds).unwrap_or_default(),
            "heights": {
                "every": step,
                "note": "rows run north (z = 0) to south, columns west to east; ~ is water",
                "rows": rows,
            },
            "shape": shape,
            "unreachableFromPlayer1": unreachable,
            "armyClearance": canopy_sim::mapcheck::clearance_note(),
            "readouts": readouts,
            "problems": problems,
        }))
    }
}
