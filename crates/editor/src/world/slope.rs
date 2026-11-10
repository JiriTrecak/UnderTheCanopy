//! The block editor's Slope tool (D128): a stroke (or a lasso) across an edge between two
//! levels turns the blocks along it into a slope region, a natural hill joining the levels
//! with no wall ([`canopy_content::map::slope`]). The mode picks which side gives way: the
//! lower ground rises into the region, the upper sinks, or they meet halfway. A stroke too
//! narrow for its climb is widened to the narrowest units can walk; a lasso that is too
//! narrow is refused. Removing (Shift, or the tool's Remove hill) levels every hill it
//! touches, whole, flat at the lower of the levels it joined.

use super::{BlockOp, footprint};
use canopy_content::map::MAP_HALO;
use canopy_content::map::blocks::{BLOCK, BlockKind, Blocks, Cut};
use canopy_content::map::slope::SLOPE_BLOCKS_PER_LEVEL;

/// Which side of the edge gives way.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SlopeMode {
    /// The lower ground rises into the region.
    #[default]
    Rise,
    /// The upper ground sinks into the region.
    Sink,
    /// Both give way, meeting halfway.
    Meet,
}

impl SlopeMode {
    pub const ALL: [SlopeMode; 3] = [SlopeMode::Rise, SlopeMode::Sink, SlopeMode::Meet];

    pub fn name(self) -> &'static str {
        match self {
            SlopeMode::Rise => "Lower rises",
            SlopeMode::Sink => "Upper sinks",
            SlopeMode::Meet => "Meet halfway",
        }
    }

    pub fn named(name: &str) -> Option<Self> {
        match name {
            "rise" | "lower" => Some(SlopeMode::Rise),
            "sink" | "upper" => Some(SlopeMode::Sink),
            "meet" | "halfway" => Some(SlopeMode::Meet),
            _ => None,
        }
    }

    /// Whether a column at `level` gives way for an edge from `low` to `high`.
    fn takes(self, level: u8, low: u8, high: u8) -> bool {
        match self {
            SlopeMode::Rise => level < high,
            SlopeMode::Sink => level > low,
            SlopeMode::Meet => true,
        }
    }

    /// The narrowest brush radius (blocks each side of the stroke) for a climb of `rise`
    /// levels: the region on one side needs every block of the width, halfway half.
    fn radius_for(self, rise: u8) -> f32 {
        let across = SLOPE_BLOCKS_PER_LEVEL * u32::from(rise);
        let side = match self {
            SlopeMode::Meet => across.div_ceil(2),
            _ => across,
        };
        side.saturating_sub(1) as f32
    }
}

/// What a stroke did, or why it did not.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Outcome {
    /// Columns that became slope (or ground again).
    pub changed: usize,
    /// The radius the stroke used, when it was widened.
    pub widened: Option<f32>,
    /// What the tool tells the author: why it widened or refused.
    pub note: Option<String>,
}

/// Whether a column is ground a slope may take.
fn dry(kind: BlockKind) -> bool {
    matches!(kind, BlockKind::Ground | BlockKind::Slope)
}

/// The lowest and highest dry ground the columns hold (with `round`, and the columns
/// round them: a lasso drawn on one side of the edge).
fn levels(blocks: &Blocks, columns: &[(i32, i32)], round: bool) -> Option<(u8, u8)> {
    let reach = i32::from(round);
    columns
        .iter()
        .flat_map(|&(x, z)| {
            (-reach..=reach).flat_map(move |dz| (-reach..=reach).map(move |dx| (x + dx, z + dz)))
        })
        .filter_map(|(x, z)| blocks.get(x, z))
        .filter(|b| dry(b.kind))
        .fold(None, |acc, b| match acc {
            None => Some((b.level, b.level)),
            Some((lo, hi)) => Some((lo.min(b.level), hi.max(b.level))),
        })
}

/// The hills a removing stroke would level: every column of each slope region its
/// footprint touches, in the order the regions are found (empty when it touches none).
pub fn hills_under(blocks: &Blocks, op: &BlockOp) -> Vec<(i32, i32)> {
    let mut seen = std::collections::BTreeSet::new();
    let mut out = Vec::new();
    for (x, z) in footprint(blocks, op) {
        if seen.contains(&(x, z)) {
            continue;
        }
        for c in blocks.slope_region(x, z) {
            if seen.insert(c) {
                out.push(c);
            }
        }
    }
    out
}

/// Shows the hills a removing stroke would level, whole: their cells tinted on the hill's
/// surface (`ground` gives its height at a world point) and their outline.
pub fn highlight(
    painter: &egui::Painter,
    to_screen: &dyn Fn(glam::Vec3) -> Option<egui::Pos2>,
    ground: &dyn Fn(f32, f32) -> f32,
    blocks: &Blocks,
    op: &BlockOp,
) {
    use egui::{Color32, Shape, Stroke};
    use glam::Vec3;
    let hills = hills_under(blocks, op);
    let (b, halo) = (BLOCK as i32, MAP_HALO as f32);
    let fill = Color32::from_rgba_unmultiplied(240, 110, 80, 70);
    let line = Color32::from_rgb(255, 150, 110);
    let at = |cx: i32, cz: i32| {
        let (x, z) = (cx as f32 - halo, cz as f32 - halo);
        Vec3::new(x, ground(x, z) + 0.12, z)
    };
    let set: std::collections::BTreeSet<(i32, i32)> = hills.iter().copied().collect();
    for &(x, z) in &hills {
        let (cx0, cz0) = (x * b, z * b);
        // Each cell, on the hill.
        for dz in 0..b {
            for dx in 0..b {
                let (cx, cz) = (cx0 + dx, cz0 + dz);
                let quad: Vec<_> = [(cx, cz), (cx + 1, cz), (cx + 1, cz + 1), (cx, cz + 1)]
                    .iter()
                    .filter_map(|&(a, c)| to_screen(at(a, c)))
                    .collect();
                if quad.len() == 4 {
                    painter.add(Shape::convex_polygon(quad, fill, Stroke::NONE));
                }
            }
        }
        // Its sides where the hill ends.
        for ((nx, nz), from, to) in [
            ((x, z - 1), (cx0, cz0), (cx0 + b, cz0)),
            ((x + 1, z), (cx0 + b, cz0), (cx0 + b, cz0 + b)),
            ((x, z + 1), (cx0, cz0 + b), (cx0 + b, cz0 + b)),
            ((x - 1, z), (cx0, cz0), (cx0, cz0 + b)),
        ] {
            if set.contains(&(nx, nz)) {
                continue;
            }
            let points: Vec<_> = (0..=b)
                .filter_map(|k| {
                    let cx = from.0 + (to.0 - from.0) * k / b;
                    let cz = from.1 + (to.1 - from.1) * k / b;
                    to_screen(at(cx, cz))
                })
                .collect();
            if points.len() > 1 {
                painter.add(Shape::line(points, Stroke::new(2.0, line)));
            }
        }
    }
}

/// Does `op` (a Slope stroke, its mode in `op.slope`) to `blocks`. Removing (`reverse`)
/// levels every hill the stroke touches, whole: flat at the lower of the levels it
/// joined, its sculpted shape cleared.
pub fn stroke(blocks: &mut Blocks, op: &BlockOp) -> Outcome {
    if op.reverse {
        let mut changed = 0;
        let mut floors = std::collections::BTreeSet::new();
        for (x, z) in footprint(blocks, op) {
            if let Some((columns, floor)) = blocks.level_slope(x, z) {
                changed += columns.len();
                floors.insert(floor);
            }
        }
        let note = match floors.len() {
            0 => "Point at a hill to level it".to_string(),
            1 => format!(
                "Levels the hill flat at level {}",
                floors.first().copied().unwrap_or(1)
            ),
            _ => "Levels the hills flat, each at its lower level".to_string(),
        };
        return Outcome {
            changed,
            note: Some(note),
            ..Outcome::default()
        };
    }
    let mode = op.slope;
    let mut op = op.clone();
    let mut widened = None;
    // Wide enough for the climb the stroke crosses (wider can find a higher level: again).
    let mut levels_found = None;
    for _ in 0..3 {
        let Some((low, high)) = levels(blocks, &footprint(blocks, &op), op.fill) else {
            break;
        };
        levels_found = Some((low, high));
        if high <= low || op.fill {
            break;
        }
        let need = mode.radius_for(high - low);
        if op.radius >= need {
            break;
        }
        op.radius = need;
        widened = Some(need);
    }
    let Some((low, high)) = levels_found.filter(|(low, high)| high > low) else {
        return Outcome {
            note: Some("Draw across an edge between two levels".into()),
            ..Outcome::default()
        };
    };
    let before = blocks.clone();
    let mut changed = Vec::new();
    for (x, z) in footprint(blocks, &op) {
        let Some(mut b) = blocks.get(x, z) else {
            continue;
        };
        if !dry(b.kind) || b.kind == BlockKind::Slope || !mode.takes(b.level, low, high) {
            continue;
        }
        b.kind = BlockKind::Slope;
        b.cut = Cut::None;
        blocks.set(x, z, b);
        changed.push((x, z));
    }
    // Refused where units could not climb what it made (a lasso drawn too narrow).
    if let Some(slopes) = blocks.slopes() {
        let side = blocks.side as i32;
        let steep = slopes.regions.iter().any(|r| {
            !r.climbable()
                && changed.iter().any(|&(x, z)| {
                    // The region holding a changed column: its first column is reached
                    // from it, so compare by flood from the region's first.
                    region_holds(blocks, r.first, (x, z), side)
                })
        });
        if steep {
            *blocks = before;
            return Outcome {
                note: Some(format!(
                    "Too steep to climb: a slope needs {SLOPE_BLOCKS_PER_LEVEL} blocks across per level"
                )),
                ..Outcome::default()
            };
        }
    }
    Outcome {
        changed: changed.len(),
        widened,
        note: widened.map(|r| {
            format!(
                "Widened to {} blocks: units climb a level over {SLOPE_BLOCKS_PER_LEVEL} blocks at most",
                r as u32 + 1
            )
        }),
    }
}

/// Whether the slope region of column `first` holds column `at`.
fn region_holds(blocks: &Blocks, first: (i32, i32), at: (i32, i32), side: i32) -> bool {
    let slope = |x: i32, z: i32| blocks.get(x, z).is_some_and(|b| b.kind == BlockKind::Slope);
    if !slope(at.0, at.1) {
        return false;
    }
    let mut seen = vec![false; (side * side) as usize];
    let mut queue = vec![first];
    seen[(first.1 * side + first.0) as usize] = true;
    while let Some((x, z)) = queue.pop() {
        if (x, z) == at {
            return true;
        }
        for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            let (nx, nz) = (x + dx, z + dz);
            if nx >= 0 && nz >= 0 && nx < side && nz < side {
                let i = (nz * side + nx) as usize;
                if !seen[i] && slope(nx, nz) {
                    seen[i] = true;
                    queue.push((nx, nz));
                }
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::BlockTool;
    use canopy_content::map::MAP_HALO;
    use canopy_content::map::blocks::{BLOCK, Block};

    /// A plateau (level 2) on rows above `edge`, the bank (level 1) below.
    fn edge(edge: i32) -> Blocks {
        let mut blocks = Blocks::flat(256);
        for z in 0..edge {
            for x in 0..blocks.side as i32 {
                blocks.set(x, z, Block::ground(2));
            }
        }
        blocks
    }

    /// A stroke along the edge's line from world x `a` to `b`.
    fn along(edge: i32, a: f32, b: f32, radius: f32, mode: SlopeMode) -> BlockOp {
        let z = (edge * BLOCK as i32) as f32 - MAP_HALO as f32;
        BlockOp {
            path: vec![[a, z], [b, z]],
            brush: true,
            radius,
            slope: mode,
            ..BlockOp::new(BlockTool::Slope, (0, 0), (0, 0))
        }
    }

    fn kinds(blocks: &Blocks, x: i32) -> Vec<(BlockKind, u8)> {
        (26..36)
            .map(|z| {
                let b = blocks.at(x, z);
                (b.kind, b.level)
            })
            .collect()
    }

    #[test]
    fn the_modes_take_their_side_and_a_narrow_stroke_widens() {
        let base = edge(30);
        // Rise: two bank rows (a level over two blocks), from a radius of 0.
        let mut rise = base.clone();
        let out = stroke(&mut rise, &along(30, 60.0, 120.0, 0.0, SlopeMode::Rise));
        assert_eq!(out.widened, Some(1.0));
        assert!(out.note.is_some());
        let column = kinds(&rise, 25);
        assert_eq!(column[3], (BlockKind::Ground, 2), "the plateau stays");
        assert_eq!(column[4], (BlockKind::Slope, 1));
        assert_eq!(column[5], (BlockKind::Slope, 1));
        assert_eq!(column[6], (BlockKind::Ground, 1));
        // Sink: the plateau's rows instead.
        let mut sink = base.clone();
        stroke(&mut sink, &along(30, 60.0, 120.0, 1.0, SlopeMode::Sink));
        let column = kinds(&sink, 25);
        assert_eq!(column[2], (BlockKind::Slope, 2));
        assert_eq!(column[3], (BlockKind::Slope, 2));
        assert_eq!(column[4], (BlockKind::Ground, 1));
        // Meet: one row each side is wide enough.
        let mut meet = base.clone();
        let out = stroke(&mut meet, &along(30, 60.0, 120.0, 0.0, SlopeMode::Meet));
        assert_eq!(out.widened, None);
        let column = kinds(&meet, 25);
        assert_eq!(column[3], (BlockKind::Slope, 2));
        assert_eq!(column[4], (BlockKind::Slope, 1));
        assert!(canopy_content::map::slope::check(&meet).is_empty());
        // Shift: back to ground, levels kept.
        let mut back = rise.clone();
        let out = stroke(
            &mut back,
            &BlockOp {
                reverse: true,
                ..along(30, 0.0, 400.0, 3.0, SlopeMode::Rise)
            },
        );
        assert!(out.changed > 0);
        assert_eq!(back, base);
    }

    #[test]
    fn removing_levels_the_whole_hill_flat_at_its_lower_level() {
        let base = edge(30);
        // A hill where both sides gave way, sculpted on top.
        let mut hill = base.clone();
        stroke(&mut hill, &along(30, 60.0, 120.0, 1.0, SlopeMode::Meet));
        let n = hill.corners();
        let mut shape = vec![0i16; n * n];
        shape[31 * n + 25] = 120;
        hill.shape = Some(shape);
        // One click on one column of its upper side.
        let at = |x: i32, z: i32| {
            let b = BLOCK as f32;
            let h = MAP_HALO as f32;
            [(x as f32 + 0.5) * b - h, (z as f32 + 0.5) * b - h]
        };
        let click = BlockOp {
            reverse: true,
            path: vec![at(25, 29)],
            brush: true,
            radius: 0.0,
            ..BlockOp::new(BlockTool::Slope, (0, 0), (0, 0))
        };
        assert!(hills_under(&hill, &click).len() > 8, "the whole hill shows");
        let out = stroke(&mut hill, &click);
        assert!(out.changed > 8, "the whole region, not one column");
        assert!(out.note.is_some_and(|n| n.contains("level 1")));
        assert!(!hill.has_slope());
        let column = kinds(&hill, 25);
        assert_eq!(
            column[3],
            (BlockKind::Ground, 1),
            "the sunk side is at the bank"
        );
        assert_eq!(column[4], (BlockKind::Ground, 1));
        assert_eq!(hill.corner(25, 31), 0, "its shape is cleared");
        // Beside the hill the plateau keeps its level.
        assert_eq!(hill.at(5, 29), base.at(5, 29));
        // A click off any hill does nothing.
        let mut flat = base.clone();
        let out = stroke(&mut flat, &click);
        assert_eq!(out.changed, 0);
        assert_eq!(flat, base);
    }

    #[test]
    fn a_lasso_too_narrow_for_its_climb_is_refused() {
        let mut blocks = edge(30);
        let z = (30 * BLOCK as i32) as f32 - MAP_HALO as f32;
        // One bank row under the edge.
        let op = BlockOp {
            path: vec![
                [60.0, z + 0.5],
                [120.0, z + 0.5],
                [120.0, z + 3.5],
                [60.0, z + 3.5],
            ],
            brush: true,
            fill: true,
            slope: SlopeMode::Rise,
            ..BlockOp::new(BlockTool::Slope, (0, 0), (0, 0))
        };
        let before = blocks.clone();
        let out = stroke(&mut blocks, &op);
        assert_eq!(blocks, before);
        assert!(out.note.is_some_and(|n| n.contains("steep")));
    }
}
