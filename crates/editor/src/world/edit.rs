//! The block editor's edits, free of egui: the commit pipeline (blocks checked, laid and
//! made into the map's grids as one undo step), ramps, the shape, and the block tools'
//! operations with the live preview of a drag.

use super::*;
use crate::document::{Command, Sample};
use crate::map::Session;
use crate::map::view::step;
use canopy_content::map::MAP_HALO;
use canopy_content::map::blocks::{Block, BlockKind, Blocks, Cut, MAX_LEVEL};
use glam::Vec2;

/// A floating, bordered strip's frame (the tool strips', for other overlays on the view).
pub fn strip_frame() -> egui::Frame {
    strip::frame()
}

/// The map's blocks, when it has them.
pub fn blocks_of(session: &Session) -> Option<Blocks> {
    let map = session.map.as_ref()?;
    Blocks::of(&map.authoring.terrain)?.ok()
}

/// The map's blocks as the view shows them, decoded once a load of the map (what the
/// tools draw and hover over; an edit takes [`blocks_of`]).
pub fn blocks_seen(session: &mut Session) -> Option<std::sync::Arc<Blocks>> {
    if let Some((loaded, blocks)) = &session.blocks.decoded
        && *loaded == session.loaded_at
        && loaded.is_some()
    {
        return Some(blocks.clone());
    }
    let blocks = std::sync::Arc::new(blocks_of(session)?);
    session.blocks.decoded = Some((session.loaded_at, blocks.clone()));
    Some(blocks)
}

/// The map's blocks changed by `change` and checked as the map check does (outlines and
/// curves, D191), laid again and made into its grids: one undo step, or why not.
pub fn commit_curves(
    session: &mut Session,
    label: &str,
    change: impl FnOnce(&mut Blocks) -> Result<(), String>,
) -> Result<Option<crate::tabs::Edit>, String> {
    let blocks = blocks_of(session).ok_or("The map has no blocks")?;
    let mut after = blocks.clone();
    change(&mut after)?;
    let size = session.map.as_ref().map_or(0, |m| m.size);
    if let Some(problem) = canopy_content::map::outline::check(&after.outlines, size)
        .into_iter()
        .chain(canopy_content::map::curves::check(
            &after.curves,
            &after.outlines,
            size,
        ))
        .next()
    {
        return Err(problem);
    }
    Ok(commit(session, label, blocks, |b| *b = after))
}

/// Changes the map's blocks with `change`, makes its grids from them and returns the undo
/// step; `blocks` is what the map holds now (or the blocks to start from).
pub(super) fn commit(
    session: &mut Session,
    label: &str,
    blocks: Blocks,
    change: impl FnOnce(&mut Blocks),
) -> Option<crate::tabs::Edit> {
    commit_grids(session, label, blocks, change, false)
}

/// [`commit`], and with `remade` a step too where only the grids the blocks make differ
/// (they were made by an older way of making them).
pub(super) fn commit_grids(
    session: &mut Session,
    label: &str,
    mut blocks: Blocks,
    change: impl FnOnce(&mut Blocks),
    remade: bool,
) -> Option<crate::tabs::Edit> {
    let _span = tracing::info_span!("block_commit").entered();
    let shown = session.blocks.shown.take();
    let root = session.root.clone();
    let map = session.map.as_mut()?;
    let terrain = &mut map.authoring.terrain;
    let before = (
        terrain.heights.0.clone(),
        terrain.water_heights.0.clone(),
        terrain.blocks.clone(),
        terrain.shape.clone(),
        terrain.ramps.clone(),
        terrain.outlines.clone(),
        terrain.blocks_base.clone(),
        terrain.curves.clone(),
        terrain.water_flow.0.clone(),
    );
    let prior = blocks.clone();
    change(&mut blocks);
    // The outlines (D191) laid over the base layer again, the edit's cells in it.
    blocks.settle_outlines(&prior);
    match shown {
        // The drag's preview showed nearly this: only what differs is applied to it (the
        // same grids as applying the whole map).
        Some((mut shown, applied)) => {
            blocks.apply_changed(&applied, &mut shown);
            *terrain = *shown;
        }
        None => blocks.apply(terrain),
    }
    let grids_same =
        !remade || (terrain.heights.0 == before.0 && terrain.water_heights.0 == before.1);
    if terrain.blocks == before.2
        && terrain.shape == before.3
        && terrain.ramps == before.4
        && terrain.outlines == before.5
        && terrain.blocks_base == before.6
        && terrain.curves == before.7
        && terrain.water_flow.0 == before.8
        && grids_same
    {
        return None;
    }
    let vertices = terrain.vertices();
    let span = terrain.span();
    // The blocks as a patch over what changed (a block a cell, a few megabytes whole on
    // the largest map), or whole when the map had none.
    let blocks = terrain.blocks.clone().unwrap_or_default().0;
    let mut commands = match &before.2 {
        Some(old) if old.0.len() == blocks.len() => {
            patch(&root, "terrain/blocks.grid", &old.0, &blocks, span)
                .into_iter()
                .collect()
        }
        _ => vec![Command::Grid {
            document: format!("{root}/terrain/blocks.grid"),
            element: Sample::Rgba8,
            width: span,
            height: span,
            bytes: blocks,
        }],
    };
    commands.push(Command::Grid {
        document: format!("{root}/terrain/blocked.grid"),
        element: Sample::U8,
        width: span,
        height: span,
        bytes: terrain.blocked.clone().unwrap_or_default().0,
    });
    // The sculpted ground (D122), whole: a few megabytes at the largest.
    if let Some(shape) = &terrain.shape
        && terrain.shape != before.3
    {
        commands.push(Command::Grid {
            document: format!("{root}/terrain/shape.grid"),
            element: Sample::I16,
            width: canopy_content::map::shape::corners(terrain.size) as u32,
            height: canopy_content::map::shape::corners(terrain.size) as u32,
            bytes: shape.0.clone(),
        });
    } else if terrain.shape.is_none() && before.3.is_some() {
        commands.push(Command::Delete {
            document: format!("{root}/terrain/shape.grid"),
        });
    }
    // The ramps (D160), whole: a few lines of JSON.
    if terrain.ramps != before.4 {
        let document = format!("{root}/{}", canopy_content::map::package::RAMPS_FILE);
        let value = serde_json::to_value(&terrain.ramps).unwrap_or_default();
        commands.push(if terrain.ramps.is_empty() {
            Command::Delete { document }
        } else if before.4.is_empty() {
            Command::Create {
                document,
                value: serde_json::json!({ "ramps": value }),
            }
        } else {
            Command::Set {
                document,
                pointer: "/ramps".into(),
                value,
                at: None,
            }
        });
    }
    // The outlines (D191), whole: a few lines of JSON.
    if terrain.outlines != before.5 {
        let document = format!("{root}/{}", canopy_content::map::package::OUTLINES_FILE);
        let value = serde_json::to_value(&terrain.outlines).unwrap_or_default();
        commands.push(if terrain.outlines.is_empty() {
            Command::Delete { document }
        } else if before.5.is_empty() {
            Command::Create {
                document,
                value: serde_json::json!({ "outlines": value }),
            }
        } else {
            Command::Set {
                document,
                pointer: "/outlines".into(),
                value,
                at: None,
            }
        });
    }
    // The lakes, ramps on outlines, rivers and hills (D191), whole: a few lines of JSON.
    if terrain.curves != before.7 {
        let document = format!("{root}/{}", canopy_content::map::package::CURVES_FILE);
        let value = serde_json::to_value(&terrain.curves).unwrap_or_default();
        commands.push(if terrain.curves.is_empty() {
            Command::Delete { document }
        } else if before.7.is_empty() {
            Command::Create { document, value }
        } else {
            Command::Set {
                document,
                pointer: String::new(),
                value,
                at: None,
            }
        });
    }
    // The rivers' flow (D191), whole when it changed.
    if terrain.water_flow.0 != before.8 {
        commands.push(Command::Grid {
            document: format!("{root}/terrain/water-flow.grid"),
            element: Sample::Rgba8,
            width: span,
            height: span,
            bytes: terrain.water_flow.0.clone(),
        });
    }
    // The base layer under them, as a patch over what changed (whole when it is new).
    if terrain.blocks_base != before.6 {
        let document = format!("{root}/{}", canopy_content::map::package::BLOCKS_BASE_FILE);
        match (&before.6, &terrain.blocks_base) {
            (_, None) => commands.push(Command::Delete { document }),
            (Some(old), Some(new)) if old.0.len() == new.0.len() => commands.extend(patch(
                &root,
                canopy_content::map::package::BLOCKS_BASE_FILE,
                &old.0,
                &new.0,
                span,
            )),
            (_, Some(new)) => commands.push(Command::Grid {
                document,
                element: Sample::Rgba8,
                width: span,
                height: span,
                bytes: new.0.clone(),
            }),
        }
    }
    for (file, old, new) in [
        ("terrain/heights.grid", &before.0, &terrain.heights.0),
        (
            "terrain/water-heights.grid",
            &before.1,
            &terrain.water_heights.0,
        ),
    ] {
        if let Some(patch) = patch(&root, file, old, new, vertices) {
            commands.push(patch);
        }
    }
    session.own = true;
    session.stale = true;
    Some(step(session, label, commands))
}

/// Sets the map's ramps (D160) to `ramps`, making their ground again: one undo step.
pub fn set_ramps(
    session: &mut Session,
    label: &str,
    ramps: Vec<canopy_content::map::ramp::Ramp>,
) -> Option<crate::tabs::Edit> {
    let blocks = blocks_of(session)?;
    commit(session, label, blocks, |blocks| blocks.ramps = ramps)
}

/// Lays `ramp` (and its twin in the mirror, where it fits): one undo step.
pub fn place_ramp(
    session: &mut Session,
    ramp: canopy_content::map::ramp::Ramp,
) -> Option<crate::tabs::Edit> {
    let blocks = blocks_of(session)?;
    let size = session.map.as_ref().map_or(0, |m| m.size);
    let ramps = ramps::laid(&blocks, ramp, session.blocks.symmetry, size);
    set_ramps(session, "Lay a ramp", ramps)
}

/// Gives ramp `index` `stamp`'s size, cut and edges, its ground made again: one undo step,
/// or why it cannot.
pub fn change_ramp(
    session: &mut Session,
    index: usize,
    stamp: canopy_content::map::ramp::Stamp,
) -> Result<Option<crate::tabs::Edit>, String> {
    let blocks = blocks_of(session).ok_or("The map has no blocks")?;
    let ramps = ramps::changed(&blocks, index, stamp)?;
    Ok(set_ramps(session, "Change a ramp", ramps))
}

/// Takes ramp `index` away, the cliff standing as before: one undo step.
pub fn remove_ramp(session: &mut Session, index: usize) -> Option<crate::tabs::Edit> {
    let blocks = blocks_of(session)?;
    let mut ramps = blocks.ramps.clone();
    if index >= ramps.len() {
        return None;
    }
    ramps.remove(index);
    session.blocks.ramp_selected = None;
    set_ramps(session, "Remove a ramp", ramps)
}

/// Starts the session's map again from flat ground.
pub fn flatten(session: &mut Session) -> Option<crate::tabs::Edit> {
    let map = session.map.as_ref()?;
    let blocks = Blocks::flat(map.size);
    commit(session, "Flat blocks", blocks, |_| {})
}

/// Writes the sculpted offsets `values` (rows along x, in centimetres) from the corner
/// nearest world point `from` (D122): scripts and importers set the shape exactly. Locked
/// corners stay at their level and every value within range, as the map stores them.
pub fn set_shape(
    session: &mut Session,
    from: [f32; 2],
    values: &[Vec<i16>],
) -> Option<crate::tabs::Edit> {
    let blocks = blocks_of(session)?;
    commit(session, "Set ground shape", blocks, |blocks| {
        let n = blocks.corners() as i32;
        let b = canopy_content::map::shape::SHAPE_STEP as f32;
        let halo = MAP_HALO as f32;
        let i0 = ((from[0] + halo) / b).round() as i32;
        let j0 = ((from[1] + halo) / b).round() as i32;
        let shape = blocks
            .shape
            .get_or_insert_with(|| vec![0; (n * n) as usize]);
        for (dj, row) in values.iter().enumerate() {
            for (di, &v) in row.iter().enumerate() {
                let (i, j) = (i0 + di as i32, j0 + dj as i32);
                if i >= 0 && j >= 0 && i < n && j < n {
                    shape[(j * n + i) as usize] = v;
                }
            }
        }
    })
}

/// One block edit, as a drag of a tool does it.
#[derive(Debug, Clone)]
pub struct BlockOp {
    pub tool: BlockTool,
    /// Columns (inclusive) of the dragged area.
    pub from: (i32, i32),
    pub to: (i32, i32),
    /// Shift: lower for Raise, remove for Ramp and Cut.
    pub reverse: bool,
    pub kind: BlockKind,
    /// Level: the level to set (default: the level where the drag began).
    pub level: Option<u8>,
    /// Cut: the world point (x, z) whose nearest corner of `to` is cut; Ramp: where the
    /// ramp is centred (or, removing, a point on it).
    pub point: Option<[f32; 2]>,
    /// The stroke in world cells (x, z): a brush tool's line, the cells painted (or with
    /// `fill`, the outline filled).
    pub path: Vec<[f32; 2]>,
    /// Block tools follow `path` instead of the box.
    pub brush: bool,
    /// The brush's radius: blocks for block tools, cells for Cells.
    pub radius: f32,
    /// Cells: fill the polygon `path` instead of painting along it.
    pub fill: bool,
    /// Shape: its brush.
    pub sculpt: Option<sculpt::Sculpt>,
    /// Ground: the soil painted (0 the base, n the biome's ground layer n); Walls: the wall
    /// (0 the biome's, n its wall n); Grass: the kind (n the biome's grass n).
    pub ground: u8,
    /// Slope: which side of the edge gives way.
    pub slope: slope::SlopeMode,
    /// Ramp: what it stamps, centred on `point`.
    pub ramp: ramp::Stamp,
}

impl BlockOp {
    /// An op over the box `from`–`to`.
    pub fn new(tool: BlockTool, from: (i32, i32), to: (i32, i32)) -> Self {
        Self {
            tool,
            from,
            to,
            reverse: false,
            kind: BlockKind::Ground,
            level: None,
            point: None,
            path: Vec::new(),
            brush: false,
            radius: 1.0,
            fill: false,
            sculpt: None,
            ground: 0,
            slope: slope::SlopeMode::default(),
            ramp: ramp::Stamp::default(),
        }
    }
}

/// The distance from `p` to the polyline `path`.
pub(super) fn to_path(p: Vec2, path: &[[f32; 2]]) -> f32 {
    let points: Vec<Vec2> = path.iter().map(|q| Vec2::from_array(*q)).collect();
    match points.as_slice() {
        [] => f32::MAX,
        [only] => p.distance(*only),
        _ => points
            .windows(2)
            .map(|w| {
                let (a, b) = (w[0], w[1]);
                let ab = b - a;
                let t = ((p - a).dot(ab) / ab.length_squared().max(1e-6)).clamp(0.0, 1.0);
                p.distance(a + ab * t)
            })
            .fold(f32::MAX, f32::min),
    }
}

/// Whether `p` lies inside the polygon `path`.
pub(super) fn inside(p: Vec2, path: &[[f32; 2]]) -> bool {
    let mut odd = false;
    let n = path.len();
    for i in 0..n {
        let (a, b) = (path[i], path[(i + n - 1) % n]);
        if (a[1] > p.y) != (b[1] > p.y) && p.x < (b[0] - a[0]) * (p.y - a[1]) / (b[1] - a[1]) + a[0]
        {
            odd = !odd;
        }
    }
    odd
}

/// The centre of block (`x`, `z`) in world cells.
pub(super) fn centre(x: i32, z: i32) -> Vec2 {
    let halo = MAP_HALO as f32;
    Vec2::new(x as f32 + 0.5 - halo, z as f32 + 0.5 - halo)
}

/// The blocks an op works on: its box, or those within its brush of its stroke.
pub fn footprint(blocks: &Blocks, op: &BlockOp) -> Vec<(i32, i32)> {
    // An outline filled: every column whose centre is inside it.
    if op.fill && op.path.len() >= 3 && !op.tool.cellwise() {
        let (lo, hi) = op.path.iter().fold(
            (Vec2::splat(f32::MAX), Vec2::splat(f32::MIN)),
            |(lo, hi), p| (lo.min(Vec2::from_array(*p)), hi.max(Vec2::from_array(*p))),
        );
        let (x0, z0) = blocks.column_at(lo.x, lo.y);
        let (x1, z1) = blocks.column_at(hi.x, hi.y);
        return area((x0, z0), (x1, z1))
            .filter(|&(x, z)| blocks.get(x, z).is_some() && inside(centre(x, z), &op.path))
            .collect();
    }
    if !op.tool.strokes(op.brush) || op.path.is_empty() {
        return area(op.from, op.to).collect();
    }
    let reach = op.radius.max(0.0) + 0.5;
    let path = &op.path;
    let (lo, hi) = path.iter().fold(
        (Vec2::splat(f32::MAX), Vec2::splat(f32::MIN)),
        |(lo, hi), p| (lo.min(Vec2::from_array(*p)), hi.max(Vec2::from_array(*p))),
    );
    let (x0, z0) = blocks.column_at(lo.x - reach, lo.y - reach);
    let (x1, z1) = blocks.column_at(hi.x + reach, hi.y + reach);
    area((x0, z0), (x1, z1))
        .filter(|&(x, z)| blocks.get(x, z).is_some() && to_path(centre(x, z), path) <= reach)
        .collect()
}

/// The cells Cells paints: within its radius of the stroke, or inside the filled outline.
pub(super) fn cell_footprint(blocks: &Blocks, op: &BlockOp) -> Vec<(i32, i32)> {
    let halo = MAP_HALO as i32;
    let n = blocks.side as i32;
    let reach = op.radius.max(0.5);
    let (lo, hi) = op.path.iter().fold(
        (Vec2::splat(f32::MAX), Vec2::splat(f32::MIN)),
        |(lo, hi), p| (lo.min(Vec2::from_array(*p)), hi.max(Vec2::from_array(*p))),
    );
    if op.path.is_empty() {
        return Vec::new();
    }
    let pad = if op.fill { 0.0 } else { reach + 1.0 };
    let (x0, x1) = ((lo.x - pad).floor() as i32, (hi.x + pad).ceil() as i32);
    let (z0, z1) = ((lo.y - pad).floor() as i32, (hi.y + pad).ceil() as i32);
    let mut out = Vec::new();
    for z in z0..=z1 {
        for x in x0..=x1 {
            let (cx, cz) = (x + halo, z + halo);
            if cx < 0 || cz < 0 || cx >= n || cz >= n {
                continue;
            }
            let p = Vec2::new(x as f32 + 0.5, z as f32 + 0.5);
            let hit = if op.fill {
                inside(p, &op.path)
            } else {
                to_path(p, &op.path) <= reach
            };
            if hit {
                out.push((cx, cz));
            }
        }
    }
    out
}

/// The step `op` makes of the session's blocks (none when nothing changes).
pub fn apply(session: &mut Session, op: &BlockOp) -> Option<crate::tabs::Edit> {
    if op.tool == BlockTool::Ground {
        return paint_ground(session, op);
    }
    if matches!(op.tool, BlockTool::Walls | BlockTool::Grass) {
        return paint_cells(session, op);
    }
    let blocks = blocks_of(session)?;
    let start = blocks.at(op.from.0, op.from.1);
    let reverse = op.reverse;
    let label = match op.tool {
        BlockTool::Raise if reverse => "Lower blocks",
        BlockTool::Raise => "Raise blocks",
        BlockTool::Level => "Level blocks",
        BlockTool::Paint => "Paint blocks",
        BlockTool::Ramp if reverse => "Remove a ramp",
        BlockTool::Ramp => "Ramp",
        BlockTool::Cut => "Cut a block",
        BlockTool::Cells if reverse => "Paint cells ground",
        BlockTool::Cells => "Paint cells",
        BlockTool::Place
        | BlockTool::Select
        | BlockTool::Lights
        | BlockTool::Ground
        | BlockTool::Walls
        | BlockTool::Grass
        | BlockTool::Detail
        | BlockTool::Scatter
        | BlockTool::Patch
        | BlockTool::Outline
        | BlockTool::River
        | BlockTool::Hill => {
            return None;
        }
        BlockTool::Round if reverse => "Uncut corners",
        BlockTool::Round => "Round corners",
        BlockTool::Slope if reverse => "Level a hill",
        BlockTool::Slope => "Slope",
        BlockTool::Shape => match op.sculpt.as_ref().map(|s| s.brush) {
            Some(sculpt::Brush::Lower) => "Lower ground",
            Some(sculpt::Brush::Smooth) => "Smooth ground",
            Some(sculpt::Brush::Flatten) => "Flatten ground",
            Some(sculpt::Brush::Reset) => "Level ground",
            Some(sculpt::Brush::Roughen) => "Roughen ground",
            _ => "Raise ground",
        },
    };
    let current = blocks.clone();
    let size = session.map.as_ref().map_or(0, |m| m.size);
    let symmetry = session.blocks.symmetry;
    commit(session, label, current, |blocks| {
        let twin = (symmetry != Symmetry::None).then(|| symmetry.op(op, size, blocks.side as i32));
        change_mirrored(blocks, op, start, twin.as_ref(), symmetry);
    })
}

/// The ground (Ground), the walls' texture (Walls, D125) or the grass (Grass, D127)
/// painted cell by cell along `op`'s stroke (and its mirror's), as one undo step writing
/// `terrain/walls.grid` or `terrain/grass-cover.grid`.
pub(super) fn paint_cells(session: &mut Session, op: &BlockOp) -> Option<crate::tabs::Edit> {
    let blocks = blocks_of(session)?;
    let size = session.map.as_ref().map_or(0, |m| m.size);
    let symmetry = session.blocks.symmetry;
    let mut cells = cell_footprint(&blocks, op);
    if symmetry != Symmetry::None {
        cells.extend(cell_footprint(
            &blocks,
            &symmetry.op(op, size, blocks.side as i32),
        ));
    }
    let root = session.root.clone();
    let map = session.map.as_mut()?;
    let terrain = &mut map.authoring.terrain;
    let span = terrain.span() as usize;
    let value = if op.reverse { 0 } else { op.ground };
    let (grid, file) = match op.tool {
        BlockTool::Walls => (&mut terrain.walls, "walls"),
        _ => (&mut terrain.grass_cover, "grass-cover"),
    };
    let ground = grid.get_or_insert_with(|| canopy_content::map::grid::Grid(vec![0; span * span]));
    if ground.0.len() != span * span {
        ground.0 = vec![0; span * span];
    }
    let mut changed = false;
    for (x, z) in cells {
        let i = z as usize * span + x as usize;
        if let Some(c) = ground.0.get_mut(i)
            && *c != value
        {
            *c = value;
            changed = true;
        }
    }
    if !changed {
        return None;
    }
    let bytes = ground.0.clone();
    session.own = true;
    session.stale = true;
    let label = match (op.tool, op.reverse) {
        (BlockTool::Walls, true) => "Walls back to the biome's",
        (BlockTool::Walls, false) => "Paint walls",
        (_, true) => "Clear grass",
        (_, false) => "Paint grass",
    };
    Some(step(
        session,
        label,
        vec![Command::Grid {
            document: format!("{root}/terrain/{file}.grid"),
            element: Sample::U8,
            width: span as u32,
            height: span as u32,
            bytes,
        }],
    ))
}

/// The Ground brush (D188): paints the chosen layer's weight (`op.ground`, the biome's
/// layer index) over the paint's samples within the stroke's radius (or inside its filled
/// outline), by the brush's strength and falloff (`op.sculpt`); the other layers give way
/// by as much. Shift (`op.reverse`), or the base layer, takes every layer back towards the
/// base. Writes `terrain/paint.grid`.
pub(super) fn paint_ground(session: &mut Session, op: &BlockOp) -> Option<crate::tabs::Edit> {
    use canopy_content::map::paint::{PAINT_PER_CELL, Paint};
    let blocks = blocks_of(session)?;
    let size = session.map.as_ref().map_or(0, |m| m.size);
    let symmetry = session.blocks.symmetry;
    let mut ops = vec![op.clone()];
    if symmetry != Symmetry::None {
        ops.push(symmetry.op(op, size, blocks.side as i32));
    }
    let brush = op.sculpt.clone().unwrap_or_default();
    let (strength, falloff, noise) = (brush.strength.clamp(0.0, 1.0), brush.falloff, brush.noise);
    let reach = op.radius.max(0.25);
    let root = session.root.clone();
    let map = session.map.as_mut()?;
    let terrain = &mut map.authoring.terrain;
    let mut paint = terrain
        .weights
        .as_ref()
        .and_then(|g| Paint::decode(g, terrain.size).ok())
        .unwrap_or_else(|| Paint::empty(terrain.size, 0));
    let side = paint.side;
    let layer = usize::from(op.ground);
    let erase = op.reverse || layer == 0;
    if !erase {
        paint.ensure(layer);
    }
    // The samples within reach of any stroke, each with the brush's strongest weight there.
    let per = PAINT_PER_CELL as f32;
    let halo = MAP_HALO as f32;
    let mut touched: std::collections::BTreeMap<usize, f32> = std::collections::BTreeMap::new();
    for o in &ops {
        if o.path.is_empty() {
            continue;
        }
        let (lo, hi) = o.path.iter().fold(
            (Vec2::splat(f32::MAX), Vec2::splat(f32::MIN)),
            |(lo, hi), p| (lo.min(Vec2::from_array(*p)), hi.max(Vec2::from_array(*p))),
        );
        let pad = if o.fill { 0.0 } else { reach };
        let index = |v: f32| ((v + halo) * per).floor() as i64;
        let (i0, i1) = (
            index(lo.x - pad).max(0),
            (index(hi.x + pad) + 1).min(side as i64 - 1),
        );
        let (j0, j1) = (
            index(lo.y - pad).max(0),
            (index(hi.y + pad) + 1).min(side as i64 - 1),
        );
        for j in j0..=j1 {
            for i in i0..=i1 {
                let at = Vec2::from_array(Paint::at(i as usize, j as usize));
                let w = if o.fill {
                    if inside(at, &o.path) { 1.0 } else { 0.0 }
                } else {
                    sculpt::weight(to_path(at, &o.path), reach, falloff)
                        * sculpt::speckle(at, noise)
                } * strength;
                if w > 0.0 {
                    let k = j as usize * side + i as usize;
                    let e = touched.entry(k).or_insert(0.0);
                    *e = e.max(w);
                }
            }
        }
    }
    let before = paint.layers.clone();
    for (&k, &t) in &touched {
        for (c, slice) in paint.layers.iter_mut().enumerate() {
            let v = f32::from(slice[k]);
            slice[k] = if !erase && c + 1 == layer {
                (v + (255.0 - v) * t).round() as u8
            } else {
                (v * (1.0 - t)).round() as u8
            };
        }
    }
    if paint.layers == before {
        return None;
    }
    let grid = paint.encode();
    let rows = Paint::rows(&grid, terrain.size);
    terrain.weights = (!grid.0.is_empty()).then(|| grid.clone());
    session.own = true;
    session.stale = true;
    let label = if erase {
        "Ground back to the base"
    } else {
        "Paint the ground"
    };
    let document = format!("{root}/terrain/paint.grid");
    let command = if grid.0.is_empty() {
        Command::Delete { document }
    } else {
        Command::Grid {
            document,
            element: Sample::U8,
            width: side as u32,
            height: rows,
            bytes: grid.0,
        }
    };
    Some(step(session, label, vec![command]))
}

/// `op`, then its mirror `twin`: a column both reach is raised or lowered once (a plateau
/// raised across the mirror line is one level high, not two); the other tools set what
/// they set, so doing them twice is the same.
pub(super) fn change_mirrored(
    blocks: &mut Blocks,
    op: &BlockOp,
    start: Block,
    twin: Option<&BlockOp>,
    symmetry: Symmetry,
) {
    // A ramp and its twin are checked together, then laid.
    if op.tool == BlockTool::Ramp {
        let side = blocks.side as i32;
        let size = (side as u32).saturating_sub(2 * MAP_HALO);
        let symmetry = if twin.is_some() {
            symmetry
        } else {
            Symmetry::None
        };
        ramp::stamp(blocks, op, symmetry, size);
        return;
    }
    // A stroke and its mirror sculpt as one (a corner both reach changes once).
    if op.tool == BlockTool::Shape {
        if let Some(brush) = &op.sculpt {
            let mut paths: Vec<&[[f32; 2]]> = vec![&op.path];
            if let Some(twin) = twin {
                paths.push(&twin.path);
            }
            // Roughen's bumps differ stroke by stroke, the same while one is drawn.
            let mut brush = brush.clone();
            if let Some(p) = op.path.first() {
                brush.seed ^= (u64::from(p[0].to_bits()) << 32) | u64::from(p[1].to_bits());
            }
            sculpt::stroke(blocks, &paths, op.radius, &brush, symmetry);
        }
        return;
    }
    let first: std::collections::BTreeSet<(i32, i32)> = match twin {
        Some(_) if op.tool == BlockTool::Raise => footprint(blocks, op).into_iter().collect(),
        _ => Default::default(),
    };
    change(blocks, op, start);
    let Some(twin) = twin else {
        return;
    };
    let start = blocks.at(twin.from.0, twin.from.1);
    if first.is_empty() {
        change(blocks, twin, start);
        return;
    }
    let reverse = twin.reverse;
    for (x, z) in footprint(blocks, twin) {
        if first.contains(&(x, z)) {
            continue;
        }
        if let Some(mut b) = blocks.get(x, z) {
            b.level = if reverse {
                b.level.saturating_sub(1)
            } else {
                (b.level + 1).min(MAX_LEVEL)
            };
            blocks.set(x, z, b);
        }
    }
}

/// What `op` does to `blocks`; `start` is the block its drag began on.
pub(super) fn change(blocks: &mut Blocks, op: &BlockOp, start: Block) {
    let reverse = op.reverse;
    let columns = footprint(blocks, op);
    match op.tool {
        BlockTool::Raise => {
            for &(x, z) in &columns {
                if let Some(mut b) = blocks.get(x, z) {
                    b.level = if reverse {
                        b.level.saturating_sub(1)
                    } else {
                        (b.level + 1).min(MAX_LEVEL)
                    };
                    blocks.set(x, z, b);
                }
            }
        }
        BlockTool::Level => {
            let level = op.level.unwrap_or(start.level).min(MAX_LEVEL);
            for &(x, z) in &columns {
                if let Some(mut b) = blocks.get(x, z) {
                    b.level = level;
                    blocks.set(x, z, b);
                }
            }
        }
        BlockTool::Paint => {
            for &(x, z) in &columns {
                if let Some(mut b) = blocks.get(x, z) {
                    b.kind = op.kind;
                    blocks.set(x, z, b);
                }
            }
        }
        BlockTool::Ramp => {
            ramp::stamp(blocks, op, Symmetry::None, 0);
        }
        BlockTool::Cut => {
            let (x, z) = op.to;
            if let (Some(mut b), Some(p)) = (blocks.get(x, z), op.point) {
                let halo = MAP_HALO as f32;
                let u = p[0] + halo - x as f32;
                let v = p[1] + halo - z as f32;
                let corner = match (u > 0.5, v > 0.5) {
                    (false, false) => Cut::NorthWest,
                    (true, false) => Cut::NorthEast,
                    (true, true) => Cut::SouthEast,
                    (false, true) => Cut::SouthWest,
                };
                b.cut = if reverse || b.cut == corner {
                    Cut::None
                } else {
                    corner
                };
                blocks.set(x, z, b);
            }
        }
        BlockTool::Cells => {
            let kind = if reverse { BlockKind::Ground } else { op.kind };
            for (x, z) in cell_footprint(blocks, op) {
                if let Some(mut b) = blocks.get(x, z) {
                    b.kind = kind;
                    blocks.set(x, z, b);
                }
            }
        }
        BlockTool::Place
        | BlockTool::Select
        | BlockTool::Shape
        | BlockTool::Outline
        | BlockTool::River
        | BlockTool::Hill
        | BlockTool::Lights
        | BlockTool::Ground
        | BlockTool::Walls
        | BlockTool::Grass
        | BlockTool::Detail
        | BlockTool::Scatter
        | BlockTool::Patch => {}
        BlockTool::Round => round(blocks, &columns, reverse),
        BlockTool::Slope => {
            slope::stroke(blocks, op);
        }
    }
}

/// Cuts the turning corners of the plateaus among `columns` at 45° (the importers).
pub(crate) fn round_columns(blocks: &mut Blocks, columns: &[(i32, i32)]) {
    round(blocks, columns, false);
}

/// Cuts the convex corners of `columns` at 45°: a corner where both neighbours beside it
/// are lower (and the one across it no higher), so a plateau's outline rounds off; with
/// `reverse`, takes those cuts away. Ramps and slopes keep their own.
pub(super) fn round(blocks: &mut Blocks, columns: &[(i32, i32)], reverse: bool) {
    let mut cuts = Vec::new();
    for &(x, z) in columns {
        let Some(b) = blocks.get(x, z) else { continue };
        if b.kind.sloped() {
            continue;
        }
        if reverse {
            cuts.push((x, z, Cut::None));
            continue;
        }
        let lower = |n: Block| {
            n.depth() < b.depth() || (n.level == b.level && n.kind.closed() && !b.kind.closed())
        };
        let corners: Vec<Cut> = [
            ((-1, -1), Cut::NorthWest),
            ((1, -1), Cut::NorthEast),
            ((1, 1), Cut::SouthEast),
            ((-1, 1), Cut::SouthWest),
        ]
        .into_iter()
        .filter(|&((dx, dz), _)| {
            let (a, c, d) = (
                blocks.at(x + dx, z),
                blocks.at(x, z + dz),
                blocks.at(x + dx, z + dz),
            );
            lower(a) && lower(c) && d.level <= b.level
        })
        .map(|(_, cut)| cut)
        .collect();
        // One turning corner: cut it; a block sticking out on two sides keeps its shape.
        if let [cut] = corners.as_slice() {
            cuts.push((x, z, *cut));
        }
    }
    for (x, z, cut) in cuts {
        if let Some(mut b) = blocks.get(x, z) {
            b.cut = cut;
            blocks.set(x, z, b);
        }
    }
}

/// A drag's preview: the terrain before it, its key and the blocks the map shows.
#[derive(Debug, Clone)]
pub struct Preview {
    original: Box<canopy_content::map::TerrainData>,
    pub(super) key: String,
    applied: Blocks,
}

/// Shows what `op` will do while its drag is under way: the map's grids as they would be,
/// none of it in the documents (the drag's end makes the one undo step).
pub(super) fn live_preview(session: &mut Session, op: &BlockOp) {
    let key = format!(
        "{:?}{:?}{}{:?}{}",
        op.from,
        op.to,
        op.path.len(),
        op.path.last(),
        op.reverse
    );
    if session
        .blocks
        .preview
        .as_ref()
        .is_some_and(|p| p.key == key)
    {
        return;
    }
    let _span = tracing::info_span!("block_preview").entered();
    let symmetry = session.blocks.symmetry;
    let shown = session.blocks.preview.take();
    let Some(map) = session.map.as_mut() else {
        return;
    };
    let size = map.size;
    let terrain = &mut map.authoring.terrain;
    // The blocks as they were before the drag, changed by the drag as it is now.
    let (original, shown) = match shown {
        Some(p) => (p.original, Some(p.applied)),
        None => (Box::new(terrain.clone()), None),
    };
    let Some(Ok(mut blocks)) = Blocks::of(&original) else {
        // As the terrain before the drag (a shown preview goes).
        if shown.is_some() {
            map.authoring.terrain = *original;
            session.stale = true;
        }
        return;
    };
    let start = blocks.at(op.from.0, op.from.1);
    let twin = (symmetry != Symmetry::None).then(|| symmetry.op(op, size, blocks.side as i32));
    change_mirrored(&mut blocks, op, start, twin.as_ref(), symmetry);
    // The map shows the last preview: only what differs from it is applied again (the same
    // grids as applying the whole map to the terrain before the drag).
    match &shown {
        Some(shown) => blocks.apply_changed(shown, terrain),
        None => blocks.apply(terrain),
    }
    session.blocks.preview = Some(Preview {
        original,
        key,
        applied: blocks,
    });
    session.stale = true;
}

/// Puts back the terrain a preview stood in for, keeping what the preview showed (the
/// terrain and the blocks it applied) for the drag's step.
pub(super) fn restore_keeping(
    session: &mut Session,
) -> Option<(Box<canopy_content::map::TerrainData>, Blocks)> {
    let preview = session.blocks.preview.take()?;
    let map = session.map.as_mut()?;
    let shown = std::mem::replace(&mut map.authoring.terrain, *preview.original);
    session.stale = true;
    Some((Box::new(shown), preview.applied))
}

/// Puts back the terrain a preview stood in for.
pub(super) fn restore(session: &mut Session) {
    if let Some(Preview { original, .. }) = session.blocks.preview.take()
        && let Some(map) = session.map.as_mut()
    {
        map.authoring.terrain = *original;
        session.stale = true;
    }
}

/// The rectangle of 4-byte samples where `new` differs from `old`, as a patch.
pub(super) fn patch(root: &str, file: &str, old: &[u8], new: &[u8], side: u32) -> Option<Command> {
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

/// The columns of a drag, inclusive.
pub(super) fn area(a: (i32, i32), b: (i32, i32)) -> impl Iterator<Item = (i32, i32)> {
    let (x0, x1) = (a.0.min(b.0), a.0.max(b.0));
    let (z0, z1) = (a.1.min(b.1), a.1.max(b.1));
    (z0..=z1).flat_map(move |z| (x0..=x1).map(move |x| (x, z)))
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(super) fn op(tool: BlockTool, from: (i32, i32), to: (i32, i32)) -> BlockOp {
        BlockOp::new(tool, from, to)
    }

    /// A session on flat ground at level 1, 128 cells a side.
    pub(super) fn flat_session() -> Session {
        let mut map: canopy_content::map::UtcMap = serde_json::from_value(serde_json::json!({
            "name": "Test",
            "size": 128,
            "playerStarts": [],
            "entities": [],
            "camps": [],
            "authoring": {"objects": [], "terrain": {
                "size": 128, "heights": "", "waterHeights": "", "waterFlow": "",
                "paint": []
            }}
        }))
        .expect("a test map");
        map.authoring.terrain = Blocks::flat(128).terrain(128);
        let mut session = Session::new("maps/test/flat.utcm");
        session.map = Some(map);
        session
    }

    pub(super) fn documents(edit: &crate::tabs::Edit) -> Vec<String> {
        edit.commands
            .iter()
            .map(|c| match c {
                Command::Set { document, .. }
                | Command::Insert { document, .. }
                | Command::Remove { document, .. }
                | Command::Create { document, .. }
                | Command::Delete { document }
                | Command::Grid { document, .. }
                | Command::Patch { document, .. } => document.clone(),
                #[allow(unreachable_patterns)]
                _ => String::new(),
            })
            .collect()
    }

    /// The editor's own commit writes the curves and the rivers' flow with the grids, as
    /// MCP's does: a river drawn by the River tool lands in curves.json and
    /// water-flow.grid, a hill in curves.json and shape.grid, a lake's depth in
    /// curves.json, and a cell edit afterwards keeps all of them.
    #[test]
    pub(super) fn the_curve_tools_commit_curves_and_flow() {
        use canopy_content::map::curves::{Hill, River};
        let mut session = flat_session();
        let (edit, id) = curve::create::<River>(
            &mut session,
            &[[20.0, 60.0], [60.0, 62.0], [62.0, 62.0], [100.0, 64.0]],
        )
        .expect("a river");
        let edit = edit.expect("a step");
        let written = documents(&edit);
        let has = |list: &[String], name: &str| list.iter().any(|d| d.ends_with(name));
        assert!(has(&written, "terrain/curves.json"), "{written:?}");
        assert!(has(&written, "terrain/water-flow.grid"), "{written:?}");
        assert_eq!(id, "river-1");
        let terrain = &session.map.as_ref().unwrap().authoring.terrain;
        assert_eq!(terrain.curves.rivers.len(), 1);
        // A point's surface dropping a level makes a waterfall.
        let edit = curve::edit::<River>(&mut session, &id, "River surface", |r, _| {
            r.surface = vec![2.25, 2.25, -0.75, -0.75]
        })
        .expect("a change")
        .expect("a step");
        assert!(has(&documents(&edit), "terrain/water-flow.grid"));
        let river = session
            .map
            .as_ref()
            .unwrap()
            .authoring
            .terrain
            .curves
            .rivers[0]
            .clone();
        assert_eq!(rivers::waterfalls(&river), 1);

        let (edit, _) = curve::create::<Hill>(
            &mut session,
            &[[30.0, 20.0], [50.0, 20.0], [50.0, 40.0], [30.0, 40.0]],
        )
        .expect("a hill");
        let written = documents(&edit.expect("a step"));
        assert!(has(&written, "terrain/curves.json"), "{written:?}");
        assert!(has(&written, "terrain/shape.grid"), "{written:?}");

        // A cell edit elsewhere keeps the curves as they are.
        let before = session
            .map
            .as_ref()
            .unwrap()
            .authoring
            .terrain
            .curves
            .clone();
        apply(&mut session, &op(BlockTool::Raise, (110, 110), (115, 115))).expect("a raise");
        let after = &session.map.as_ref().unwrap().authoring.terrain.curves;
        assert_eq!(&before, after);
    }

    /// A lake drawn by the Outline tool keeps its depth, and a ramp laid on a plateau's
    /// curve stands from the plateau down to the plain, each one step writing curves.json.
    #[test]
    pub(super) fn a_lake_and_a_ramp_on_an_outline() {
        use canopy_content::map::outline::OutlineKind;
        let mut session = flat_session();
        let (edit, lake) = outlines::create(
            &mut session,
            &[[20.0, 20.0], [40.0, 20.0], [40.0, 34.0], [20.0, 34.0]],
            1,
            OutlineKind::Ground,
            &[],
        )
        .expect("an outline");
        assert!(edit.is_some());
        let edit = outlines::set_water(&mut session, &lake, 2.25, 0.4)
            .expect("a lake")
            .expect("a step");
        let terrain = &session.map.as_ref().unwrap().authoring.terrain;
        assert_eq!(terrain.curves.lakes.len(), 1);
        assert_eq!(terrain.outlines[0].kind, OutlineKind::Water);
        assert!(documents(&edit).iter().any(|d| d.ends_with("curves.json")));
        let (_, plateau) = outlines::create(
            &mut session,
            &[[70.0, 50.0], [100.0, 50.0], [100.0, 80.0], [70.0, 80.0]],
            2,
            OutlineKind::Ground,
            &[0, 1, 2, 3],
        )
        .expect("a plateau");
        // Halfway along its west side (from point 3 back to point 0), falling west.
        let edit = outlines::add_ramp(&mut session, &plateau, 3.5)
            .expect("a ramp")
            .expect("a step");
        assert!(documents(&edit).iter().any(|d| d.ends_with("curves.json")));
        let blocks = blocks_of(&session).unwrap();
        assert_eq!(blocks.curves.ramps.len(), 1);
        let r = &blocks.curves.ramps[0];
        assert_eq!(outlines::ramp_fits(&blocks, r, Some(0)), Ok((2, 1)));
        // Too short for its drop is refused with the reason.
        let refused =
            outlines::change_ramp(&mut session, &plateau, 0, "Ramp length", |r| r.length = 6);
        assert_eq!(refused.err().as_deref(), Some("Too short: needs 8 m"));
        outlines::remove_ramp(&mut session, &plateau, 0)
            .expect("removed")
            .expect("a step");
        assert!(blocks_of(&session).unwrap().curves.ramps.is_empty());
    }

    #[test]
    pub(super) fn a_point_mirrored_edit_leaves_the_blocks_symmetric() {
        let mut blocks = Blocks::flat(256);
        let side = blocks.side as i32;
        let raise = op(BlockTool::Raise, (40, 48), (59, 63));
        // A ramp down the plateau's east edge (blocks 56 to 63, rows 52 to 59).
        let mut ramp = op(BlockTool::Ramp, (0, 0), (0, 0));
        ramp.point = Some([44.0, 40.0]);
        ramp.ramp = ramp::Stamp {
            dir: 1,
            width: 8,
            length: 8,
        };
        for edit in [raise, ramp] {
            let start = blocks.at(edit.from.0, edit.from.1);
            let twin = Symmetry::Point.op(&edit, 256, side);
            change_mirrored(&mut blocks, &edit, start, Some(&twin), Symmetry::Point);
        }
        assert_eq!(blocks.at(61, 57).kind, BlockKind::Ramp, "the ramp is laid");
        for z in 0..side {
            for x in 0..side {
                let (a, b) = (blocks.at(x, z), blocks.at(side - 1 - x, side - 1 - z));
                assert_eq!((a.level, a.kind), (b.level, b.kind), "at {x}, {z}");
                // The twin ramp falls the other way, half a turn round.
                if a.kind == BlockKind::Ramp {
                    assert_eq!((a.ramp + 3) % 8 + 1, b.ramp);
                }
            }
        }
    }

    #[test]
    pub(super) fn raising_across_the_mirror_line_lifts_every_column_once() {
        let mut blocks = Blocks::flat(256);
        let side = blocks.side as i32;
        let middle = side / 2;
        let raise = op(BlockTool::Raise, (middle - 4, 10), (middle + 2, 12));
        let twin = Symmetry::MirrorX.op(&raise, 256, side);
        let start = blocks.at(raise.from.0, raise.from.1);
        let before = blocks.at(middle, 11).level;
        change_mirrored(&mut blocks, &raise, start, Some(&twin), Symmetry::MirrorX);
        for x in middle - 4..=middle + 3 {
            assert_eq!(blocks.at(x, 11).level, before + 1, "column {x}");
        }
    }

    #[test]
    pub(super) fn round_cuts_the_turning_corners_of_a_plateau_only() {
        let mut blocks = Blocks::flat(256);
        for z in 20..26 {
            for x in 20..26 {
                blocks.set(x, z, Block::ground(2));
            }
        }
        let all = op(BlockTool::Round, (18, 18), (28, 28));
        let start = blocks.at(18, 18);
        change(&mut blocks, &all, start);
        assert_eq!(blocks.at(20, 20).cut, Cut::NorthWest);
        assert_eq!(blocks.at(25, 20).cut, Cut::NorthEast);
        assert_eq!(blocks.at(25, 25).cut, Cut::SouthEast);
        assert_eq!(blocks.at(20, 25).cut, Cut::SouthWest);
        // Along the straight edges and inside, nothing is cut.
        assert_eq!(blocks.at(22, 20).cut, Cut::None);
        assert_eq!(blocks.at(22, 22).cut, Cut::None);
    }
}
