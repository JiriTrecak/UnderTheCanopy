//! MCP's curve terrain beyond the outlines themselves (D191): lakes (water outlines with a
//! free surface and depth), ramps on outlines, rivers (`map_rivers`) and hills
//! (`map_hills`). Each change is one undo step that lays the outlines and rivers into the
//! cells again and makes the map's grids, as the block editor's commits do, and writes
//! `terrain/curves.json` and `water-flow.grid` besides.

use super::args::Along;
use super::*;
use crate::document::Sample;
use canopy_content::map::blocks::Blocks;
use canopy_content::map::curves::{self, Direction, EdgeRamp, Hill, Lake, River};
use canopy_content::map::outline::{self, Outline, OutlineKind};
use canopy_content::map::package::{BLOCKS_BASE_FILE, CURVES_FILE, OUTLINES_FILE};
use canopy_content::map::ramp::Edges;

/// The rectangle of 4-byte samples where `new` differs from `old`, as a patch of `file`.
fn patch(root: &str, file: &str, old: &[u8], new: &[u8], side: u32) -> Option<Command> {
    let (mut x0, mut z0, mut x1, mut z1) = (u32::MAX, u32::MAX, 0, 0);
    for (i, (a, b)) in old.chunks_exact(4).zip(new.chunks_exact(4)).enumerate() {
        if a != b {
            let (x, z) = (i as u32 % side, i as u32 / side);
            x0 = x0.min(x);
            z0 = z0.min(z);
            x1 = x1.max(x);
            z1 = z1.max(z);
        }
    }
    if x0 == u32::MAX {
        return None;
    }
    let (width, height) = (x1 - x0 + 1, z1 - z0 + 1);
    let mut bytes = Vec::with_capacity((width * height * 4) as usize);
    for z in z0..=z1 {
        let at = (z * side + x0) as usize * 4;
        bytes.extend_from_slice(&new[at..at + width as usize * 4]);
    }
    Some(Command::Patch {
        document: format!("{root}/{file}"),
        x: x0,
        z: z0,
        width,
        height,
        bytes,
    })
}

/// A JSON document set to `value`: created, replaced whole or deleted when `empty`.
fn json_document(document: String, had: bool, empty: bool, value: Value) -> Command {
    match (had, empty) {
        (_, true) => Command::Delete { document },
        (false, false) => Command::Create { document, value },
        (true, false) => Command::Set {
            document,
            pointer: String::new(),
            value,
            at: None,
        },
    }
}

/// The map's blocks changed by `change` (refused with its reason, or the map check's
/// first problem with the outlines and curves), laid again and made into the map's grids:
/// one undo step, `None` when nothing changed.
pub(super) fn commit(
    session: &mut crate::map::Session,
    label: &str,
    change: impl FnOnce(&mut Blocks) -> Result<(), String>,
) -> Result<Option<Edit>, String> {
    let _span = tracing::info_span!("curves_commit").entered();
    let mut blocks = crate::world::blocks_of(session).ok_or("The map has no blocks")?;
    let size = session.map.as_ref().map_or(0, |m| m.size);
    let prior = blocks.clone();
    change(&mut blocks)?;
    if let Some(problem) = outline::check(&blocks.outlines, size)
        .into_iter()
        .chain(curves::check(&blocks.curves, &blocks.outlines, size))
        .next()
    {
        return Err(problem);
    }
    blocks.settle_outlines(&prior);
    let root = session.root.clone();
    let map = session.map.as_mut().ok_or("The map does not load")?;
    let terrain = &mut map.authoring.terrain;
    let before = terrain.clone();
    blocks.apply(terrain);
    if *terrain == before {
        return Ok(None);
    }
    let (vertices, span) = (terrain.vertices(), terrain.span());
    let mut commands = Vec::new();
    let grid = |document: &str, element: Sample, side: u32, bytes: Vec<u8>| Command::Grid {
        document: format!("{root}/{document}"),
        element,
        width: side,
        height: side,
        bytes,
    };
    let new_blocks = terrain.blocks.clone().unwrap_or_default().0;
    match &before.blocks {
        Some(old) if old.0.len() == new_blocks.len() => commands.extend(patch(
            &root,
            "terrain/blocks.grid",
            &old.0,
            &new_blocks,
            span,
        )),
        _ => commands.push(grid("terrain/blocks.grid", Sample::Rgba8, span, new_blocks)),
    }
    if terrain.blocked != before.blocked {
        commands.push(grid(
            "terrain/blocked.grid",
            Sample::U8,
            span,
            terrain.blocked.clone().unwrap_or_default().0,
        ));
    }
    if terrain.shape != before.shape {
        commands.push(match &terrain.shape {
            Some(shape) => grid(
                "terrain/shape.grid",
                Sample::I16,
                canopy_content::map::shape::corners(terrain.size) as u32,
                shape.0.clone(),
            ),
            None => Command::Delete {
                document: format!("{root}/terrain/shape.grid"),
            },
        });
    }
    if terrain.outlines != before.outlines {
        commands.push(json_document(
            format!("{root}/{OUTLINES_FILE}"),
            !before.outlines.is_empty(),
            terrain.outlines.is_empty(),
            json!({ "outlines": terrain.outlines }),
        ));
    }
    if terrain.curves != before.curves {
        commands.push(json_document(
            format!("{root}/{CURVES_FILE}"),
            !before.curves.is_empty(),
            terrain.curves.is_empty(),
            serde_json::to_value(&terrain.curves).unwrap_or_default(),
        ));
    }
    if terrain.blocks_base != before.blocks_base {
        match (&before.blocks_base, &terrain.blocks_base) {
            (_, None) => commands.push(Command::Delete {
                document: format!("{root}/{BLOCKS_BASE_FILE}"),
            }),
            (Some(old), Some(new)) if old.0.len() == new.0.len() => {
                commands.extend(patch(&root, BLOCKS_BASE_FILE, &old.0, &new.0, span))
            }
            (_, Some(new)) => {
                commands.push(grid(BLOCKS_BASE_FILE, Sample::Rgba8, span, new.0.clone()))
            }
        }
    }
    for (file, old, new) in [
        (
            "terrain/heights.grid",
            &before.heights.0,
            &terrain.heights.0,
        ),
        (
            "terrain/water-heights.grid",
            &before.water_heights.0,
            &terrain.water_heights.0,
        ),
    ] {
        commands.extend(patch(&root, file, old, new, vertices));
    }
    if terrain.water_flow != before.water_flow {
        commands.push(grid(
            "terrain/water-flow.grid",
            Sample::Rgba8,
            span,
            terrain.water_flow.0.clone(),
        ));
    }
    session.own = true;
    session.stale = true;
    Ok(Some(crate::map::view::step(session, label, commands)))
}

/// A place along `o`'s curve: a share of its length, or the nearest point to a world point.
fn along(o: &Outline, at: Along) -> f32 {
    let curve = o.curve();
    match at {
        Along::Share(f) => outline::along_fraction(&curve, true, f64::from(f)) as f32,
        Along::Point(p) => outline::nearest(&curve, [f64::from(p[0]), f64::from(p[1])])
            .map_or(0.0, |(a, _)| a as f32),
    }
}

/// An id none of `taken` has: `prefix-1`, `prefix-2`, …
fn fresh(prefix: &str, taken: &[&str]) -> String {
    (1..)
        .map(|n| format!("{prefix}-{n}"))
        .find(|id| !taken.contains(&id.as_str()))
        .unwrap_or_default()
}

/// What `list` shows of outline `o` beyond the outline itself: its lake and its ramps,
/// each with where it stands and why it cannot, if it cannot.
pub(super) fn outline_extras(blocks: &Blocks, o: &Outline, value: &mut Value) {
    if let Some(lake) = blocks.curves.lake(&o.id) {
        value["surface"] = json!(lake.surface);
        value["depth"] = json!(lake.depth);
    }
    let ramps: Vec<Value> = blocks
        .curves
        .ramps
        .iter()
        .enumerate()
        .filter(|(_, r)| r.outline == o.id)
        .map(|(i, r)| {
            let laid = r.laid(blocks, o);
            let mut others = blocks.clone();
            others.curves.ramps.remove(i);
            let cells = others.ramp_ground().map_or_else(Vec::new, |g| g.cells);
            let mut v = serde_json::to_value(r).unwrap_or_default();
            if let Some(map) = v.as_object_mut() {
                map.remove("outline");
            }
            v["at"] = json!(laid.frame.origin);
            v["falls"] = json!(laid.frame.d);
            match curves::edge_fit(blocks, r, o, &cells) {
                Ok((top, bottom)) => v["levels"] = json!([top, bottom]),
                Err(why) => v["problem"] = json!(why),
            }
            v
        })
        .collect();
    if !ramps.is_empty() {
        value["ramps"] = json!(ramps);
    }
}

/// The ramps of outline `id`: their indices among all ramps on outlines.
fn ramps_of(blocks: &Blocks, id: &str) -> Vec<usize> {
    (0..blocks.curves.ramps.len())
        .filter(|&i| blocks.curves.ramps[i].outline == id)
        .collect()
}

/// An outline op's undo step (none when nothing changed) and the id it made.
pub(super) type Done = (Option<Edit>, Option<String>);

impl Shell {
    /// `map_outlines` ops on lakes and ramps on outlines; `None` for the ops the Outline
    /// tool's own functions answer.
    pub(super) fn map_outline_curves(
        &mut self,
        root: &str,
        args: &super::args::MapOutlinesArgs,
    ) -> Result<Option<Done>, String> {
        let op = args.op.to_lowercase();
        let lake_fields = args.surface.is_some() || args.depth.is_some();
        let water = args
            .kind
            .as_deref()
            .and_then(OutlineKind::named)
            .is_some_and(|k| k == OutlineKind::Water);
        let ramp_op = matches!(op.as_str(), "add_ramp" | "change_ramp" | "remove_ramp");
        if !ramp_op && !(lake_fields && matches!(op.as_str(), "create" | "change")) {
            return Ok(None);
        }
        let session = self.maps.get_mut(root).expect("loaded");
        let id = || {
            args.id
                .clone()
                .ok_or_else(|| "id is needed: the outline's, from list".to_string())
        };
        let edges = match args.edges.as_deref() {
            None => None,
            Some(name) => Some(
                Edges::named(name)
                    .ok_or_else(|| format!("No edges {name}: straight or natural"))?,
            ),
        };
        let direction = match args.direction.as_deref() {
            None => None,
            Some(name) => Some(
                Direction::named(name).ok_or_else(|| format!("No direction {name}: out or in"))?,
            ),
        };
        let lake = |id: &str, old: Option<&Lake>| -> Result<Lake, String> {
            let surface = args
                .surface
                .or(old.map(|l| l.surface))
                .ok_or("A lake needs its surface (metres)")?;
            Ok(Lake {
                outline: id.to_string(),
                surface,
                depth: args.depth.or(old.map(|l| l.depth)).unwrap_or(2.0),
            })
        };
        let result = match op.as_str() {
            "create" => {
                if !water && args.kind.is_some() {
                    return Err("surface and depth are a water outline's (kind water)".into());
                }
                let points = args
                    .points
                    .clone()
                    .ok_or("create needs points: at least 3 [x, z] in world metres")?;
                let mut made = None;
                let edit = commit(session, "Draw a lake", |blocks| {
                    let taken: Vec<&str> = blocks.outlines.iter().map(|o| o.id.as_str()).collect();
                    let id = fresh("outline", &taken);
                    let lake = lake(&id, None)?;
                    let mut o = Outline {
                        id: id.clone(),
                        points: points
                            .iter()
                            .map(|p| crate::world::outlines::snap(*p))
                            .collect(),
                        sharp: Vec::new(),
                        level: lake.level(),
                        kind: OutlineKind::Water,
                        settings: Default::default(),
                    };
                    for &i in args.sharp.iter().flatten() {
                        o.set_sharp(i, true);
                    }
                    blocks.outlines.push(o);
                    blocks.curves.lakes.push(lake);
                    made = Some(id);
                    Ok(())
                })?;
                (edit, made)
            }
            "change" => {
                let id = id()?;
                let edit = commit(session, "Change a lake", |blocks| {
                    let o = blocks
                        .outlines
                        .iter_mut()
                        .find(|o| o.id == id)
                        .ok_or_else(|| format!("No outline {id}"))?;
                    if let Some(points) = &args.points {
                        o.points = points
                            .iter()
                            .map(|p| crate::world::outlines::snap(*p))
                            .collect();
                    }
                    if let Some(sharp) = &args.sharp {
                        o.sharp.clear();
                        for &i in sharp {
                            o.set_sharp(i, true);
                        }
                    }
                    if let Some(level) = args.level {
                        o.level = level;
                    }
                    o.kind = OutlineKind::Water;
                    let old = blocks.curves.lakes.iter().position(|l| l.outline == id);
                    let made = lake(&id, old.map(|k| &blocks.curves.lakes[k]))?;
                    o.level = made.level();
                    match old {
                        Some(k) => blocks.curves.lakes[k] = made,
                        None => blocks.curves.lakes.push(made),
                    }
                    Ok(())
                })?;
                (edit, None)
            }
            "add_ramp" => {
                let id = id()?;
                let at = args
                    .at
                    .ok_or("add_ramp needs at: a share of the outline's length or a point")?;
                let edit = commit(session, "Lay a ramp on an outline", |blocks| {
                    let o = blocks
                        .outlines
                        .iter()
                        .find(|o| o.id == id)
                        .ok_or_else(|| format!("No outline {id}"))?
                        .clone();
                    let r = EdgeRamp {
                        outline: id.clone(),
                        along: along(&o, at),
                        width: args.width.unwrap_or(12),
                        length: args.length.unwrap_or(16),
                        cut: args.cut.unwrap_or(0),
                        edges: edges.unwrap_or_default(),
                        direction: direction.unwrap_or_default(),
                    };
                    let others = blocks.ramp_ground().map_or_else(Vec::new, |g| g.cells);
                    curves::edge_fit(blocks, &r, &o, &others)?;
                    blocks.curves.ramps.push(r);
                    Ok(())
                })?;
                (edit, None)
            }
            "change_ramp" | "remove_ramp" => {
                let id = id()?;
                let which = args
                    .ramp
                    .ok_or("ramp is needed: its index in the outline's ramps (from list)")?;
                let remove = op == "remove_ramp";
                let label = if remove {
                    "Remove a ramp on an outline"
                } else {
                    "Change a ramp on an outline"
                };
                let edit = commit(session, label, |blocks| {
                    let mine = ramps_of(blocks, &id);
                    let &k = mine.get(which).ok_or_else(|| {
                        format!("No ramp {which}: outline {id} has {}", mine.len())
                    })?;
                    if remove {
                        blocks.curves.ramps.remove(k);
                        return Ok(());
                    }
                    let o = blocks
                        .outlines
                        .iter()
                        .find(|o| o.id == id)
                        .ok_or_else(|| format!("No outline {id}"))?
                        .clone();
                    let old = blocks.curves.ramps[k].clone();
                    let length = args.length.unwrap_or(old.length);
                    let r = EdgeRamp {
                        along: args.at.map_or(old.along, |at| along(&o, at)),
                        width: args.width.unwrap_or(old.width),
                        length,
                        cut: args.cut.unwrap_or(old.cut).min(length),
                        edges: edges.unwrap_or(old.edges),
                        direction: direction.unwrap_or(old.direction),
                        ..old
                    };
                    let mut others = blocks.clone();
                    others.curves.ramps.remove(k);
                    let cells = others.ramp_ground().map_or_else(Vec::new, |g| g.cells);
                    curves::edge_fit(blocks, &r, &o, &cells)?;
                    blocks.curves.ramps[k] = r;
                    Ok(())
                })?;
                (edit, None)
            }
            _ => return Ok(None),
        };
        Ok(Some(result))
    }

    /// `map_rivers`: list, create, change, remove.
    pub(crate) fn map_rivers(&mut self, args: super::args::MapRiversArgs) -> Result<Value, String> {
        let root = self.map_root(&args.map)?;
        self.loaded_map(&root)?;
        let session = self.maps.get_mut(&root).expect("loaded");
        let list = |session: &crate::map::Session| -> Value {
            let Some(blocks) = crate::world::blocks_of(session) else {
                return json!([]);
            };
            blocks
                .curves
                .rivers
                .iter()
                .map(|r| {
                    let mut v = serde_json::to_value(r).unwrap_or_default();
                    // Where it falls: the waterfalls' stretches, from top to foot.
                    let course = r.course();
                    let mut falls = Vec::new();
                    let mut start: Option<usize> = None;
                    for (k, reach) in course.iter().enumerate() {
                        match (reach.falls, start) {
                            (true, None) => start = Some(k),
                            (false, Some(s)) => {
                                falls.push(json!({
                                    "from": course[s].p,
                                    "to": course[k - 1].p,
                                    "drop": (course[s].surface - course[k - 1].surface).abs(),
                                }));
                                start = None;
                            }
                            _ => {}
                        }
                    }
                    if let Some(s) = start {
                        let last = course.len() - 1;
                        falls.push(json!({
                            "from": course[s].p,
                            "to": course[last].p,
                            "drop": (course[s].surface - course[last].surface).abs(),
                        }));
                    }
                    v["waterfalls"] = json!(falls);
                    // Stretches that drop a metre or more and still do not fall.
                    let steep: Vec<Value> = r
                        .steep_stretches()
                        .iter()
                        .map(|s| {
                            json!({
                                "from": s.from,
                                "to": s.to,
                                "drop": (s.drop * 100.0).round() / 100.0,
                                "run": (s.run * 10.0).round() / 10.0,
                                "note": format!(
                                    "steep but no waterfall: a fall needs more than {} m within {} m (these points closer than {:.1} m)",
                                    canopy_content::map::curves::FALL_DROP,
                                    canopy_content::map::curves::FALL_RUN,
                                    s.drop * canopy_content::map::curves::FALL_RUN
                                        / canopy_content::map::curves::FALL_DROP
                                ),
                            })
                        })
                        .collect();
                    if !steep.is_empty() {
                        v["steep"] = json!(steep);
                    }
                    let fords = course.iter().filter(|c| c.ford).count();
                    if fords > 0 {
                        v["fords"] = json!(true);
                    }
                    v
                })
                .collect()
        };
        let id = || {
            args.id
                .clone()
                .ok_or_else(|| "id is needed: the river's, from list".to_string())
        };
        let snap = |points: &Vec<[f32; 2]>| -> Vec<[f32; 2]> {
            points
                .iter()
                .map(|p| crate::world::outlines::snap(*p))
                .collect()
        };
        let op = args.op.to_lowercase();
        let mut made = None;
        let edit = match op.as_str() {
            "list" => return Ok(json!({ "rivers": list(session) })),
            "create" => {
                let points = args
                    .points
                    .as_ref()
                    .ok_or("create needs points: at least 2 [x, z] in world metres")?;
                let surface = args
                    .surface
                    .clone()
                    .ok_or("create needs surface: the water's height at each point (metres)")?;
                commit(session, "Draw a river", |blocks| {
                    let taken: Vec<&str> = blocks
                        .curves
                        .rivers
                        .iter()
                        .map(|r| r.id.as_str())
                        .chain(blocks.curves.hills.iter().map(|h| h.id.as_str()))
                        .collect();
                    let id = fresh("river", &taken);
                    let mut sharp = args.sharp.clone().unwrap_or_default();
                    sharp.sort_unstable();
                    sharp.dedup();
                    blocks.curves.rivers.push(River {
                        id: id.clone(),
                        points: snap(points),
                        sharp,
                        surface,
                        width: args.width.clone().unwrap_or_else(|| vec![6.0]),
                        depth: args.depth.clone().unwrap_or_else(|| vec![1.5]),
                    });
                    made = Some(id);
                    Ok(())
                })?
            }
            "change" => {
                let id = id()?;
                commit(session, "Change a river", |blocks| {
                    let r = blocks
                        .curves
                        .rivers
                        .iter_mut()
                        .find(|r| r.id == id)
                        .ok_or_else(|| format!("No river {id}"))?;
                    if let Some(points) = &args.points {
                        r.points = snap(points);
                    }
                    if let Some(sharp) = &args.sharp {
                        r.sharp = sharp.clone();
                        r.sharp.sort_unstable();
                        r.sharp.dedup();
                    }
                    if let Some(v) = &args.surface {
                        r.surface = v.clone();
                    }
                    if let Some(v) = &args.width {
                        r.width = v.clone();
                    }
                    if let Some(v) = &args.depth {
                        r.depth = v.clone();
                    }
                    Ok(())
                })?
            }
            "remove" => {
                let id = id()?;
                commit(session, "Remove a river", |blocks| {
                    let before = blocks.curves.rivers.len();
                    blocks.curves.rivers.retain(|r| r.id != id);
                    if blocks.curves.rivers.len() == before {
                        return Err(format!("No river {id}"));
                    }
                    Ok(())
                })?
            }
            other => return Err(format!("No op {other}: list, create, change or remove")),
        };
        let mut result = match edit {
            Some(edit) => self.run_map_edit(&root, edit, true)?,
            None => json!({ "done": "nothing changed" }),
        };
        let session = self.maps.get(&root).expect("loaded");
        result["rivers"] = list(session);
        if let Some(id) = made {
            result["id"] = json!(id);
        }
        Ok(result)
    }

    /// `map_hills`: list, create, change, remove.
    pub(crate) fn map_hills(&mut self, args: super::args::MapHillsArgs) -> Result<Value, String> {
        let root = self.map_root(&args.map)?;
        self.loaded_map(&root)?;
        let session = self.maps.get_mut(&root).expect("loaded");
        let list = |session: &crate::map::Session| -> Value {
            crate::world::blocks_of(session)
                .map_or_else(Vec::new, |b| b.curves.hills)
                .iter()
                .map(|h| serde_json::to_value(h).unwrap_or_default())
                .collect()
        };
        let id = || {
            args.id
                .clone()
                .ok_or_else(|| "id is needed: the hill's, from list".to_string())
        };
        let op = args.op.to_lowercase();
        let mut made = None;
        let edit = match op.as_str() {
            "list" => return Ok(json!({ "hills": list(session) })),
            "create" => {
                let points = args
                    .points
                    .as_ref()
                    .ok_or("create needs points: at least 3 [x, z] in world metres")?;
                commit(session, "Draw a hill", |blocks| {
                    let taken: Vec<&str> = blocks
                        .curves
                        .hills
                        .iter()
                        .map(|h| h.id.as_str())
                        .chain(blocks.curves.rivers.iter().map(|r| r.id.as_str()))
                        .collect();
                    let id = fresh("hill", &taken);
                    let mut sharp = args.sharp.clone().unwrap_or_default();
                    sharp.sort_unstable();
                    sharp.dedup();
                    blocks.curves.hills.push(Hill {
                        id: id.clone(),
                        points: points
                            .iter()
                            .map(|p| crate::world::outlines::snap(*p))
                            .collect(),
                        sharp,
                        height: args.height.unwrap_or(2.0),
                        falloff: args.falloff.unwrap_or(8.0),
                    });
                    made = Some(id);
                    Ok(())
                })?
            }
            "change" => {
                let id = id()?;
                commit(session, "Change a hill", |blocks| {
                    let h = blocks
                        .curves
                        .hills
                        .iter_mut()
                        .find(|h| h.id == id)
                        .ok_or_else(|| format!("No hill {id}"))?;
                    if let Some(points) = &args.points {
                        h.points = points
                            .iter()
                            .map(|p| crate::world::outlines::snap(*p))
                            .collect();
                    }
                    if let Some(sharp) = &args.sharp {
                        h.sharp = sharp.clone();
                        h.sharp.sort_unstable();
                        h.sharp.dedup();
                    }
                    if let Some(v) = args.height {
                        h.height = v;
                    }
                    if let Some(v) = args.falloff {
                        h.falloff = v;
                    }
                    Ok(())
                })?
            }
            "remove" => {
                let id = id()?;
                commit(session, "Remove a hill", |blocks| {
                    let before = blocks.curves.hills.len();
                    blocks.curves.hills.retain(|h| h.id != id);
                    if blocks.curves.hills.len() == before {
                        return Err(format!("No hill {id}"));
                    }
                    Ok(())
                })?
            }
            other => return Err(format!("No op {other}: list, create, change or remove")),
        };
        let mut result = match edit {
            Some(edit) => self.run_map_edit(&root, edit, true)?,
            None => json!({ "done": "nothing changed" }),
        };
        let session = self.maps.get(&root).expect("loaded");
        result["hills"] = list(session);
        if let Some(id) = made {
            result["id"] = json!(id);
        }
        Ok(result)
    }
}
