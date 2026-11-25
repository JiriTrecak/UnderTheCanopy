//! The block editor's edits, free of egui: the commit pipeline (blocks checked, laid and
//! made into the map's grids as one undo step), ramps, the shape, and the block tools'
//! operations with the live preview of a drag.

use super::geom::to_path;
use super::*;
use crate::document::{Command, Sample};
use crate::map::Session;
use crate::map::view::step;
use canopy_content::map::MAP_HALO;
use canopy_content::map::blocks::{Block, BlockKind, Blocks, Cut, MAX_LEVEL};
use glam::Vec2;

/// The map's blocks, when it has them.
pub fn blocks_of(session: &Session) -> Option<Blocks> {
    let map = session.map.as_ref()?;
    Blocks::of(&map.authoring.terrain)?.ok()
}

/// The map's blocks as the view shows them, decoded once a load of the map (what the
/// tools draw and hover over; an edit takes [`blocks_of`]).
pub fn blocks_seen(session: &mut Session) -> Option<std::sync::Arc<Blocks>> {
    if let Some((loaded, blocks)) = &session.blocks.caches.decoded
        && *loaded == session.loaded_at
        && loaded.is_some()
    {
        return Some(blocks.clone());
    }
    let blocks = std::sync::Arc::new(blocks_of(session)?);
    session.blocks.caches.decoded = Some((session.loaded_at, blocks.clone()));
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
    mut blocks: Blocks,
    change: impl FnOnce(&mut Blocks),
) -> Option<crate::tabs::Edit> {
    let _span = tracing::info_span!("block_commit").entered();
    let shown = session.blocks.caches.shown.take();
    let root = session.root.clone();
    let map = session.map.as_mut()?;
    let terrain = &mut map.authoring.terrain;
    let before = terrain.clone();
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
    if terrain.blocks == before.blocks
        && terrain.shape == before.shape
        && terrain.ramps == before.ramps
        && terrain.outlines == before.outlines
        && terrain.blocks_base == before.blocks_base
        && terrain.curves == before.curves
        && terrain.water_flow == before.water_flow
    {
        return None;
    }
    let mut commands = grid_commands(&root, Some(&before), terrain);
    commands.extend(json_commands(&root, Some(&before), terrain));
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
    session.blocks.selection.ramp = None;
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

/// Where a block operation works: the box of columns `from`–`to` (inclusive); with
/// `brush`, the blocks within `radius` of the stroke `path` (world cells); with `fill`,
/// those inside the loop `path` draws. Cells, Walls and Grass reach `radius` cells.
#[derive(Debug, Clone, PartialEq)]
pub struct Area {
    pub from: (i32, i32),
    pub to: (i32, i32),
    pub path: Vec<[f32; 2]>,
    pub brush: bool,
    pub fill: bool,
    pub radius: f32,
}

impl Area {
    /// The box `from`–`to`.
    pub fn boxed(from: (i32, i32), to: (i32, i32)) -> Self {
        Self {
            from,
            to,
            path: Vec::new(),
            brush: false,
            fill: false,
            radius: 1.0,
        }
    }

    /// Along the stroke `path` within `radius`.
    pub fn stroke(path: Vec<[f32; 2]>, radius: f32) -> Self {
        Self {
            path,
            brush: true,
            radius,
            ..Self::boxed((0, 0), (0, 0))
        }
    }
}

/// What a block tool does over its [`Area`], with what that tool reads.
#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    /// Each block a level up, or down.
    Raise { lower: bool },
    /// Each block to `level`, or to the level of the block the drag began on.
    Level { level: Option<u8> },
    /// Each block to `kind`.
    Paint { kind: BlockKind },
    /// An old ramp of blocks (D140) stamped centred on `point` (else the stroke's first
    /// point), or the one there taken away.
    Ramp {
        point: Option<[f32; 2]>,
        stamp: ramp::Stamp,
        remove: bool,
    },
    /// The corner of block `to` nearest `point` cut at 45°, or the cut taken away (a cut
    /// there already goes too).
    Cut {
        point: Option<[f32; 2]>,
        remove: bool,
    },
    /// Cells painted `kind`, levels kept, or back to ground.
    Cells { kind: BlockKind, clear: bool },
    /// The turning corners of plateaus cut at 45°, or uncut.
    Round { uncut: bool },
    /// An edge turned into a walkable hill (D128) on `mode`'s side, or the hills it
    /// touches levelled.
    Slope { mode: slope::SlopeMode, clear: bool },
    /// The tops sculpted with `sculpt` (D122).
    Shape { sculpt: sculpt::Sculpt },
    /// Ground's soil `layer` (0 the base, n the biome's layer n) painted by `brush`'s
    /// strength and falloff (D188), or every soil taken back towards the base.
    Ground {
        layer: u8,
        brush: sculpt::Sculpt,
        erase: bool,
    },
    /// The walls' texture `wall` (0 the biome's) painted cell by cell (D125), or cleared.
    Walls { wall: u8, clear: bool },
    /// The biome's grass `grass` painted cell by cell (D127), or cleared.
    Grass { grass: u8, clear: bool },
}

impl Action {
    pub fn tool(&self) -> BlockTool {
        match self {
            Action::Raise { .. } => BlockTool::Raise,
            Action::Level { .. } => BlockTool::Level,
            Action::Paint { .. } => BlockTool::Paint,
            Action::Ramp { .. } => BlockTool::Ramp,
            Action::Cut { .. } => BlockTool::Cut,
            Action::Cells { .. } => BlockTool::Cells,
            Action::Round { .. } => BlockTool::Round,
            Action::Slope { .. } => BlockTool::Slope,
            Action::Shape { .. } => BlockTool::Shape,
            Action::Ground { .. } => BlockTool::Ground,
            Action::Walls { .. } => BlockTool::Walls,
            Action::Grass { .. } => BlockTool::Grass,
        }
    }

    /// Whether it undoes what it does (Shift held): lowers, removes, clears or erases.
    pub fn reverse(&self) -> bool {
        match *self {
            Action::Raise { lower } => lower,
            Action::Ramp { remove, .. } | Action::Cut { remove, .. } => remove,
            Action::Cells { clear, .. }
            | Action::Slope { clear, .. }
            | Action::Walls { clear, .. }
            | Action::Grass { clear, .. } => clear,
            Action::Round { uncut } => uncut,
            Action::Ground { erase, .. } => erase,
            Action::Level { .. } | Action::Paint { .. } | Action::Shape { .. } => false,
        }
    }
}

/// One block edit: what a block tool does over an area.
#[derive(Debug, Clone, PartialEq)]
pub struct BlockOp {
    pub area: Area,
    pub action: Action,
}

impl BlockOp {
    pub fn tool(&self) -> BlockTool {
        self.action.tool()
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
    if op.area.fill && op.area.path.len() >= 3 && !op.tool().cellwise() {
        let (lo, hi) = op.area.path.iter().fold(
            (Vec2::splat(f32::MAX), Vec2::splat(f32::MIN)),
            |(lo, hi), p| (lo.min(Vec2::from_array(*p)), hi.max(Vec2::from_array(*p))),
        );
        let (x0, z0) = blocks.column_at(lo.x, lo.y);
        let (x1, z1) = blocks.column_at(hi.x, hi.y);
        return area((x0, z0), (x1, z1))
            .filter(|&(x, z)| blocks.get(x, z).is_some() && inside(centre(x, z), &op.area.path))
            .collect();
    }
    if !op.tool().strokes(op.area.brush) || op.area.path.is_empty() {
        return area(op.area.from, op.area.to).collect();
    }
    let reach = op.area.radius.max(0.0) + 0.5;
    let path = &op.area.path;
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
    let reach = op.area.radius.max(0.5);
    let (lo, hi) = op.area.path.iter().fold(
        (Vec2::splat(f32::MAX), Vec2::splat(f32::MIN)),
        |(lo, hi), p| (lo.min(Vec2::from_array(*p)), hi.max(Vec2::from_array(*p))),
    );
    if op.area.path.is_empty() {
        return Vec::new();
    }
    let pad = if op.area.fill { 0.0 } else { reach + 1.0 };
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
            let hit = if op.area.fill {
                inside(p, &op.area.path)
            } else {
                to_path(p, &op.area.path) <= reach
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
    let label = match &op.action {
        Action::Ground { .. } => return paint_ground(session, op),
        Action::Walls { .. } | Action::Grass { .. } => return paint_cells(session, op),
        Action::Raise { lower: true } => "Lower blocks",
        Action::Raise { lower: false } => "Raise blocks",
        Action::Level { .. } => "Level blocks",
        Action::Paint { .. } => "Paint blocks",
        Action::Ramp { remove: true, .. } => "Remove a ramp",
        Action::Ramp { remove: false, .. } => "Ramp",
        Action::Cut { .. } => "Cut a block",
        Action::Cells { clear: true, .. } => "Paint cells ground",
        Action::Cells { clear: false, .. } => "Paint cells",
        Action::Round { uncut: true } => "Uncut corners",
        Action::Round { uncut: false } => "Round corners",
        Action::Slope { clear: true, .. } => "Level a hill",
        Action::Slope { clear: false, .. } => "Slope",
        Action::Shape { sculpt } => match sculpt.brush {
            sculpt::Brush::Lower => "Lower ground",
            sculpt::Brush::Smooth => "Smooth ground",
            sculpt::Brush::Flatten => "Flatten ground",
            sculpt::Brush::Reset => "Level ground",
            sculpt::Brush::Roughen => "Roughen ground",
            sculpt::Brush::Raise => "Raise ground",
        },
    };
    let blocks = blocks_of(session)?;
    let start = blocks.at(op.area.from.0, op.area.from.1);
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
    let (grid, file, value, label) = match op.action {
        Action::Walls { clear: true, .. } => {
            (&mut terrain.walls, "walls", 0, "Walls back to the biome's")
        }
        Action::Walls { wall, clear: false } => (&mut terrain.walls, "walls", wall, "Paint walls"),
        Action::Grass { clear: true, .. } => {
            (&mut terrain.grass_cover, "grass-cover", 0, "Clear grass")
        }
        Action::Grass {
            grass,
            clear: false,
        } => (
            &mut terrain.grass_cover,
            "grass-cover",
            grass,
            "Paint grass",
        ),
        _ => return None,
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

/// The Ground brush (D188): paints the chosen layer's weight (the biome's layer index)
/// over the paint's samples within the stroke's radius (or inside its filled outline), by
/// the brush's strength and falloff; the other layers give way by as much. Erasing, or the
/// base layer, takes every layer back towards the base. Writes `terrain/paint.grid`.
pub(super) fn paint_ground(session: &mut Session, op: &BlockOp) -> Option<crate::tabs::Edit> {
    use canopy_content::map::paint::{PAINT_PER_CELL, Paint};
    let blocks = blocks_of(session)?;
    let size = session.map.as_ref().map_or(0, |m| m.size);
    let symmetry = session.blocks.symmetry;
    let mut ops = vec![op.clone()];
    if symmetry != Symmetry::None {
        ops.push(symmetry.op(op, size, blocks.side as i32));
    }
    let Action::Ground {
        layer,
        brush,
        erase,
    } = &op.action
    else {
        return None;
    };
    let (strength, falloff, noise) = (brush.strength.clamp(0.0, 1.0), brush.falloff, brush.noise);
    let reach = op.area.radius.max(0.25);
    let root = session.root.clone();
    let map = session.map.as_mut()?;
    let terrain = &mut map.authoring.terrain;
    let mut paint = terrain
        .weights
        .as_ref()
        .and_then(|g| Paint::decode(g, terrain.size).ok())
        .unwrap_or_else(|| Paint::empty(terrain.size, 0));
    let side = paint.side;
    let layer = usize::from(*layer);
    let erase = *erase || layer == 0;
    if !erase {
        paint.ensure(layer);
    }
    // The samples within reach of any stroke, each with the brush's strongest weight there.
    let per = PAINT_PER_CELL as f32;
    let halo = MAP_HALO as f32;
    let mut touched: std::collections::BTreeMap<usize, f32> = std::collections::BTreeMap::new();
    for o in &ops {
        if o.area.path.is_empty() {
            continue;
        }
        let (lo, hi) = o.area.path.iter().fold(
            (Vec2::splat(f32::MAX), Vec2::splat(f32::MIN)),
            |(lo, hi), p| (lo.min(Vec2::from_array(*p)), hi.max(Vec2::from_array(*p))),
        );
        let pad = if o.area.fill { 0.0 } else { reach };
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
                let w = if o.area.fill {
                    if inside(at, &o.area.path) { 1.0 } else { 0.0 }
                } else {
                    sculpt::weight(to_path(at, &o.area.path), reach, falloff)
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
    if let Action::Ramp { .. } = op.action {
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
    if let Action::Shape { sculpt: brush } = &op.action {
        {
            let mut paths: Vec<&[[f32; 2]]> = vec![&op.area.path];
            if let Some(twin) = twin {
                paths.push(&twin.area.path);
            }
            // Roughen's bumps differ stroke by stroke, the same while one is drawn.
            let mut brush = brush.clone();
            if let Some(p) = op.area.path.first() {
                brush.seed ^= (u64::from(p[0].to_bits()) << 32) | u64::from(p[1].to_bits());
            }
            sculpt::stroke(blocks, &paths, op.area.radius, &brush, symmetry);
        }
        return;
    }
    let first: std::collections::BTreeSet<(i32, i32)> = match twin {
        Some(_) if op.tool() == BlockTool::Raise => footprint(blocks, op).into_iter().collect(),
        _ => Default::default(),
    };
    change(blocks, op, start);
    let Some(twin) = twin else {
        return;
    };
    let start = blocks.at(twin.area.from.0, twin.area.from.1);
    if first.is_empty() {
        change(blocks, twin, start);
        return;
    }
    let reverse = twin.action.reverse();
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
    let columns = footprint(blocks, op);
    let set = |blocks: &mut Blocks, f: &dyn Fn(&mut Block)| {
        for &(x, z) in &columns {
            if let Some(mut b) = blocks.get(x, z) {
                f(&mut b);
                blocks.set(x, z, b);
            }
        }
    };
    match &op.action {
        Action::Raise { lower } => set(blocks, &|b| {
            b.level = if *lower {
                b.level.saturating_sub(1)
            } else {
                (b.level + 1).min(MAX_LEVEL)
            }
        }),
        Action::Level { level } => {
            let level = level.unwrap_or(start.level).min(MAX_LEVEL);
            set(blocks, &|b| b.level = level);
        }
        Action::Paint { kind } => set(blocks, &|b| b.kind = *kind),
        Action::Ramp { .. } => {
            ramp::stamp(blocks, op, Symmetry::None, 0);
        }
        Action::Cut { point, remove } => {
            let (x, z) = op.area.to;
            if let (Some(mut b), Some(p)) = (blocks.get(x, z), point) {
                let halo = MAP_HALO as f32;
                let u = p[0] + halo - x as f32;
                let v = p[1] + halo - z as f32;
                let corner = match (u > 0.5, v > 0.5) {
                    (false, false) => Cut::NorthWest,
                    (true, false) => Cut::NorthEast,
                    (true, true) => Cut::SouthEast,
                    (false, true) => Cut::SouthWest,
                };
                b.cut = if *remove || b.cut == corner {
                    Cut::None
                } else {
                    corner
                };
                blocks.set(x, z, b);
            }
        }
        Action::Cells { kind, clear } => {
            let kind = if *clear { BlockKind::Ground } else { *kind };
            for (x, z) in cell_footprint(blocks, op) {
                if let Some(mut b) = blocks.get(x, z) {
                    b.kind = kind;
                    blocks.set(x, z, b);
                }
            }
        }
        Action::Round { uncut } => round(blocks, &columns, *uncut),
        Action::Slope { .. } => {
            slope::stroke(blocks, op);
        }
        // Painted and sculpted elsewhere (`paint_ground`, `paint_cells`, `sculpt`).
        Action::Shape { .. }
        | Action::Ground { .. }
        | Action::Walls { .. }
        | Action::Grass { .. } => {}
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
        op.area.from,
        op.area.to,
        op.area.path.len(),
        op.area.path.last(),
        op.action.reverse()
    );
    if session
        .blocks
        .caches
        .preview
        .as_ref()
        .is_some_and(|p| p.key == key)
    {
        return;
    }
    let _span = tracing::info_span!("block_preview").entered();
    let symmetry = session.blocks.symmetry;
    let shown = session.blocks.caches.preview.take();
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
    let start = blocks.at(op.area.from.0, op.area.from.1);
    let twin = (symmetry != Symmetry::None).then(|| symmetry.op(op, size, blocks.side as i32));
    change_mirrored(&mut blocks, op, start, twin.as_ref(), symmetry);
    // The map shows the last preview: only what differs from it is applied again (the same
    // grids as applying the whole map to the terrain before the drag).
    match &shown {
        Some(shown) => blocks.apply_changed(shown, terrain),
        None => blocks.apply(terrain),
    }
    session.blocks.caches.preview = Some(Preview {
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
    let preview = session.blocks.caches.preview.take()?;
    let map = session.map.as_mut()?;
    let shown = std::mem::replace(&mut map.authoring.terrain, *preview.original);
    session.stale = true;
    Some((Box::new(shown), preview.applied))
}

/// Puts back the terrain a preview stood in for.
pub(super) fn restore(session: &mut Session) {
    if let Some(Preview { original, .. }) = session.blocks.caches.preview.take()
        && let Some(map) = session.map.as_mut()
    {
        map.authoring.terrain = *original;
        session.stale = true;
    }
}

/// The commands that bring the map package's grids from `before` to `after`: each that
/// changed as a patch over what changed (4-byte samples, the same size), else whole,
/// deleted where `after` has none. A new map has no `before`.
pub(crate) fn grid_commands(
    root: &str,
    before: Option<&canopy_content::map::TerrainData>,
    after: &canopy_content::map::TerrainData,
) -> Vec<Command> {
    use canopy_content::map::grid::Element;
    use canopy_content::map::package::terrain_grids;
    let old: Vec<_> = before
        .map(|b| terrain_grids(b).collect())
        .unwrap_or_default();
    let mut commands = Vec::new();
    for (k, file) in terrain_grids(after).enumerate() {
        let was = old.get(k).and_then(|o| o.grid.map(|g| (g, o.width)));
        let document = format!("{root}/{}", file.path);
        match (was, file.grid) {
            (None, None) => {}
            (Some(_), None) => commands.push(Command::Delete { document }),
            (Some((old, _)), Some(new)) if old == new => {}
            (Some((old, width)), Some(new))
                if width == file.width
                    && old.0.len() == new.0.len()
                    && matches!(file.element, Element::F32 | Element::Rgba8) =>
            {
                commands.extend(patch(root, &file.path, &old.0, &new.0, file.width));
            }
            (_, Some(new)) => commands.push(Command::Grid {
                document,
                element: Sample::of(file.element),
                width: file.width,
                height: file.height,
                bytes: new.0.clone(),
            }),
        }
    }
    commands
}

/// The commands that bring the map's terrain JSON documents (ramps, outlines, curves)
/// from `before` to `after`: each written whole where it changed, created where it is
/// new, deleted where it is empty now.
pub(crate) fn json_commands(
    root: &str,
    before: Option<&canopy_content::map::TerrainData>,
    after: &canopy_content::map::TerrainData,
) -> Vec<Command> {
    use canopy_content::map::package::{CURVES_FILE, OUTLINES_FILE, RAMPS_FILE};
    let json = |v: serde_json::Result<serde_json::Value>| v.unwrap_or_default();
    let documents = [
        (
            RAMPS_FILE,
            "ramps",
            after.ramps.is_empty(),
            before.is_none_or(|b| b.ramps.is_empty()),
            before.is_none_or(|b| b.ramps != after.ramps),
            json(serde_json::to_value(&after.ramps)),
        ),
        (
            OUTLINES_FILE,
            "outlines",
            after.outlines.is_empty(),
            before.is_none_or(|b| b.outlines.is_empty()),
            before.is_none_or(|b| b.outlines != after.outlines),
            json(serde_json::to_value(&after.outlines)),
        ),
        (
            CURVES_FILE,
            "",
            after.curves.is_empty(),
            before.is_none_or(|b| b.curves.is_empty()),
            before.is_none_or(|b| b.curves != after.curves),
            json(serde_json::to_value(&after.curves)),
        ),
    ];
    let mut commands = Vec::new();
    for (file, key, empty, had_none, changed, value) in documents {
        if !changed || (empty && had_none) {
            continue;
        }
        let document = format!("{root}/{file}");
        commands.push(match (empty, had_none, key) {
            (true, _, _) => Command::Delete { document },
            (false, true, "") => Command::Create { document, value },
            (false, true, key) => Command::Create {
                document,
                value: serde_json::json!({ key: value }),
            },
            (false, false, key) => Command::Set {
                document,
                pointer: if key.is_empty() {
                    String::new()
                } else {
                    format!("/{key}")
                },
                value,
                at: None,
            },
        });
    }
    commands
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

    fn op(action: Action, from: (i32, i32), to: (i32, i32)) -> BlockOp {
        BlockOp {
            area: Area::boxed(from, to),
            action,
        }
    }

    const RAISE: Action = Action::Raise { lower: false };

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
    fn the_curve_tools_commit_curves_and_flow() {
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
        apply(&mut session, &op(RAISE, (110, 110), (115, 115))).expect("a raise");
        let after = &session.map.as_ref().unwrap().authoring.terrain.curves;
        assert_eq!(&before, after);
    }

    /// A lake drawn by the Outline tool keeps its depth, and a ramp laid on a plateau's
    /// curve stands from the plateau down to the plain, each one step writing curves.json.
    #[test]
    fn a_lake_and_a_ramp_on_an_outline() {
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
    fn a_point_mirrored_edit_leaves_the_blocks_symmetric() {
        let mut blocks = Blocks::flat(256);
        let side = blocks.side as i32;
        let raise = op(RAISE, (40, 48), (59, 63));
        // A ramp down the plateau's east edge (blocks 56 to 63, rows 52 to 59).
        let ramp = op(
            Action::Ramp {
                point: Some([44.0, 40.0]),
                stamp: ramp::Stamp {
                    dir: 1,
                    width: 8,
                    length: 8,
                },
                remove: false,
            },
            (0, 0),
            (0, 0),
        );
        for edit in [raise, ramp] {
            let start = blocks.at(edit.area.from.0, edit.area.from.1);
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
    fn raising_across_the_mirror_line_lifts_every_column_once() {
        let mut blocks = Blocks::flat(256);
        let side = blocks.side as i32;
        let middle = side / 2;
        let raise = op(RAISE, (middle - 4, 10), (middle + 2, 12));
        let twin = Symmetry::MirrorX.op(&raise, 256, side);
        let start = blocks.at(raise.area.from.0, raise.area.from.1);
        let before = blocks.at(middle, 11).level;
        change_mirrored(&mut blocks, &raise, start, Some(&twin), Symmetry::MirrorX);
        for x in middle - 4..=middle + 3 {
            assert_eq!(blocks.at(x, 11).level, before + 1, "column {x}");
        }
    }

    #[test]
    fn round_cuts_the_turning_corners_of_a_plateau_only() {
        let mut blocks = Blocks::flat(256);
        for z in 20..26 {
            for x in 20..26 {
                blocks.set(x, z, Block::ground(2));
            }
        }
        let all = op(Action::Round { uncut: false }, (18, 18), (28, 28));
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
