//! The sculpted ground (D122, D187, D190): one height offset at every cell corner
//! ([`SHAPE_STEP`]), in centimetres over the level, so hills, slopes and hollows shape the
//! ground within a level instead of stairs of cliffs (Warcraft III's split of cliff levels
//! and ground height, at four times its precision).
//!
//! `terrain/shape.grid` holds `(cells + 1)²` `i16` samples (halo included, row index z);
//! corner (`i`, `j`) stands at world (`-MAP_HALO + i`, `-MAP_HALO + j`), one per terrain
//! vertex. Absent means every corner at its level, so a map without one is exactly the map
//! of its blocks.
//!
//! - **Locked corners** stay at zero: any corner touching water, ice, a ramp or a void (a
//!   cell of those kinds round it), so banks, beds, ramps and ledges into a void keep their
//!   block heights. A corner on a cliff edge is shared by the top and the foot, so every
//!   drop stays its levels' height and every cliff keeps its lip.
//! - **The look** ([`Blocks::surface_offsets`]): the corners themselves, one per terrain
//!   vertex (at a corner per cell the Catmull-Rom between corners of D122 and D187 has
//!   nothing left to fill in), and a corner touching ground that takes no shape stays at
//!   its level, so the surface meets cliff edges, ramps and water flat across them.
//! - **The simulation** reads the shape only for building placement
//!   ([`bilinear_cm`], fixed point): a footprint's ground may vary by at most
//!   [`MAX_SHAPE_RELIEF_CM`]. Movement, sight and high ground keep to the levels.

use super::MAP_HALO;
use super::blocks::{BlockKind, Blocks, LEVEL_HEIGHT};
use super::grid::Grid;

/// Cells between neighbouring shape corners: one, a corner per cell corner (D190).
pub const SHAPE_STEP: u32 = 1;

/// How far a corner may lie over or under its level: two levels.
pub const SHAPE_RANGE_CM: i32 = 600;
/// The most a footprint's sculpted ground may vary for a building to stand on it (its
/// foundation fills the gap, D44).
pub const MAX_SHAPE_RELIEF_CM: i32 = 100;
/// Cells over which the editor's brushes sculpt a level at the steepest: four, as steep
/// as a ramp (about 37°).
pub const SHAPE_SLOPE_RUN: u32 = 4;
/// The steepest slope the editor's brushes sculpt between neighbouring corners: a level
/// per [`SHAPE_SLOPE_RUN`] cells, so a quarter of a level (75 cm) per [`SHAPE_STEP`].
pub const MAX_SHAPE_SLOPE_CM: i32 =
    (LEVEL_HEIGHT * 100.0) as i32 * SHAPE_STEP as i32 / SHAPE_SLOPE_RUN as i32;
/// Highest ground the map format holds, in centimetres ([`super::HEIGHT_MAX`]).
const TOP_CM: i32 = (super::HEIGHT_MAX * 100.0) as i32;

/// Corners per side of a map of `size` cells.
pub fn corners(size: u32) -> usize {
    ((size + 2 * MAP_HALO) / SHAPE_STEP + 1) as usize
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
/// corner), bilinear between the corners round it in fixed point: centimetres, halves
/// rounded up. What the simulation reads ([`MAX_SHAPE_RELIEF_CM`]).
pub fn bilinear_cm(cm: &[i16], corners: usize, vx: i64, vz: i64) -> i32 {
    let b = i64::from(SHAPE_STEP);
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
        (self.side / SHAPE_STEP) as usize + 1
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
        let b = SHAPE_STEP as i32;
        let n = self.side as i32;
        [(-1, -1), (0, -1), (-1, 0), (0, 0)]
            .into_iter()
            .map(move |(dx, dz)| (i * b + dx, j * b + dz))
            .filter(move |&(cx, cz)| cx >= 0 && cz >= 0 && cx < n && cz < n)
    }

    /// Whether corner (`i`, `j`) keeps to its level: it touches water, ice, a ramp or a
    /// void.
    pub fn corner_locked(&self, i: i32, j: i32) -> bool {
        self.corner_cells(i, j)
            .any(|(cx, cz)| !shapeable(self.kind(cx, cz)))
    }

    /// The highest level top round corner (`i`, `j`), centimetres.
    pub fn corner_top_cm(&self, i: i32, j: i32) -> i32 {
        self.corner_cells(i, j)
            .map(|(cx, cz)| i32::from(self.at(cx, cz).level) * (LEVEL_HEIGHT * 100.0) as i32)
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

    /// The sculpted offset of every terrain vertex (`(side + 1)²`, row index z), in
    /// centimetres: its corner's, as the map stores it, and zero where the vertex touches
    /// water, ice, a ramp or a void, or a placed ramp's ground. `None` without a shape.
    pub fn surface_offsets(&self) -> Option<Vec<i16>> {
        let cm = self.shape_normalised()?;
        if cm.iter().all(|&v| v == 0) {
            return None;
        }
        let _span = tracing::info_span!("shape_surface").entered();
        let vertices = self.side as usize + 1;
        // One corner per vertex: the stored shape is the surface (locked corners are
        // stored at zero).
        debug_assert_eq!(SHAPE_STEP, 1);
        debug_assert_eq!(cm.len(), vertices * vertices);
        let mut out = cm;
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
    fn the_surface_passes_through_every_corner() {
        let mut blocks = shaped(128);
        // A hill: one corner up 2 m, its neighbours 1.5 m.
        set(&mut blocks, 80, 80, 200);
        for (i, j) in [(79, 80), (81, 80), (80, 79), (80, 81)] {
            set(&mut blocks, i, j, 150);
        }
        let s = blocks.surface_offsets().unwrap();
        let vertices = blocks.side as usize + 1;
        let at = |vx: usize, vz: usize| s[vz * vertices + vx];
        assert_eq!(at(80, 80), 200);
        assert_eq!(at(81, 80), 150);
        assert_eq!(at(80, 79), 150);
        // Far away, nothing.
        assert_eq!(at(10, 10), 0);
    }

    #[test]
    fn locked_corners_keep_their_level_and_the_shape_stays_within_its_level() {
        let mut blocks = shaped(128);
        // Water on four cells, a plateau on four more.
        for (x, z) in [(40, 40), (41, 40), (40, 41), (41, 41)] {
            blocks.set(
                x,
                z,
                Block {
                    level: 1,
                    kind: BlockKind::Shallow,
                    ..Block::default()
                },
            );
            blocks.set(x + 40, z, Block::ground(2));
        }
        for (i, j) in [(40, 40), (41, 41), (42, 42), (80, 40), (82, 42), (10, 10)] {
            set(&mut blocks, i, j, 300);
        }
        assert!(blocks.corner_locked(40, 40) && blocks.corner_locked(42, 42));
        assert!(blocks.corner_locked(41, 41), "the water's middle");
        assert!(
            !blocks.corner_locked(80, 40),
            "a cliff edge's corner is shared"
        );
        let stored = blocks.shape_normalised().unwrap();
        let n = blocks.corners();
        assert_eq!(stored[40 * n + 40], 0);
        assert_eq!(stored[42 * n + 42], 0);
        assert_eq!(stored[40 * n + 80], 300);
        assert_eq!(stored[10 * n + 10], 300);
        // Nothing of the shape inside the water.
        let s = blocks.surface_offsets().unwrap();
        let vertices = blocks.side as usize + 1;
        for vz in 40..43 {
            for vx in 40..43 {
                assert_eq!(s[vz * vertices + vx], 0);
            }
        }
    }

    #[test]
    fn the_simulation_reads_the_corners_in_whole_centimetres() {
        let n = 3;
        let cm = vec![0, 100, 0, 0, -40, 0, 0, 0, 0];
        assert_eq!(bilinear_cm(&cm, n, 1, 0), 100);
        assert_eq!(bilinear_cm(&cm, n, 1, 1), -40);
        assert_eq!(bilinear_cm(&cm, n, 2, 2), 0);
        // Off the map, the nearest corner.
        assert_eq!(bilinear_cm(&cm, n, 1, -5), 100);
        assert_eq!(bilinear_cm(&cm, n, -5, 40), 0);
    }

    #[test]
    fn a_shape_survives_its_grid() {
        let mut blocks = shaped(128);
        set(&mut blocks, 3, 4, -600);
        set(&mut blocks, 7, 9, 451);
        let grid = encode(blocks.shape.as_ref().unwrap());
        assert_eq!(&decode(&grid, 128).unwrap(), blocks.shape.as_ref().unwrap());
        let n = blocks.corners() as u32;
        let file = grid.to_file(super::super::grid::Element::I16, n, n);
        assert_eq!(
            Grid::from_file(&file, super::super::grid::Element::I16, n, n).unwrap(),
            grid
        );
    }
}
