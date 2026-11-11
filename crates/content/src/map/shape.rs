//! The sculpted ground (D122): one height offset per block corner, in centimetres over
//! the column's level, so hills, slopes and hollows shape the ground within a level
//! instead of stairs of cliffs (Warcraft III's split of cliff levels and ground height).
//!
//! `terrain/shape.grid` holds `(columns + 1)²` `i16` samples (halo included, row index z);
//! corner (`i`, `j`) stands at world (`-MAP_HALO + 4i`, `-MAP_HALO + 4j`), where four
//! columns meet. Absent means every corner at its level, so a map without one is exactly
//! the map of its blocks.
//!
//! - **Locked corners** stay at zero: any corner touching water, ice, a ramp or a void (a
//!   cell of those kinds round it), so banks, beds, ramps and ledges into a void keep their
//!   block heights. A corner on a cliff edge is shared by the top and the foot, so every
//!   drop stays its levels' height and every cliff keeps its lip.
//! - **The look** ([`Blocks::surface_offsets`]): per terrain vertex, Catmull-Rom between
//!   the corners in exact integers (weights in 128ths), the stencil mirrored at every
//!   neighbour that is not the same dry level, so the surface meets cliff edges, ramps and
//!   water flat across them and never carries one level's shape into another.
//! - **The simulation** reads the shape only for building placement
//!   ([`bilinear_cm`], fixed point): a footprint's ground may vary by at most
//!   [`MAX_SHAPE_RELIEF_CM`]. Movement, sight and high ground keep to the levels.

use super::MAP_HALO;
use super::blocks::{BLOCK, BlockKind, Blocks, LEVEL_HEIGHT};
use super::grid::Grid;

/// How far a corner may lie over or under its level: two levels.
pub const SHAPE_RANGE_CM: i32 = 600;
/// The most a footprint's sculpted ground may vary for a building to stand on it (its
/// foundation fills the gap, D44).
pub const MAX_SHAPE_RELIEF_CM: i32 = 100;
/// The steepest slope the editor's brushes sculpt between neighbouring corners: a level
/// per block, as steep as a ramp (about 37°).
pub const MAX_SHAPE_SLOPE_CM: i32 = (LEVEL_HEIGHT * 100.0) as i32;
/// Highest ground the map format holds, in centimetres ([`super::HEIGHT_MAX`]).
const TOP_CM: i32 = (super::HEIGHT_MAX * 100.0) as i32;

/// Corners per side of a map of `size` cells.
pub fn corners(size: u32) -> usize {
    ((size + 2 * MAP_HALO) / BLOCK + 1) as usize
}

/// The shape's samples, when the grid holds them for a map of `size` cells.
pub fn decode(grid: &Grid, size: u32) -> Result<Vec<i16>, String> {
    let n = corners(size);
    Ok(grid
        .exactly(n * n * 2)?
        .chunks_exact(2)
        .map(|b| i16::from_le_bytes([b[0], b[1]]))
        .collect())
}

pub fn encode(cm: &[i16]) -> Grid {
    Grid(cm.iter().flat_map(|v| v.to_le_bytes()).collect())
}

/// The sculpted offset at terrain vertex (`vx`, `vz`) (one per cell, from the halo's
/// corner), bilinear between its block's corners in fixed point: centimetres, halves
/// rounded up. What the simulation reads ([`MAX_SHAPE_RELIEF_CM`]).
pub fn bilinear_cm(cm: &[i16], corners: usize, vx: i64, vz: i64) -> i32 {
    let b = i64::from(BLOCK);
    let last = corners as i64 - 1;
    let (i, j) = (vx.div_euclid(b), vz.div_euclid(b));
    let (a, c) = (vx.rem_euclid(b), vz.rem_euclid(b));
    let at = |x: i64, z: i64| {
        i64::from(cm[(z.clamp(0, last) * corners as i64 + x.clamp(0, last)) as usize])
    };
    let sum = (b - a) * (b - c) * at(i, j)
        + a * (b - c) * at(i + 1, j)
        + (b - a) * c * at(i, j + 1)
        + a * c * at(i + 1, j + 1);
    let whole = b * b;
    (sum + whole / 2).div_euclid(whole) as i32
}

/// Catmull-Rom weights in 128ths at a quarter, a half and three quarters of a block (and
/// its ends), so the surface is exact integer arithmetic on every platform.
const WEIGHTS: [[i32; 4]; 5] = [
    [0, 128, 0, 0],
    [-9, 111, 29, -3],
    [-8, 72, 72, -8],
    [-3, 29, 111, -9],
    [0, 0, 128, 0],
];

/// Whether ground of `kind` takes a shape: dry ground, slopes (D128) and the frame, never
/// water, ice, ramps or voids.
pub fn shapeable(kind: BlockKind) -> bool {
    matches!(
        kind,
        BlockKind::Ground | BlockKind::Wall | BlockKind::Rock | BlockKind::Slope
    )
}

/// What [`check`] finds wrong with a map's shape grid.
pub fn check(terrain: &super::TerrainData, grid: &Grid) -> Vec<String> {
    let cm = match decode(grid, terrain.size) {
        Ok(cm) => cm,
        Err(message) => return vec![message],
    };
    let Some(Ok(blocks)) = Blocks::of(terrain) else {
        return vec!["a shape needs blocks".into()];
    };
    let mut out = Vec::new();
    let n = corners(terrain.size);
    let mut far = 0;
    let mut locked = 0;
    let mut high = 0;
    for j in 0..n {
        for i in 0..n {
            let v = i32::from(cm[j * n + i]);
            if v.abs() > SHAPE_RANGE_CM {
                far += 1;
            }
            if v != 0 && blocks.corner_locked(i as i32, j as i32) {
                locked += 1;
            }
            if v + blocks.corner_top_cm(i as i32, j as i32) > TOP_CM {
                high += 1;
            }
        }
    }
    if far > 0 {
        out.push(format!(
            "{far} corner(s) sculpted beyond ±{} m of their level",
            SHAPE_RANGE_CM / 100
        ));
    }
    if locked > 0 {
        out.push(format!(
            "{locked} corner(s) sculpted on water, ice, a ramp or a void (they stay at their level)"
        ));
    }
    if high > 0 {
        out.push(format!(
            "{high} corner(s) sculpted above the highest ground ({} m)",
            TOP_CM / 100
        ));
    }
    out
}

impl Blocks {
    /// Corners per side.
    pub fn corners(&self) -> usize {
        self.side as usize + 1
    }

    /// The sculpted offset of corner (`i`, `j`) as stored (0 without a shape or off the
    /// map).
    pub fn corner(&self, i: i32, j: i32) -> i16 {
        let n = self.corners() as i32;
        match &self.shape {
            Some(cm) if i >= 0 && j >= 0 && i < n && j < n => cm[(j * n + i) as usize],
            _ => 0,
        }
    }

    /// The four cells round corner (`i`, `j`) that are on the map.
    fn corner_cells(&self, i: i32, j: i32) -> impl Iterator<Item = (i32, i32)> + '_ {
        let b = BLOCK as i32;
        let n = self.cells() as i32;
        [(-1, -1), (0, -1), (-1, 0), (0, 0)]
            .into_iter()
            .map(move |(dx, dz)| (i * b + dx, j * b + dz))
            .filter(move |&(cx, cz)| cx >= 0 && cz >= 0 && cx < n && cz < n)
    }

    /// What ground cell (`cx`, `cz`) is: its column's, its cut's or the kind painted on it.
    fn cell_kind(&self, cx: i32, cz: i32) -> BlockKind {
        let b = BLOCK as i32;
        let u = ((cx % b) as f32 + 0.5) / b as f32;
        let v = ((cz % b) as f32 + 0.5) / b as f32;
        self.sample(cx / b, cz / b, u, v).kind
    }

    /// Whether corner (`i`, `j`) keeps to its level: it touches water, ice, a ramp or a
    /// void.
    pub fn corner_locked(&self, i: i32, j: i32) -> bool {
        self.corner_cells(i, j)
            .any(|(cx, cz)| !shapeable(self.cell_kind(cx, cz)))
    }

    /// The highest level top round corner (`i`, `j`), centimetres.
    pub fn corner_top_cm(&self, i: i32, j: i32) -> i32 {
        let b = BLOCK as i32;
        self.corner_cells(i, j)
            .map(|(cx, cz)| {
                i32::from(self.at(cx / b, cz / b).level) * (LEVEL_HEIGHT * 100.0) as i32
            })
            .max()
            .unwrap_or(0)
    }

    /// The shape as a map stores it: locked corners at zero, every corner within range and
    /// under the highest ground; `None` without a shape.
    pub fn shape_normalised(&self) -> Option<Vec<i16>> {
        let cm = self.shape.as_ref()?;
        let n = self.corners() as i32;
        let mut out = cm.clone();
        for j in 0..n {
            for i in 0..n {
                let k = (j * n + i) as usize;
                let v = i32::from(out[k]);
                if v == 0 {
                    continue;
                }
                out[k] = if self.corner_locked(i, j) {
                    0
                } else {
                    v.clamp(-SHAPE_RANGE_CM, SHAPE_RANGE_CM)
                        .min(TOP_CM - self.corner_top_cm(i, j)) as i16
                };
            }
        }
        Some(out)
    }

    /// Whether column (`x`, `z`) and its neighbour (`nx`, `nz`) are one sculpted surface:
    /// both on the map, dry ground of one level, or a slope and the ground it joins.
    fn joined(&self, x: i32, z: i32, nx: i32, nz: i32) -> bool {
        match (self.get(x, z), self.get(nx, nz)) {
            (Some(a), Some(b)) => {
                shapeable(a.kind)
                    && shapeable(b.kind)
                    && (a.level == b.level
                        || a.kind == BlockKind::Slope
                        || b.kind == BlockKind::Slope)
            }
            _ => false,
        }
    }

    /// The sculpted offset of every terrain vertex (`(side·4 + 1)²`, row index z), in
    /// centimetres: Catmull-Rom between the corners of the column the vertex stands on (on
    /// a column's edge the highest of those it touches), its stencil mirrored at every
    /// neighbour not joined to it ([`WEIGHTS`]); zero beside water, ice, ramps and voids.
    /// `None` without a shape.
    pub fn surface_offsets(&self) -> Option<Vec<i16>> {
        let cm = self.shape_normalised()?;
        if cm.iter().all(|&v| v == 0) {
            return None;
        }
        let _span = tracing::info_span!("shape_surface").entered();
        let b = BLOCK as i32;
        let n = self.corners() as i32;
        let side = self.side as i32;
        let vertices = side * b + 1;
        let cells = self.cells() as i32;
        let corner =
            |i: i32, j: i32| i32::from(cm[(j.clamp(0, n - 1) * n + i.clamp(0, n - 1)) as usize]);
        let mut out = vec![0i16; (vertices * vertices) as usize];
        // A cell round the vertex that takes no shape keeps it at its level.
        let open = |vx: i32, vz: i32| {
            [(-1, -1), (0, -1), (-1, 0), (0, 0)]
                .into_iter()
                .all(|(dx, dz)| {
                    let (cx, cz) = (vx + dx, vz + dz);
                    cx < 0
                        || cz < 0
                        || cx >= cells
                        || cz >= cells
                        || shapeable(self.cell_kind(cx, cz))
                })
        };
        for cz in 0..side {
            for cx in 0..side {
                // The stencil, mirrored where the neighbour is not one surface with it.
                let xs = [
                    if self.joined(cx, cz, cx - 1, cz) {
                        cx - 1
                    } else {
                        cx + 1
                    },
                    cx,
                    cx + 1,
                    if self.joined(cx, cz, cx + 1, cz) {
                        cx + 2
                    } else {
                        cx
                    },
                ];
                let zs = [
                    if self.joined(cx, cz, cx, cz - 1) {
                        cz - 1
                    } else {
                        cz + 1
                    },
                    cz,
                    cz + 1,
                    if self.joined(cx, cz, cx, cz + 1) {
                        cz + 2
                    } else {
                        cz
                    },
                ];
                let stencil: [[i32; 4]; 4] =
                    std::array::from_fn(|r| std::array::from_fn(|q| corner(xs[q], zs[r])));
                if stencil.iter().flatten().all(|&v| v == 0) {
                    continue;
                }
                if !shapeable(self.at(cx, cz).kind) {
                    continue;
                }
                for bz in 0..=b {
                    for bx in 0..=b {
                        let (vx, vz) = (cx * b + bx, cz * b + bz);
                        // A vertex on an edge belongs to the highest column it touches
                        // (the first, in order, of equals).
                        if bx == 0 || bz == 0 || bx == b || bz == b {
                            let xs: &[i32] = match bx {
                                0 => &[cx - 1, cx],
                                x if x == b => &[cx, cx + 1],
                                _ => &[cx],
                            };
                            let zs: &[i32] = match bz {
                                0 => &[cz - 1, cz],
                                z if z == b => &[cz, cz + 1],
                                _ => &[cz],
                            };
                            let mut owner = None;
                            for &z in zs {
                                for &x in xs {
                                    if let Some(block) = self.get(x, z)
                                        && owner.is_none_or(|(d, _, _)| block.depth() > d)
                                    {
                                        owner = Some((block.depth(), x, z));
                                    }
                                }
                            }
                            if owner.is_some_and(|(_, x, z)| (x, z) != (cx, cz)) {
                                continue;
                            }
                        }
                        if !open(vx, vz) {
                            continue;
                        }
                        let wx = WEIGHTS[bx as usize];
                        let wz = WEIGHTS[bz as usize];
                        let mut sum = 0i64;
                        for r in 0..4 {
                            let row: i32 = (0..4).map(|q| wx[q] * stencil[r][q]).sum();
                            sum += i64::from(wz[r]) * i64::from(row);
                        }
                        let v = (sum + 8192).div_euclid(16384);
                        out[(vz * vertices + vx) as usize] =
                            v.clamp(i64::from(i16::MIN), i64::from(i16::MAX)) as i16;
                    }
                }
            }
        }
        // A placed ramp's ground (D160) is its own: the shape does not lift it.
        if let Some(ground) = self.ramp_ground() {
            for (o, &h) in out.iter_mut().zip(&ground.heights) {
                if h > f32::NEG_INFINITY {
                    *o = 0;
                }
            }
        }
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::map::blocks::Block;

    fn shaped(size: u32) -> Blocks {
        let mut blocks = Blocks::flat(size);
        let n = blocks.corners();
        blocks.shape = Some(vec![0; n * n]);
        blocks
    }

    fn set(blocks: &mut Blocks, i: i32, j: i32, v: i16) {
        let n = blocks.corners() as i32;
        blocks.shape.as_mut().unwrap()[(j * n + i) as usize] = v;
    }

    #[test]
    fn the_surface_passes_through_every_corner_and_is_smooth_between() {
        let mut blocks = shaped(128);
        // A hill: one corner up 2 m, its neighbours 1 m.
        set(&mut blocks, 20, 20, 200);
        for (i, j) in [(19, 20), (21, 20), (20, 19), (20, 21)] {
            set(&mut blocks, i, j, 100);
        }
        let s = blocks.surface_offsets().unwrap();
        let vertices = blocks.side as usize * 4 + 1;
        let at = |vx: usize, vz: usize| s[vz * vertices + vx];
        assert_eq!(at(80, 80), 200);
        assert_eq!(at(84, 80), 100);
        // Between corners, between their values; symmetric round the peak.
        assert!((100..200).contains(&at(82, 80)));
        assert_eq!(at(78, 80), at(82, 80));
        assert_eq!(at(80, 78), at(80, 82));
        // Far away, nothing.
        assert_eq!(at(10, 10), 0);
    }

    #[test]
    fn locked_corners_keep_their_level_and_the_shape_stays_within_its_level() {
        let mut blocks = shaped(128);
        // Water on one column, a plateau on another.
        blocks.set(
            10,
            10,
            Block {
                level: 1,
                kind: BlockKind::Shallow,
                ..Block::default()
            },
        );
        blocks.set(20, 10, Block::ground(2));
        for (i, j) in [(10, 10), (11, 11), (20, 10), (21, 11), (5, 5)] {
            set(&mut blocks, i, j, 300);
        }
        assert!(blocks.corner_locked(10, 10) && blocks.corner_locked(11, 11));
        assert!(
            !blocks.corner_locked(20, 10),
            "a cliff edge's corner is shared"
        );
        let stored = blocks.shape_normalised().unwrap();
        let n = blocks.corners();
        assert_eq!(stored[10 * n + 10], 0);
        assert_eq!(stored[11 * n + 11], 0);
        assert_eq!(stored[10 * n + 20], 300);
        assert_eq!(stored[5 * n + 5], 300);
        // Nothing of the plateau's shape inside the water.
        let s = blocks.surface_offsets().unwrap();
        let vertices = blocks.side as usize * 4 + 1;
        for vz in 41..44 {
            for vx in 41..44 {
                assert_eq!(s[vz * vertices + vx], 0);
            }
        }
    }

    #[test]
    fn the_simulation_reads_corners_bilinearly_in_whole_centimetres() {
        let n = 3;
        let cm = vec![0, 100, 0, 0, 0, 0, 0, 0, 0];
        assert_eq!(bilinear_cm(&cm, n, 4, 0), 100);
        assert_eq!(bilinear_cm(&cm, n, 2, 0), 50);
        assert_eq!(bilinear_cm(&cm, n, 2, 2), 25);
        assert_eq!(bilinear_cm(&cm, n, 3, 1), 56);
        assert_eq!(bilinear_cm(&cm, n, -5, 40), 0);
    }

    #[test]
    fn a_shape_survives_its_grid() {
        let mut blocks = shaped(128);
        set(&mut blocks, 3, 4, -600);
        set(&mut blocks, 7, 9, 451);
        let grid = encode(blocks.shape.as_ref().unwrap());
        assert_eq!(&decode(&grid, 128).unwrap(), blocks.shape.as_ref().unwrap());
        let file = grid.to_file(super::super::grid::Element::I16, 41, 41);
        assert_eq!(
            Grid::from_file(&file, super::super::grid::Element::I16, 41, 41).unwrap(),
            grid
        );
    }
}
