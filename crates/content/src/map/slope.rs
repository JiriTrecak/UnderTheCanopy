//! Slopes (D128): a natural hill joining two block levels with no wall. A slope is a
//! region of blocks of kind [`BlockKind::Slope`] (4-connected); the levels it joins are
//! its neighbours' (the lowest and the highest of the columns round it), and its surface
//! rises between them by distance to each side, a smoothstep across the region, so its
//! edges meet both levels without a step.
//!
//! - **Data**: nothing beyond the blocks: a slope column's own level is kept (it is the
//!   side it was made from) but its surface comes from the region. A region with no two
//!   levels round it lies flat at its columns' levels.
//! - **Surface** ([`Blocks::slopes`]): per terrain vertex of the region, chamfer distances
//!   (5 along an axis, 7 along a diagonal, integers, in index order) to the vertices it
//!   shares with low and with high neighbours; `t = low / (low + high)`, the height the
//!   low level plus the rise times `t²(3 − 2t)`, or the low level plus [`FLANK`] a cell
//!   from the low side, whichever is lower (D158): its flanks fall gently to the ground
//!   beside it, and where it meets the cliff it leans on, that cliff stands on as a wall
//!   down to it (the upper side's vertices are the plateau's). Plain `f32` arithmetic, the same on every
//!   platform; the heights are made once and saved in the map, so the simulation reads
//!   them as it reads a ramp's.
//! - **Steepness**: units climb at most [`MAX_GROUND_STEP_CM`] a cell; a smoothstep is
//!   half again as steep as its average in the middle, so a slope wants at least
//!   [`SLOPE_BLOCKS_PER_LEVEL`] blocks across per level it climbs (the editor widens to
//!   that); the map check refuses a region that cannot be climbed anywhere
//!   ([`MIN_CROSSING_CELLS_PER_LEVEL`]).

use super::blocks::{BASE_HEIGHT, BLOCK, BlockKind, Blocks, LEVEL_HEIGHT};
use std::cmp::Reverse;
use std::collections::BinaryHeap;

/// The largest step between neighbouring cells a ground unit climbs, centimetres (the
/// simulation's `MAX_GROUND_STEP_CM`, which the content crate cannot name).
pub const MAX_GROUND_STEP_CM: i32 = 90;
/// Blocks across a slope needs per level it climbs, so its steepest cell (a smoothstep's
/// middle, 1.5 × its average) stays under a ramp's: 3 m over 8 cells is 37.5 cm a cell on
/// average and 56 cm at the steepest.
pub const SLOPE_BLOCKS_PER_LEVEL: u32 = 2;
/// The shortest crossing per level the map check accepts: 6 cells keeps the steepest
/// cell at 75 cm, under [`MAX_GROUND_STEP_CM`].
pub const MIN_CROSSING_CELLS_PER_LEVEL: u32 = 6;

/// How steeply a hill's flank rises from the lower ground beside it, metres a cell: sand's
/// angle of repose (35°), walkable. Where a hill meets the cliff it leans on, its side
/// falls this way and the cliff stands on above it as a wall.
pub const FLANK: f32 = 0.7;
/// How much of its upper side's reach from the lower ground a hill climbs to the top by
/// its flanks: a narrow hill's flanks steepen until it meets its upper level from three
/// quarters of that reach on.
const FLANK_REACH: f32 = 0.75;
/// The steepest a narrow hill's flanks rise, metres a cell: under a metre a metre, where
/// the cliff kit ends its walls whole against a flank (D156).
pub const STEEPEST_FLANK: f32 = 0.85;

/// Chamfer steps along an axis and along a diagonal (5 per cell).
const AXIS: u32 = 5;
const DIAGONAL: u32 = 7;

/// The slopes' surface ([`Blocks::slopes`]).
#[derive(Debug, Clone, PartialEq)]
pub struct Slopes {
    /// Vertices per side (`side · 4 + 1`).
    pub vertices: usize,
    /// Per terrain vertex (row index z), the height over a slope region where the vertex
    /// touches one, `f32::NEG_INFINITY` elsewhere.
    pub heights: Vec<f32>,
    /// Every region, in the order of its first column.
    pub regions: Vec<SlopeRegion>,
}

/// One slope region.
#[derive(Debug, Clone, PartialEq)]
pub struct SlopeRegion {
    /// Its first column (index order).
    pub first: (i32, i32),
    pub columns: usize,
    /// The levels it joins, when it joins two.
    pub low: u8,
    pub high: u8,
    /// Its widest crossing from the low side to the high, cells (0 when it joins none).
    pub crossing: f32,
    /// How steeply its flanks rise from the lower ground beside it, metres a cell
    /// ([`FLANK`], or more on a narrow hill), and how far its upper side reaches from
    /// that ground at the most, cells.
    pub flank: f32,
    pub reach: f32,
}

impl SlopeRegion {
    /// Whether it joins two levels.
    pub fn joins(&self) -> bool {
        self.high > self.low
    }

    /// Whether units can climb it somewhere: its widest crossing long enough for its rise.
    pub fn climbable(&self) -> bool {
        let rise = f32::from(self.high - self.low) * LEVEL_HEIGHT;
        !self.joins()
            || (self.crossing
                >= (MIN_CROSSING_CELLS_PER_LEVEL * u32::from(self.high - self.low)) as f32
                // Its flanks reach the top somewhere along its upper side.
                && (self.reach == 0.0
                    || self.reach * self.flank >= rise - MAX_GROUND_STEP_CM as f32 / 100.0))
    }
}

impl Slopes {
    /// The height at vertex (`vx`, `vz`), when it touches a slope that joins two levels.
    pub fn at(&self, vx: i32, vz: i32) -> Option<f32> {
        let n = self.vertices as i32;
        if vx < 0 || vz < 0 || vx >= n || vz >= n {
            return None;
        }
        let h = self.heights[(vz * n + vx) as usize];
        (h > f32::NEG_INFINITY).then_some(h)
    }
}

/// `t²(3 − 2t)`.
fn smoothstep(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

impl Blocks {
    /// Whether any column is a slope.
    pub fn has_slope(&self) -> bool {
        self.columns.iter().any(|b| b.kind == BlockKind::Slope)
    }

    /// The slope region holding column (`x`, `z`): its columns joined along sides, in the
    /// order a flood from it finds them (empty off slopes).
    pub fn slope_region(&self, x: i32, z: i32) -> Vec<(i32, i32)> {
        let slope = |x: i32, z: i32| self.get(x, z).is_some_and(|b| b.kind == BlockKind::Slope);
        if !slope(x, z) {
            return Vec::new();
        }
        let side = self.side as i32;
        let mut seen = vec![false; self.columns.len()];
        seen[(z * side + x) as usize] = true;
        let mut region = vec![(x, z)];
        let mut k = 0;
        while k < region.len() {
            let (x, z) = region[k];
            for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                let (nx, nz) = (x + dx, z + dz);
                if slope(nx, nz) && !seen[(nz * side + nx) as usize] {
                    seen[(nz * side + nx) as usize] = true;
                    region.push((nx, nz));
                }
            }
            k += 1;
        }
        region
    }

    /// The lowest and highest level round a slope region's `columns` (the columns round
    /// them that are neither slopes nor voids, corners included), when any.
    pub fn slope_levels(&self, columns: &[(i32, i32)]) -> Option<(u8, u8)> {
        let mut out: Option<(u8, u8)> = None;
        for &(x, z) in columns {
            for dz in -1..=1 {
                for dx in -1..=1 {
                    if let Some(n) = self
                        .get(x + dx, z + dz)
                        .filter(|n| n.kind != BlockKind::Slope && n.kind != BlockKind::Void)
                    {
                        out = Some(out.map_or((n.level, n.level), |(lo, hi)| {
                            (lo.min(n.level), hi.max(n.level))
                        }));
                    }
                }
            }
        }
        out
    }

    /// Levels the slope region holding column (`x`, `z`) flat: every column of it becomes
    /// plain ground at the lower of the levels it joined (its columns' lowest when nothing
    /// is round it), uncut, and the sculpted shape on its corners is cleared, so the hill
    /// is gone and the ground there is flat. Returns the columns it levelled and their
    /// level (none off slopes).
    pub fn level_slope(&mut self, x: i32, z: i32) -> Option<(Vec<(i32, i32)>, u8)> {
        let region = self.slope_region(x, z);
        if region.is_empty() {
            return None;
        }
        let floor = match self.slope_levels(&region) {
            Some((low, _)) => low,
            None => region
                .iter()
                .filter_map(|&(x, z)| self.get(x, z))
                .map(|b| b.level)
                .min()
                .unwrap_or(1),
        };
        for &(x, z) in &region {
            if let Some(b) = self.get(x, z) {
                self.set(
                    x,
                    z,
                    super::blocks::Block {
                        level: floor,
                        kind: BlockKind::Ground,
                        cut: super::blocks::Cut::None,
                        ramp: 0,
                        ..b
                    },
                );
            }
        }
        let n = self.corners() as i32;
        if let Some(cm) = self.shape.as_mut() {
            for &(x, z) in &region {
                for (i, j) in [(x, z), (x + 1, z), (x, z + 1), (x + 1, z + 1)] {
                    if i >= 0 && j >= 0 && i < n && j < n {
                        cm[(j * n + i) as usize] = 0;
                    }
                }
            }
        }
        Some((region, floor))
    }

    /// The slopes' surface, when the map has any slope.
    pub fn slopes(&self) -> Option<Slopes> {
        if !self.has_slope() {
            return None;
        }
        let _span = tracing::info_span!("blocks_slopes").entered();
        let side = self.side as i32;
        let b = BLOCK as i32;
        let vertices = (side * b + 1) as usize;
        let mut heights = vec![f32::NEG_INFINITY; vertices * vertices];
        let mut regions = Vec::new();
        let mut region_of = vec![u32::MAX; self.columns.len()];
        let slope = |i: usize| self.columns[i].kind == BlockKind::Slope;
        for start in 0..self.columns.len() {
            if !slope(start) || region_of[start] != u32::MAX {
                continue;
            }
            let id = regions.len() as u32;
            // The region: every slope column joined to this one along a side.
            let mut region = vec![start];
            region_of[start] = id;
            let mut k = 0;
            while k < region.len() {
                let i = region[k] as i32;
                let (x, z) = (i % side, i / side);
                for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                    let (nx, nz) = (x + dx, z + dz);
                    if nx < 0 || nz < 0 || nx >= side || nz >= side {
                        continue;
                    }
                    let j = (nz * side + nx) as usize;
                    if slope(j) && region_of[j] == u32::MAX {
                        region_of[j] = id;
                        region.push(j);
                    }
                }
                k += 1;
            }
            let first = (start as i32 % side, start as i32 / side);
            // The columns round it (not slopes, not voids) and their levels.
            let (mut x0, mut z0, mut x1, mut z1) = (side, side, -1, -1);
            for &i in &region {
                let (x, z) = (i as i32 % side, i as i32 / side);
                (x0, z0, x1, z1) = (x0.min(x), z0.min(z), x1.max(x), z1.max(z));
            }
            let neighbour = |x: i32, z: i32| {
                self.get(x, z)
                    .filter(|n| n.kind != BlockKind::Slope && n.kind != BlockKind::Void)
            };
            let columns: Vec<(i32, i32)> = region
                .iter()
                .map(|&i| (i as i32 % side, i as i32 / side))
                .collect();
            let (low, high) = self.slope_levels(&columns).unwrap_or((u8::MAX, 0));
            let mut info = SlopeRegion {
                first,
                columns: region.len(),
                low: 0,
                high: 0,
                crossing: 0.0,
                flank: FLANK,
                reach: 0.0,
            };
            if low >= high {
                regions.push(info);
                continue;
            }
            info.low = low;
            info.high = high;
            // The region's vertices in a box, which are in it, and which it shares with a
            // low or a high neighbour.
            let (vx0, vz0) = (x0 * b, z0 * b);
            let w = ((x1 - x0 + 1) * b + 1) as usize;
            let h = ((z1 - z0 + 1) * b + 1) as usize;
            let mut inside = vec![false; w * h];
            let mut low_seed = vec![false; w * h];
            let mut high_seed = vec![false; w * h];
            for lz in 0..h {
                for lx in 0..w {
                    let (vx, vz) = (vx0 + lx as i32, vz0 + lz as i32);
                    let xs: &[i32] = if vx % b == 0 {
                        &[vx / b - 1, vx / b]
                    } else {
                        &[vx / b]
                    };
                    let zs: &[i32] = if vz % b == 0 {
                        &[vz / b - 1, vz / b]
                    } else {
                        &[vz / b]
                    };
                    let l = lz * w + lx;
                    for &cz in zs {
                        for &cx in xs {
                            if cx < 0 || cz < 0 || cx >= side || cz >= side {
                                continue;
                            }
                            if region_of[(cz * side + cx) as usize] == id {
                                inside[l] = true;
                            } else if let Some(n) = neighbour(cx, cz) {
                                low_seed[l] |= n.level == low;
                                high_seed[l] |= n.level == high;
                            }
                        }
                    }
                }
            }
            let from_low = distances(&inside, &low_seed, w, h);
            let from_high = distances(&inside, &high_seed, w, h);
            let (bottom, rise) = (
                BASE_HEIGHT + f32::from(low) * LEVEL_HEIGHT,
                f32::from(high - low) * LEVEL_HEIGHT,
            );
            // Its flanks: from the lower ground beside it the hill rises no steeper than
            // `flank` a cell, so where it meets the cliff it leans on, the cliff stands on
            // as a wall down to the hill instead of the hill stretching down the cliff's
            // corner. Steeper only where the hill is too narrow to reach the top along most
            // of its upper side otherwise.
            let reach = (0..w * h)
                .filter(|&l| inside[l] && high_seed[l] && !low_seed[l])
                .map(|l| from_low[l])
                .filter(|&d| d != u32::MAX)
                .max()
                .unwrap_or(0);
            let flank = if reach == 0 {
                FLANK
            } else {
                (rise / (reach as f32 / AXIS as f32 * FLANK_REACH)).clamp(FLANK, STEEPEST_FLANK)
            };
            let mut crossing = 0u32;
            for lz in 0..h {
                for lx in 0..w {
                    let l = lz * w + lx;
                    if !inside[l] {
                        continue;
                    }
                    let (dl, dh) = (from_low[l], from_high[l]);
                    let t = match (dl, dh) {
                        (u32::MAX, u32::MAX) => continue,
                        (u32::MAX, _) => 1.0,
                        (_, u32::MAX) => 0.0,
                        (0, 0) => 1.0,
                        (dl, dh) => {
                            crossing = crossing.max(dl + dh);
                            dl as f32 / (dl + dh) as f32
                        }
                    };
                    let mut height = bottom + rise * smoothstep(t);
                    if dl != u32::MAX {
                        height = height.min(bottom + flank * dl as f32 / AXIS as f32);
                    }
                    let g = (vz0 as usize + lz) * vertices + vx0 as usize + lx;
                    heights[g] = heights[g].max(height);
                }
            }
            info.crossing = crossing as f32 / AXIS as f32;
            info.flank = flank;
            info.reach = reach as f32 / AXIS as f32;
            regions.push(info);
        }
        Some(Slopes {
            vertices,
            heights,
            regions,
        })
    }
}

/// Chamfer distances from the `seeds` over the `inside` vertices of a `w` × `h` box
/// (u32::MAX where none reaches): Dijkstra in index order of ties, so the same blocks
/// always give the same distances.
fn distances(inside: &[bool], seeds: &[bool], w: usize, h: usize) -> Vec<u32> {
    let mut d = vec![u32::MAX; w * h];
    let mut heap = BinaryHeap::new();
    for i in 0..w * h {
        if inside[i] && seeds[i] {
            d[i] = 0;
            heap.push(Reverse((0u32, i)));
        }
    }
    while let Some(Reverse((di, i))) = heap.pop() {
        if di > d[i] {
            continue;
        }
        let (x, z) = ((i % w) as i32, (i / w) as i32);
        for (dx, dz) in [
            (1, 0),
            (-1, 0),
            (0, 1),
            (0, -1),
            (1, 1),
            (-1, -1),
            (1, -1),
            (-1, 1),
        ] {
            let (nx, nz) = (x + dx, z + dz);
            if nx < 0 || nz < 0 || nx >= w as i32 || nz >= h as i32 {
                continue;
            }
            let j = nz as usize * w + nx as usize;
            if !inside[j] {
                continue;
            }
            let step = if dx != 0 && dz != 0 { DIAGONAL } else { AXIS };
            let dj = di + step;
            if dj < d[j] {
                d[j] = dj;
                heap.push(Reverse((dj, j)));
            }
        }
    }
    d
}

/// What the map check finds wrong with a map's slopes: regions too steep to climb
/// anywhere.
pub fn check(blocks: &Blocks) -> Vec<String> {
    let Some(slopes) = blocks.slopes() else {
        return Vec::new();
    };
    slopes
        .regions
        .iter()
        .filter(|r| !r.climbable())
        .map(|r| {
            let levels = u32::from(r.high - r.low);
            if r.crossing >= (MIN_CROSSING_CELLS_PER_LEVEL * levels) as f32 {
                return format!(
                    "The slope at block {}, {} is too narrow along its upper side to reach the top: its flanks climb {} level(s) over {:.0} cells at the most",
                    r.first.0, r.first.1, levels, r.reach
                );
            }
            format!(
                "The slope at block {}, {} climbs {} level(s) over {:.0} cells: units climb at most a level over {} cells ({} blocks per level)",
                r.first.0,
                r.first.1,
                r.high - r.low,
                r.crossing,
                MIN_CROSSING_CELLS_PER_LEVEL,
                SLOPE_BLOCKS_PER_LEVEL
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::map::MAP_HALO;
    use crate::map::blocks::Block;

    fn height(t: &crate::map::TerrainData, x: u32, z: u32) -> f32 {
        let i = ((z + MAP_HALO) * t.vertices() + x + MAP_HALO) as usize * 4;
        f32::from_le_bytes(t.heights.0[i..i + 4].try_into().unwrap())
    }

    /// A plateau (level 2) north of x's row `edge`, the bank (level 1) south; `depth` slope
    /// rows below the edge between columns `a`..`b`.
    fn bank(edge: i32, depth: i32, a: i32, b: i32) -> Blocks {
        let mut blocks = Blocks::flat(256);
        let side = blocks.side as i32;
        for z in 0..edge {
            for x in 0..side {
                blocks.set(x, z, Block::ground(2));
            }
        }
        for z in edge..edge + depth {
            for x in a..b {
                blocks.set(
                    x,
                    z,
                    Block {
                        kind: BlockKind::Slope,
                        ..Block::ground(1)
                    },
                );
            }
        }
        blocks
    }

    #[test]
    fn a_slope_rises_from_the_bank_to_the_plateau_without_a_step() {
        let blocks = bank(30, 2, 20, 30);
        let t = blocks.terrain(256);
        // Column 25 spans world x 84..88 (halo 16); rows 30 and 31 are world z 104..112.
        let x = 25 * BLOCK - MAP_HALO + 2;
        let top = BASE_HEIGHT + 2.0 * LEVEL_HEIGHT;
        let foot = BASE_HEIGHT + LEVEL_HEIGHT;
        assert_eq!(height(&t, x, 104), top, "it meets the plateau");
        assert_eq!(height(&t, x, 112), foot, "it meets the bank");
        let mut previous = top;
        for z in 105..=112 {
            let h = height(&t, x, z);
            let step = previous - h;
            assert!(step >= 0.0, "it only falls: {step} at {z}");
            assert!(
                step * 100.0 < MAX_GROUND_STEP_CM as f32,
                "a step of {step} m at {z} is too steep to climb"
            );
            previous = h;
        }
        let slopes = blocks.slopes().unwrap();
        assert_eq!(slopes.regions.len(), 1);
        let region = &slopes.regions[0];
        assert_eq!((region.low, region.high), (1, 2));
        assert!(region.climbable());
        assert!(check(&blocks).is_empty());
    }

    #[test]
    fn a_slope_one_block_across_is_too_steep_and_one_joining_nothing_is_flat() {
        let steep = bank(30, 1, 20, 30);
        assert_eq!(check(&steep).len(), 1);
        // A block wide along the cliff, its flanks cannot reach the top.
        let narrow = bank(30, 2, 20, 21);
        assert!(check(&narrow).first().is_some_and(|m| m.contains("narrow")));
        // Slope columns in the middle of the bank join one level only: flat ground.
        let mut lone = Blocks::flat(256);
        lone.set(
            40,
            40,
            Block {
                kind: BlockKind::Slope,
                ..Block::ground(1)
            },
        );
        let t = lone.terrain(256);
        let x = 40 * BLOCK - MAP_HALO + 2;
        assert_eq!(height(&t, x, x), BASE_HEIGHT + LEVEL_HEIGHT);
        assert!(!lone.slopes().unwrap().regions[0].joins());
    }

    #[test]
    fn a_hill_ends_against_its_cliff_as_a_wall_and_its_flanks_stay_walkable() {
        // Columns 20..30, rows 30 and 31: world x 64..104, z 104..112, the plateau's
        // cliff along z 104 to either side.
        let blocks = bank(30, 2, 20, 30);
        let t = blocks.terrain(256);
        let top = BASE_HEIGHT + 2.0 * LEVEL_HEIGHT;
        // Below its upper side no cell of the hill falls steeper than its flanks.
        for z in 105..=112 {
            for x in 64..=104 {
                let h = height(&t, x, z);
                for (nx, nz) in [(x + 1, z), (x, z + 1)] {
                    if nx > 104 || nz > 112 {
                        continue;
                    }
                    let step = (height(&t, nx, nz) - h).abs();
                    assert!(step <= FLANK + 0.01, "a step of {step} m at {x}, {z}");
                }
            }
        }
        // At its ends the cliff stands on as a wall down to the hill, lower and lower.
        let drop = |x: u32| top - height(&t, x, 105);
        assert!(drop(65) > 1.5, "the cliff goes on at the hill's end");
        assert!(drop(103) > 1.5, "and at its other end");
        assert!(
            drop(66) < drop(65) && drop(67) < drop(66),
            "the hill rises along it"
        );
        // In its middle the hill meets the plateau with a step units climb.
        for x in 72..=96 {
            assert!(
                drop(x) * 100.0 < MAX_GROUND_STEP_CM as f32,
                "a step of {} m onto the plateau at {x}",
                drop(x)
            );
        }
    }

    #[test]
    fn the_same_blocks_always_make_the_same_surface() {
        let blocks = bank(30, 3, 10, 40);
        assert_eq!(blocks.slopes(), blocks.slopes());
        assert_eq!(blocks.terrain(256).heights, blocks.terrain(256).heights);
    }
}
