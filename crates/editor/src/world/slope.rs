//! Old hills (D128): a stroke (or a lasso) across an edge between two levels turns the
//! blocks along it into a slope region, a natural hill joining the levels with no wall
//! ([`canopy_content::map::slope`]). The mode picks which side gives way: the lower ground
//! rises into the region, the upper sinks, or they meet halfway. A stroke too narrow for
//! its climb is widened to the narrowest units can walk; a lasso that is too narrow is
//! refused. Only MCP's `map_blocks` `slope` makes them now (the authoring scripts); the
//! editor's hills are ramps with natural edges (D160), and its Slope tool only clears old
//! hills: a click levels every hill it touches, whole, flat at the lower of the levels it
//! joined (D157).

use super::{BlockOp, footprint};
use canopy_content::map::MAP_HALO;
use canopy_content::map::blocks::{BlockKind, Blocks, Cut};
use canopy_content::map::slope::SLOPE_CELLS_PER_LEVEL;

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

    /// The narrowest brush radius (metres each side of the stroke) for a climb of `rise`
    /// levels: the region on one side needs every cell of the width, halfway half.
    fn radius_for(self, rise: u8) -> f32 {
        let across = SLOPE_CELLS_PER_LEVEL * u32::from(rise);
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
    /// Blocks that became slope (or ground again).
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
    let halo = MAP_HALO as f32;
    let fill = Color32::from_rgba_unmultiplied(240, 110, 80, 70);
    let line = Color32::from_rgb(255, 150, 110);
    let at = |cx: i32, cz: i32| {
        let (x, z) = (cx as f32 - halo, cz as f32 - halo);
        Vec3::new(x, ground(x, z) + 0.12, z)
    };
    let set: std::collections::BTreeSet<(i32, i32)> = hills.iter().copied().collect();
    for &(x, z) in &hills {
        // Each block, on the hill.
        let quad: Vec<_> = [(x, z), (x + 1, z), (x + 1, z + 1), (x, z + 1)]
            .iter()
            .filter_map(|&(a, c)| to_screen(at(a, c)))
            .collect();
        if quad.len() == 4 {
            painter.add(Shape::convex_polygon(quad, fill, Stroke::NONE));
        }
        // Its sides where the hill ends.
        for ((nx, nz), from, to) in [
            ((x, z - 1), (x, z), (x + 1, z)),
            ((x + 1, z), (x + 1, z), (x + 1, z + 1)),
            ((x, z + 1), (x, z + 1), (x + 1, z + 1)),
            ((x - 1, z), (x, z), (x, z + 1)),
        ] {
            if set.contains(&(nx, nz)) {
                continue;
            }
            if let (Some(p), Some(q)) = (to_screen(at(from.0, from.1)), to_screen(at(to.0, to.1))) {
                painter.add(Shape::line_segment([p, q], Stroke::new(2.0, line)));
            }
        }
    }
}

/// Does `op` (a Slope stroke) to `blocks`. Clearing levels every hill the stroke
/// touches, whole: flat at the lower of the levels it joined, its sculpted shape cleared.
pub fn stroke(blocks: &mut Blocks, op: &BlockOp) -> Outcome {
    let super::Action::Slope { mode, clear } = op.action else {
        return Outcome::default();
    };
    if clear {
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
    let mut op = op.clone();
    let mut widened = None;
    // Wide enough for the climb the stroke crosses (wider can find a higher level: again).
    let mut levels_found = None;
    for _ in 0..3 {
        let Some((low, high)) = levels(blocks, &footprint(blocks, &op), op.area.fill) else {
            break;
        };
        levels_found = Some((low, high));
        if high <= low || op.area.fill {
            break;
        }
        let need = mode.radius_for(high - low);
        if op.area.radius >= need {
            break;
        }
        op.area.radius = need;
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
                    "Too steep to climb: a slope needs {SLOPE_CELLS_PER_LEVEL} cells across per level"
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
                "Widened to {} cells: units climb a level over {SLOPE_CELLS_PER_LEVEL} cells at most",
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
    use crate::world::{Action, Area};
    use canopy_content::map::MAP_HALO;
    use canopy_content::map::blocks::Block;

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
        let z = edge as f32 - MAP_HALO as f32;
        BlockOp {
            area: Area::stroke(vec![[a, z], [b, z]], radius),
            action: Action::Slope { mode, clear: false },
        }
    }

    /// The kind and level of block (`x`, `z`).
    fn at(blocks: &Blocks, x: i32, z: i32) -> (BlockKind, u8) {
        let b = blocks.at(x, z);
        (b.kind, b.level)
    }

    #[test]
    fn the_modes_take_their_side_and_a_narrow_stroke_widens() {
        let base = edge(120);
        // Rise: eight bank rows (a level over eight cells), from a radius of 0.
        let mut rise = base.clone();
        let out = stroke(&mut rise, &along(120, 60.0, 120.0, 0.0, SlopeMode::Rise));
        assert_eq!(out.widened, Some(7.0));
        assert!(out.note.is_some());
        assert_eq!(
            at(&rise, 100, 119),
            (BlockKind::Ground, 2),
            "the plateau stays"
        );
        assert_eq!(at(&rise, 100, 120), (BlockKind::Slope, 1));
        assert_eq!(at(&rise, 100, 127), (BlockKind::Slope, 1));
        assert_eq!(at(&rise, 100, 128), (BlockKind::Ground, 1));
        // Sink: the plateau's rows instead.
        let mut sink = base.clone();
        stroke(&mut sink, &along(120, 60.0, 120.0, 7.0, SlopeMode::Sink));
        assert_eq!(at(&sink, 100, 112), (BlockKind::Slope, 2));
        assert_eq!(at(&sink, 100, 119), (BlockKind::Slope, 2));
        assert_eq!(at(&sink, 100, 120), (BlockKind::Ground, 1));
        // Meet: four rows each side are wide enough.
        let mut meet = base.clone();
        let out = stroke(&mut meet, &along(120, 60.0, 120.0, 3.0, SlopeMode::Meet));
        assert_eq!(out.widened, None);
        assert_eq!(at(&meet, 100, 116), (BlockKind::Slope, 2));
        assert_eq!(at(&meet, 100, 123), (BlockKind::Slope, 1));
        assert!(canopy_content::map::slope::check(&meet).is_empty());
        // Shift: back to ground, levels kept.
        let mut back = rise.clone();
        let out = stroke(
            &mut back,
            &BlockOp {
                action: Action::Slope {
                    mode: SlopeMode::Rise,
                    clear: true,
                },
                ..along(120, 0.0, 400.0, 12.0, SlopeMode::Rise)
            },
        );
        assert!(out.changed > 0);
        assert_eq!(back, base);
    }

    #[test]
    fn removing_levels_the_whole_hill_flat_at_its_lower_level() {
        let base = edge(120);
        // A hill where both sides gave way, sculpted on top.
        let mut hill = base.clone();
        stroke(&mut hill, &along(120, 60.0, 120.0, 3.0, SlopeMode::Meet));
        let n = hill.corners();
        let mut shape = vec![0i16; n * n];
        shape[124 * n + 100] = 120;
        hill.shape = Some(shape);
        // One click on one block of its upper side.
        let h = MAP_HALO as f32;
        let click = BlockOp {
            area: Area::stroke(vec![[101.5 - h, 117.5 - h]], 0.0),
            action: Action::Slope {
                mode: SlopeMode::default(),
                clear: true,
            },
        };
        assert!(hills_under(&hill, &click).len() > 8, "the whole hill shows");
        let out = stroke(&mut hill, &click);
        assert!(out.changed > 8, "the whole region, not one block");
        assert!(out.note.is_some_and(|n| n.contains("level 1")));
        assert!(!hill.has_slope());
        assert_eq!(
            at(&hill, 100, 117),
            (BlockKind::Ground, 1),
            "the sunk side is at the bank"
        );
        assert_eq!(at(&hill, 100, 121), (BlockKind::Ground, 1));
        assert_eq!(hill.corner(100, 124), 0, "its shape is cleared");
        // Beside the hill the plateau keeps its level.
        assert_eq!(hill.at(20, 117), base.at(20, 117));
        // A click off any hill does nothing.
        let mut flat = base.clone();
        let out = stroke(&mut flat, &click);
        assert_eq!(out.changed, 0);
        assert_eq!(flat, base);
    }

    #[test]
    fn a_lasso_too_narrow_for_its_climb_is_refused() {
        let mut blocks = edge(120);
        let z = 120.0 - MAP_HALO as f32;
        // Three bank rows under the edge.
        let op = BlockOp {
            area: Area {
                fill: true,
                ..Area::stroke(
                    vec![
                        [60.0, z + 0.2],
                        [120.0, z + 0.2],
                        [120.0, z + 2.8],
                        [60.0, z + 2.8],
                    ],
                    1.0,
                )
            },
            action: Action::Slope {
                mode: SlopeMode::Rise,
                clear: false,
            },
        };
        let before = blocks.clone();
        let out = stroke(&mut blocks, &op);
        assert_eq!(blocks, before);
        assert!(out.note.is_some_and(|n| n.contains("steep")));
    }
}
