//! Ramps of blocks (D140): a stamp of ramp blocks. It falls one of eight ways (the axes
//! and the diagonals) and is a chosen number of cells wide and long; it fits where the
//! ground beyond its top is one level higher than the ground beyond its foot, and placed
//! there it joins the two levels. MCP's `map_blocks` `ramp` lays them (the authoring
//! scripts); the editor's Ramp tool lays ramp objects (D160, `ramps`) and takes these
//! away with Shift.
//!
//! A footprint is a rectangle in the lattice of its fall: `a` runs down the fall, `b`
//! across it. Along an axis that is plain blocks. Along a diagonal the blocks form a
//! staircase whose teeth are cut (`teeth`), so its ends and sides run straight at 45°;
//! a diagonal's size counts the blocks along its edges, each a cell's diagonal, and its
//! corners fall where no block stands, so no tooth is left over.

use super::{BlockOp, Symmetry};
use canopy_content::map::MAP_HALO;
use canopy_content::map::blocks::{BlockKind, Blocks, Cut, RAMP_DIRECTIONS, RampPlane};

/// The narrowest and shortest stamp, in cells: a ramp falls its level over four at least.
pub const LEAST: u8 = 4;
/// The widest and longest stamp, in cells.
pub const MOST: u8 = 64;

/// The eight directions as the picker shows them, clockwise from north: the direction byte
/// (`RAMP_DIRECTIONS` plus one), its short name and the way it falls.
pub const COMPASS: [(u8, &str, &str); 8] = [
    (7, "n", "north"),
    (8, "ne", "north-east"),
    (1, "e", "east"),
    (2, "se", "south-east"),
    (3, "s", "south"),
    (4, "sw", "south-west"),
    (5, "w", "west"),
    (6, "nw", "north-west"),
];

/// The direction byte named `name` (`e`, `east`, `south-east`, `southeast`, `se`).
pub fn direction(name: &str) -> Option<u8> {
    let name = name.to_ascii_lowercase().replace([' ', '_'], "-");
    COMPASS
        .iter()
        .find(|(_, short, long)| name == *short || name == *long || name == long.replace('-', ""))
        .map(|(dir, ..)| *dir)
}

/// The way direction byte `dir` falls, by name.
pub fn falls(dir: u8) -> &'static str {
    COMPASS
        .iter()
        .find(|(d, ..)| *d == dir)
        .map_or("its own way", |(_, _, long)| long)
}

/// What the Ramp tool stamps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stamp {
    /// Which way it falls (1–8, `RAMP_DIRECTIONS` plus one).
    pub dir: u8,
    /// Cells across the fall, and along it.
    pub width: u8,
    pub length: u8,
}

impl Default for Stamp {
    fn default() -> Self {
        Self {
            dir: 1,
            width: 16,
            length: 12,
        }
    }
}

/// A stamp at a spot: its columns, `a` from `a.0` to `a.1` down its fall and `b` from
/// `b.0` to `b.1` across it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Footprint {
    pub dir: u8,
    a: (i32, i32),
    b: (i32, i32),
}

/// Why a stamp does not fit where it is.
pub type Refusal = &'static str;

fn vector(dir: u8) -> (i32, i32) {
    RAMP_DIRECTIONS[(dir.clamp(1, 8) - 1) as usize]
}

fn diagonal(dir: u8) -> bool {
    let (dx, dz) = vector(dir);
    dx != 0 && dz != 0
}

/// Where a column's middle lies in `a` and `b`, from its own (`a`, `b`): half a column on.
fn middle(dir: u8) -> (f32, f32) {
    let (dx, dz) = vector(dir);
    (0.5 * (dx + dz) as f32, 0.5 * (dx - dz) as f32)
}

impl Footprint {
    /// `stamp` centred on world point `at` (cells).
    pub fn at(stamp: Stamp, at: [f32; 2]) -> Self {
        let dir = stamp.dir.clamp(1, 8);
        let (dx, dz) = vector(dir);
        let halo = MAP_HALO as f32;
        let (x, z) = (at[0] + halo, at[1] + halo);
        let (along, across) = (
            x * dx as f32 + z * dz as f32,
            -x * dz as f32 + z * dx as f32,
        );
        let (oa, ob) = middle(dir);
        let (width, length) = (
            i32::from(stamp.width.clamp(LEAST, MOST)),
            i32::from(stamp.length.clamp(LEAST, MOST)),
        );
        if !diagonal(dir) {
            let a0 = (along - oa - (length - 1) as f32 / 2.0).round() as i32;
            let b0 = (across - ob - (width - 1) as f32 / 2.0).round() as i32;
            return Self {
                dir,
                a: (a0, a0 + length - 1),
                b: (b0, b0 + width - 1),
            };
        }
        // Along a diagonal each block is two steps of the lattice, and the rectangle's
        // corners must fall where no column stands (`a0 + b0` odd).
        let (fa, fb) = (along - oa - length as f32, across - ob - width as f32);
        let (mut a0, mut b0) = (fa.round() as i32, fb.round() as i32);
        if (a0 + b0).rem_euclid(2) == 0 {
            if (fa - a0 as f32).abs() >= (fb - b0 as f32).abs() {
                a0 += if fa > a0 as f32 { 1 } else { -1 };
            } else {
                b0 += if fb > b0 as f32 { 1 } else { -1 };
            }
        }
        Self {
            dir,
            a: (a0, a0 + 2 * length),
            b: (b0, b0 + 2 * width),
        }
    }

    /// The column at (`a`, `b`), if one stands there.
    fn column(&self, a: i32, b: i32) -> Option<(i32, i32)> {
        let (dx, dz) = vector(self.dir);
        let (x, z) = (a * dx - b * dz, a * dz + b * dx);
        if !diagonal(self.dir) {
            return Some((x, z));
        }
        (x.rem_euclid(2) == 0).then_some((x / 2, z / 2))
    }

    /// The columns at `a` across the stamp's width.
    fn row(&self, a: i32) -> Vec<(i32, i32)> {
        (self.b.0..=self.b.1)
            .filter_map(|b| self.column(a, b))
            .collect()
    }

    /// Every column of the stamp, its top row first.
    pub fn columns(&self) -> Vec<(i32, i32)> {
        (self.a.0..=self.a.1).flat_map(|a| self.row(a)).collect()
    }

    /// The columns beyond its top, and beyond its foot: the ground it joins.
    pub fn ends(&self) -> [Vec<(i32, i32)>; 2] {
        [self.row(self.a.0 - 1), self.row(self.a.1 + 1)]
    }

    /// The middles of its top and foot edges, in world cells.
    pub fn edges(&self) -> ([f32; 2], [f32; 2]) {
        let (dx, dz) = vector(self.dir);
        let (oa, ob) = middle(self.dir);
        let reach = if diagonal(self.dir) { 0.0 } else { 0.5 };
        let mid = (self.b.0 + self.b.1) as f32 / 2.0 + ob;
        let scale = if diagonal(self.dir) { 0.5 } else { 1.0 };
        let world = |a: f32| {
            let (x, z) = (
                (a * dx as f32 - mid * dz as f32) * scale,
                (a * dz as f32 + mid * dx as f32) * scale,
            );
            let halo = MAP_HALO as f32;
            [x - halo, z - halo]
        };
        (
            world(self.a.0 as f32 + oa - reach),
            world(self.a.1 as f32 + oa + reach),
        )
    }

    /// The stamp in the mirror: its columns mirrored, falling the mirrored way.
    pub fn mirrored(&self, symmetry: Symmetry, side: i32) -> Self {
        let (dx, dz) = vector(self.dir);
        let (mx, mz) = match symmetry {
            Symmetry::None => (dx, dz),
            Symmetry::Point => (-dx, -dz),
            Symmetry::MirrorX => (-dx, dz),
            Symmetry::MirrorZ => (dx, -dz),
        };
        let dir = RAMP_DIRECTIONS
            .iter()
            .position(|&d| d == (mx, mz))
            .map_or(self.dir, |i| i as u8 + 1);
        let mut out = Self {
            dir,
            a: (i32::MAX, i32::MIN),
            b: (i32::MAX, i32::MIN),
        };
        // Each mirrored column's (a, b) in the mirrored fall's lattice; the rectangle is
        // their extent (a diagonal's rows alternate, so both ends of `b` have columns).
        for (x, z) in self.columns() {
            let (x, z) = symmetry.column((x, z), side);
            let (a, b) = (x * mx + z * mz, -x * mz + z * mx);
            out.a = (out.a.0.min(a), out.a.1.max(a));
            out.b = (out.b.0.min(b), out.b.1.max(b));
        }
        out
    }
}

/// Whether a ramp may join ground of this kind.
fn open(kind: BlockKind) -> bool {
    matches!(
        kind,
        BlockKind::Ground | BlockKind::Ice | BlockKind::Shallow
    )
}

/// Whether `stamp` fits on `blocks`, and the level of its top when it does: the ground
/// beyond its top all at one level, the ground beyond its foot one level lower, both open,
/// and the stamp on the map.
pub fn check(blocks: &Blocks, stamp: &Footprint) -> Result<u8, Refusal> {
    let side = blocks.side as i32;
    let halo = MAP_HALO as i32;
    let inside = halo..side - halo;
    let on_map = |&(x, z): &(i32, i32)| inside.contains(&x) && inside.contains(&z);
    if !stamp.columns().iter().all(on_map) {
        return Err("Off the map");
    }
    let (dx, dz) = vector(stamp.dir);
    // The part of a column facing the ramp (its cut triangle when that faces it).
    let facing = |&(x, z): &(i32, i32), towards: f32| {
        blocks.sample(
            x,
            z,
            0.5 + 0.3 * towards * dx as f32,
            0.5 + 0.3 * towards * dz as f32,
        )
    };
    let [top, foot] = stamp.ends();
    let above: Vec<_> = top.iter().map(|c| facing(c, 1.0)).collect();
    let below: Vec<_> = foot.iter().map(|c| facing(c, -1.0)).collect();
    if !above.iter().all(|b| open(b.kind)) {
        return Err("Needs open ground above its top");
    }
    let level = above.first().map_or(0, |b| b.level);
    if above.iter().any(|b| b.level != level) {
        return Err("The ground above its top is uneven");
    }
    if !below.iter().all(|b| open(b.kind)) {
        return Err("Needs open ground below its foot");
    }
    if level == 0 || below.iter().any(|b| b.level + 1 != level) {
        return Err("Its foot must be one level below its top");
    }
    Ok(level)
}

/// Lays `stamp` as one ramp falling from `top` to the level below it.
pub fn place(blocks: &mut Blocks, stamp: &Footprint, top: u8) {
    let columns = stamp.columns();
    for &(x, z) in &columns {
        if let Some(mut b) = blocks.get(x, z) {
            b.kind = BlockKind::Ramp;
            b.level = top;
            b.ramp = stamp.dir;
            b.cut = Cut::None;
            blocks.set(x, z, b);
        }
    }
    teeth(blocks, &columns, top, stamp.dir);
}

/// The ramp the column (`x`, `z`) belongs to: every ramp column joined to it at its level
/// and direction (it alone when it finds its own way down).
pub fn region(blocks: &Blocks, x: i32, z: i32) -> Vec<(i32, i32)> {
    let Some(first) = blocks.get(x, z).filter(|b| b.kind == BlockKind::Ramp) else {
        return Vec::new();
    };
    let mut out = vec![(x, z)];
    if first.ramp == 0 {
        return out;
    }
    let mut seen = std::collections::BTreeSet::from([(x, z)]);
    let mut k = 0;
    while k < out.len() {
        let (cx, cz) = out[k];
        for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            let n = (cx + dx, cz + dz);
            if blocks.get(n.0, n.1).is_some_and(|b| {
                b.kind == BlockKind::Ramp && b.level == first.level && b.ramp == first.ramp
            }) && seen.insert(n)
            {
                out.push(n);
            }
        }
        k += 1;
    }
    out
}

/// Takes the ramp at column (`x`, `z`) away: its upper half back to its top's level, the
/// rest to its foot's, so a ramp laid across a cliff leaves the cliff as it was.
pub fn remove(blocks: &mut Blocks, x: i32, z: i32) {
    let columns = region(blocks, x, z);
    let Some(&first) = columns.first() else {
        return;
    };
    let planes = blocks.ramp_planes();
    let side = blocks.side as i32;
    let plane: Option<RampPlane> = planes[(first.1 * side + first.0) as usize];
    for (cx, cz) in columns {
        let Some(mut block) = blocks.get(cx, cz) else {
            continue;
        };
        let fall = plane.map_or(0.0, |p| p.fall(cx as f32 + 0.5, cz as f32 + 0.5));
        if fall > 0.5 {
            block.level = block.level.saturating_sub(1);
        }
        block.kind = BlockKind::Ground;
        block.ramp = 0;
        block.cut = Cut::None;
        blocks.set(cx, cz, block);
    }
}

/// What a Ramp op does: stamps its ramp at its point (or takes the ramp there away), and
/// its twin in the mirror. Both are checked against the blocks before either is laid; a
/// stamp that does not fit is left out. Returns why the first did not fit, if it did not.
pub fn stamp(blocks: &mut Blocks, op: &BlockOp, symmetry: Symmetry, size: u32) -> Option<Refusal> {
    let side = blocks.side as i32;
    let super::Action::Ramp {
        point,
        stamp,
        remove: taking,
    } = op.action
    else {
        return None;
    };
    let at = point.or(op.area.path.first().copied())?;
    if taking {
        let mut points = vec![at];
        if symmetry != Symmetry::None {
            points.push(symmetry.point(at, size));
        }
        for p in points {
            let (x, z) = blocks.column_at(p[0], p[1]);
            remove(blocks, x, z);
        }
        return None;
    }
    let first = Footprint::at(stamp, at);
    let mut stamps = vec![first];
    if symmetry != Symmetry::None {
        let twin = first.mirrored(symmetry, side);
        if twin != first {
            stamps.push(twin);
        }
    }
    let fits: Vec<_> = stamps.iter().map(|s| check(blocks, s)).collect();
    for (s, fit) in stamps.iter().zip(&fits) {
        if let Ok(top) = fit {
            place(blocks, s, *top);
        }
    }
    fits[0].err()
}

/// Draws what a click at world point `at` would do: the stamp's ramp surface, with the
/// way it falls, where it fits; its footprint in red where it does not; with `reverse`,
/// the ramp a click would take away. Its twin in the mirror is drawn fainter. Returns why
/// the stamp does not fit, if it does not.
#[allow(clippy::too_many_arguments)]
pub fn preview(
    painter: &egui::Painter,
    to_screen: &dyn Fn(glam::Vec3) -> Option<egui::Pos2>,
    blocks: &Blocks,
    stamp: Stamp,
    at: [f32; 2],
    reverse: bool,
    symmetry: Symmetry,
    size: u32,
) -> Option<Refusal> {
    use egui::{Color32, Shape, Stroke};
    use glam::Vec3;
    let halo = MAP_HALO as f32;
    let gold = |alpha: u8| Color32::from_rgba_unmultiplied(255, 214, 120, alpha);
    let red = |alpha: u8| Color32::from_rgba_unmultiplied(240, 90, 80, alpha);
    // A column's top (its cut triangle left out) at the heights `height` gives its
    // corners, filled and outlined.
    let column = |blocks: &Blocks,
                  (x, z): (i32, i32),
                  height: &dyn Fn(f32, f32) -> f32,
                  fill: Color32,
                  line: Color32| {
        let cut = blocks.at(x, z).cut.corner();
        let points: Vec<_> = [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)]
            .into_iter()
            .filter(|&(u, v)| {
                !cut.is_some_and(|(cx, cz)| (cx > 0) == (u > 0.5) && (cz > 0) == (v > 0.5))
            })
            .filter_map(|(u, v)| {
                to_screen(Vec3::new(
                    x as f32 + u - halo,
                    height(u, v) + 0.08,
                    z as f32 + v - halo,
                ))
            })
            .collect();
        if points.len() >= 3 {
            painter.add(Shape::convex_polygon(points, fill, Stroke::new(1.0, line)));
        }
    };
    if reverse {
        let mut points = vec![at];
        if symmetry != Symmetry::None {
            points.push(symmetry.point(at, size));
        }
        let planes = blocks.ramp_planes();
        for (k, p) in points.into_iter().enumerate() {
            let alpha = if k == 0 { 1.0 } else { 0.5 };
            let (x, z) = blocks.column_at(p[0], p[1]);
            for c in region(blocks, x, z) {
                let height = |u: f32, v: f32| blocks.ramp_height(&planes, c.0, c.1, u, v);
                column(
                    blocks,
                    c,
                    &height,
                    red((60.0 * alpha) as u8),
                    red((220.0 * alpha) as u8),
                );
            }
        }
        return None;
    }
    let side = blocks.side as i32;
    let first = Footprint::at(stamp, at);
    let mut stamps = vec![first];
    if symmetry != Symmetry::None {
        stamps.push(first.mirrored(symmetry, side));
    }
    let mut refusal = None;
    for (k, footprint) in stamps.iter().enumerate() {
        let alpha = if k == 0 { 1.0 } else { 0.5 };
        let a = |v: f32| (v * alpha) as u8;
        match check(blocks, footprint) {
            Ok(top) => {
                // The ramp as it would be laid, on its own plane.
                let mut laid = blocks.clone();
                place(&mut laid, footprint, top);
                let planes = laid.ramp_planes();
                for c in footprint.columns() {
                    let height = |u: f32, v: f32| laid.ramp_height(&planes, c.0, c.1, u, v);
                    column(&laid, c, &height, gold(a(70.0)), gold(a(200.0)));
                }
                // The way it falls, top to foot.
                let (from, to) = footprint.edges();
                let level = |l: u8| {
                    canopy_content::map::blocks::BASE_HEIGHT
                        + f32::from(l) * canopy_content::map::blocks::LEVEL_HEIGHT
                };
                let lerp = |t: f32| {
                    Vec3::new(
                        from[0] + (to[0] - from[0]) * t,
                        level(top) - t * (level(top) - level(top - 1)) + 0.4,
                        from[1] + (to[1] - from[1]) * t,
                    )
                };
                if let (Some(p), Some(q)) = (to_screen(lerp(0.2)), to_screen(lerp(0.8))) {
                    painter.arrow(p, q - p, Stroke::new(2.5, gold(a(255.0))));
                }
            }
            Err(why) => {
                for c in footprint.columns() {
                    let top = super::mesh::top(blocks.at(c.0, c.1));
                    column(blocks, c, &|_, _| top, red(a(40.0)), red(a(220.0)));
                }
                if k == 0 {
                    refusal = Some(why);
                }
            }
        }
    }
    refusal
}

/// Cuts the teeth of the staircase a diagonal ramp's columns make, so its ends and sides
/// run straight (the importers lay ramps with it too).
pub(crate) fn teeth(blocks: &mut Blocks, columns: &[(i32, i32)], level: u8, dir: u8) {
    if dir == 0 {
        return;
    }
    let (dx, dz) = vector(dir);
    if dx == 0 || dz == 0 {
        return;
    }
    let ours = |b: &Blocks, x: i32, z: i32| {
        b.get(x, z)
            .is_some_and(|n| n.kind == BlockKind::Ramp && n.level == level && n.ramp == dir)
    };
    let mut cuts = Vec::new();
    for &(x, z) in columns {
        // A corner where neither neighbour beside it is ramp is a tooth of the staircase
        // the blocks make of a diagonal: those up and down the fall first, then the sides.
        for (cx, cz) in [(dx, dz), (-dx, -dz), (dx, -dz), (-dx, dz)] {
            if !ours(blocks, x + cx, z) && !ours(blocks, x, z + cz) {
                let cut = match (cx, cz) {
                    (-1, -1) => Cut::NorthWest,
                    (1, -1) => Cut::NorthEast,
                    (1, 1) => Cut::SouthEast,
                    _ => Cut::SouthWest,
                };
                cuts.push((x, z, cut));
                break;
            }
        }
    }
    for (x, z, cut) in cuts {
        if let Some(mut b) = blocks.get(x, z) {
            b.cut = cut;
            blocks.set(x, z, b);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use canopy_content::map::blocks::{Block, LEVEL_HEIGHT};

    /// A plateau at level 2 west of column `edge` (x < edge), the plain (level 1) east.
    fn cliff(edge: i32) -> Blocks {
        let mut blocks = Blocks::flat(256);
        let side = blocks.side as i32;
        for z in 0..side {
            for x in 0..edge {
                blocks.set(x, z, Block::ground(2));
            }
        }
        blocks
    }

    /// A plateau at level 2 north-west of the diagonal `x + z = edge`.
    fn diagonal_cliff(edge: i32) -> Blocks {
        let mut blocks = Blocks::flat(256);
        let side = blocks.side as i32;
        for z in 0..side {
            for x in 0..side {
                if x + z < edge {
                    blocks.set(x, z, Block::ground(2));
                }
            }
        }
        blocks
    }

    fn world(x: i32, z: i32) -> [f32; 2] {
        let halo = MAP_HALO as f32;
        [x as f32 - halo, z as f32 - halo]
    }

    #[test]
    fn an_axis_stamp_is_exactly_its_size_and_joins_the_two_levels() {
        let mut blocks = cliff(120);
        let stamp = Stamp {
            dir: direction("east").unwrap(),
            width: 16,
            length: 24,
        };
        // Centred near the cliff line, off the lattice.
        let at = world(120, 88);
        let footprint = Footprint::at(stamp, [at[0] + 1.3, at[1] + 1.3]);
        let columns = footprint.columns();
        assert_eq!(columns.len(), 16 * 24, "16 × 24 cells");
        let xs: Vec<i32> = columns.iter().map(|c| c.0).collect();
        assert_eq!(
            (*xs.iter().min().unwrap(), *xs.iter().max().unwrap()),
            (109, 132)
        );
        assert_eq!(check(&blocks, &footprint), Ok(2));
        place(&mut blocks, &footprint, 2);
        let planes = blocks.ramp_planes();
        // The top meets the plateau, the foot the plain, falling steadily between.
        let top = blocks.ramp_height(&planes, 109, 88, 0.0, 0.5);
        let foot = blocks.ramp_height(&planes, 132, 88, 1.0, 0.5);
        assert!((top - 2.0 * LEVEL_HEIGHT).abs() < 1e-4, "{top}");
        assert!((foot - LEVEL_HEIGHT).abs() < 1e-4, "{foot}");
    }

    #[test]
    fn a_stamp_fits_only_with_the_upper_ground_at_its_top() {
        let blocks = cliff(120);
        let at = world(120, 88);
        // Falling west, its top is on the plain and its foot on the plateau.
        let west = Footprint::at(
            Stamp {
                dir: direction("w").unwrap(),
                ..Stamp::default()
            },
            at,
        );
        assert!(check(&blocks, &west).is_err());
        // Far from any cliff, both ends are the plain.
        let flat = Footprint::at(Stamp::default(), world(240, 240));
        assert_eq!(
            check(&blocks, &flat),
            Err("Its foot must be one level below its top")
        );
        // Across the edge of the map.
        let off = Footprint::at(Stamp::default(), world(4, 4));
        assert_eq!(check(&blocks, &off), Err("Off the map"));
    }

    #[test]
    fn a_diagonal_stamp_runs_straight_with_its_teeth_cut_and_no_corner_left() {
        let mut blocks = diagonal_cliff(240);
        let stamp = Stamp {
            dir: direction("se").unwrap(),
            width: 12,
            length: 8,
        };
        let footprint = Footprint::at(stamp, world(120, 120));
        assert_eq!(check(&blocks, &footprint), Ok(2));
        let columns = footprint.columns();
        // Rows alternate width and width + 1 blocks, 2 × length + 1 rows.
        assert_eq!(columns.len(), 9 * 12 + 8 * 13);
        place(&mut blocks, &footprint, 2);
        // Every block on the rectangle's edge is cut once, those inside not at all.
        let cut = columns
            .iter()
            .filter(|&&(x, z)| blocks.at(x, z).cut != Cut::None)
            .count();
        assert_eq!(cut, 2 * 12 + 2 * 8);
        // It falls one level from end to end.
        let planes = blocks.ramp_planes();
        let (x, z) = columns[0];
        let plane = planes[(z * blocks.side as i32 + x) as usize].unwrap();
        assert!((plane.s1 - plane.s0 - 8.0 * std::f32::consts::SQRT_2).abs() < 1e-3);
    }

    #[test]
    fn a_mirrored_stamp_is_the_same_ramp_turned() {
        let blocks = Blocks::flat(256);
        let side = blocks.side as i32;
        for dir in 1..=8 {
            let first = Footprint::at(
                Stamp {
                    dir,
                    width: 12,
                    length: 8,
                },
                [70.0, 50.0],
            );
            for symmetry in [Symmetry::Point, Symmetry::MirrorX, Symmetry::MirrorZ] {
                let twin = first.mirrored(symmetry, side);
                let mut ours: Vec<_> = first
                    .columns()
                    .into_iter()
                    .map(|c| symmetry.column(c, side))
                    .collect();
                let mut theirs = twin.columns();
                ours.sort();
                theirs.sort();
                assert_eq!(ours, theirs, "{dir} {symmetry:?}");
                assert_eq!(twin.mirrored(symmetry, side), first);
            }
        }
    }

    #[test]
    fn removing_a_ramp_across_a_cliff_leaves_the_cliff() {
        let mut blocks = cliff(120);
        let before = blocks.clone();
        let footprint = Footprint::at(
            Stamp {
                dir: 1,
                width: 12,
                length: 16,
            },
            world(120, 80),
        );
        let top = check(&blocks, &footprint).unwrap();
        place(&mut blocks, &footprint, top);
        let (x, z) = footprint.columns()[0];
        remove(&mut blocks, x, z);
        assert_eq!(blocks, before);
    }
}
