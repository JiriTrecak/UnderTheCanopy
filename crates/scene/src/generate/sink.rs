//! How the drawn ground sinks and eases round the walls (the look only; the simulation keeps
//! the blocks' ground): the voids into the abyss ([`abyss`]), ramps' low sides sloping
//! ([`soften_ramp_sides`]), the drop one cell in behind every wall ([`behind_walls`]), and
//! the ground no wall stands on never sheer ([`ease_bare_ground`]).

use super::cells::Cells;
use super::{RAMP_STEP, STEEPEST_GROUND, steep};
use canopy_content::map::blocks::Blocks;
use canopy_content::map::{TerrainData, grid::Grid};
use canopy_render::environment::BlockLook;
use glam::Vec2;

/// How far under the plateau the ground stays where three heights meet at a wall's top
/// corner (a T): a touch under the lower wall's rock.
const UNDER_ROCK: f32 = 0.06;

/// A cell a wall crosses (x, z in the terrain's grid) and the drop that made it a wall.
pub(super) type SteepCell = ((usize, usize), f32);

/// The drop moves one cell inward behind every wall (the look only): each steep cell's
/// high corners sink to its low corners' height, so the ground slopes down only in the
/// cell behind, under the wall's top, and no triangle of the ground (whichever way its
/// cell is split) reaches out past the cells' edge in front of the wall (D125). `levels`
/// tells high corners from low ones; the drawn heights `heights` sink. The water keeps
/// its level (D141): where the ground sinks under it, its surface reaches on in under
/// the wall's top, which hides it, so it meets the wall with no gap.
///
/// The sheet falls from the ground round each sunk corner, which stands no higher than the
/// wall's top there (the corner's own height before it sank, D159): where the ground rises
/// inland faster than the wall's top (a tilted or sculpted plateau, a hill's end), the
/// sheet would stand up past the rock before it. Ground of a higher level beside it is
/// another wall's. Returns how far that lowered each vertex, and which vertices are a
/// wall's (its steep cell's corners and the ground bounding its sheet).
pub(super) fn behind_walls(
    heights: &mut Grid,
    levels: &[u8],
    side: usize,
    cells: &[SteepCell],
) -> (Vec<f32>, Vec<bool>) {
    let read = |b: &[u8], i: usize| {
        f32::from_le_bytes([b[i * 4], b[i * 4 + 1], b[i * 4 + 2], b[i * 4 + 3]])
    };
    let drawn: Vec<f32> = (0..side * side).map(|i| read(&heights.0, i)).collect();
    let mut sunk = drawn.clone();
    let mut walled = vec![false; side * side];
    // Each top corner a wall sinks to its floor: the corner, its floor, its level, the
    // least drop of its wall, the wall's top there, and the way in from the drop.
    struct Sink {
        i: usize,
        floor: f32,
        level: f32,
        step: f32,
        top: f32,
        inward: (i32, i32),
    }
    let mut sinks: Vec<Sink> = Vec::new();
    for &((x, z), step) in cells {
        let corners = [(x, z), (x + 1, z), (x + 1, z + 1), (x, z + 1)]
            .map(|(cx, cz)| cz.min(side - 1) * side + cx.min(side - 1));
        let lowest = corners
            .iter()
            .map(|&i| read(levels, i))
            .fold(f32::MAX, f32::min);
        let highest = corners
            .iter()
            .map(|&i| read(levels, i))
            .fold(f32::MIN, f32::max);
        let high = |i: usize| steep(read(levels, i) - lowest, step);
        let floor = corners
            .iter()
            .filter(|&&i| !high(i))
            .map(|&i| drawn[i])
            .fold(f32::MIN, f32::max);
        // The wall's top over this cell at a level: no higher than its lowest top corner
        // of that level (its cap runs between the edges' high corners).
        let top = |level: f32| {
            corners
                .iter()
                .filter(|&&i| high(i) && !steep((read(levels, i) - level).abs(), step))
                .map(|&i| drawn[i])
                .fold(f32::MAX, f32::min)
        };
        // The way in from the drop: from the low corners to the high ones, to the
        // nearest of the eight directions.
        let at = |i: usize| Vec2::new((i % side) as f32, (i / side) as f32);
        let (mut highs, mut lows) = (Vec2::ZERO, Vec2::ZERO);
        let (mut nh, mut nl) = (0.0, 0.0);
        for &i in &corners {
            if high(i) {
                highs += at(i);
                nh += 1.0;
            } else {
                lows += at(i);
                nl += 1.0;
            }
        }
        let way = (highs / f32::max(nh, 1.0) - lows / f32::max(nl, 1.0)).normalize_or_zero();
        let snap = |v: f32| {
            if v > 0.38 {
                1
            } else if v < -0.38 {
                -1
            } else {
                0
            }
        };
        let inward = (snap(way.x), snap(way.y));
        for &i in &corners {
            walled[i] = true;
        }
        for k in 0..4 {
            let i = corners[k];
            if !high(i) {
                continue;
            }
            // Where three heights meet (a T), a middle corner with no drop beside it
            // is the ground at the higher wall's foot, not a wall's top: it stays, a
            // touch under the lower wall's rock.
            let level = read(levels, i);
            let dropping = [corners[(k + 1) % 4], corners[(k + 3) % 4]]
                .iter()
                .any(|&n| steep(level - read(levels, n), step));
            if level > highest - step || dropping {
                sinks.push(Sink {
                    i,
                    floor,
                    level,
                    step,
                    top: top(level),
                    inward,
                });
            } else {
                sunk[i] = sunk[i].min(drawn[i] - UNDER_ROCK);
            }
        }
    }
    // The sheet falls a cell further in than the steep cell, behind the pieces' feet
    // however far back they stand: the ground of its own level a cell in from each top
    // corner of a wall along the cells sinks with it.
    let mut sinking = vec![false; side * side];
    for s in &sinks {
        sinking[s.i] = true;
    }
    let mut deeper: Vec<Sink> = Vec::new();
    for s in &sinks {
        let (cx, cz) = ((s.i % side) as i32, (s.i / side) as i32);
        // Along the cells only: along a diagonal the steep cell already reaches a diagonal
        // back.
        let steps: &[(i32, i32)] = match s.inward {
            (dx, 0) if dx != 0 => &[(dx, 0)][..],
            (0, dz) if dz != 0 => &[(0, dz)][..],
            _ => &[],
        };
        for &(dx, dz) in steps {
            let (x, z) = (cx + dx, cz + dz);
            if x < 0 || z < 0 || x >= side as i32 || z >= side as i32 {
                continue;
            }
            let n = z as usize * side + x as usize;
            // Only the plateau's own ground, at its very level: never into a hill's flank.
            if !sinking[n] && (read(levels, n) - s.level).abs() < 0.05 {
                sinking[n] = true;
                deeper.push(Sink { i: n, ..*s });
            }
        }
    }
    sinks.extend(deeper);
    // A floor never lies under lower ground beside it that is no wall's (a hill beside a
    // wall's end): the sheet's side would stand open towards that ground.
    let mut floor = vec![f32::INFINITY; side * side];
    for s in &sinks {
        floor[s.i] = floor[s.i].min(s.floor);
    }
    for s in &sinks {
        let (cx, cz) = (s.i % side, s.i / side);
        for nz in cz.saturating_sub(1)..=(cz + 1).min(side - 1) {
            for nx in cx.saturating_sub(1)..=(cx + 1).min(side - 1) {
                let n = nz * side + nx;
                if !sinking[n] && steep(s.level - read(levels, n), s.step) {
                    floor[s.i] = floor[s.i].max(drawn[n]);
                }
            }
        }
    }
    let mut limit = vec![f32::INFINITY; side * side];
    let mut bound = vec![f32::NEG_INFINITY; side * side];
    for s in &sinks {
        let (cx, cz) = (s.i % side, s.i / side);
        sunk[s.i] = sunk[s.i].min(floor[s.i].min(drawn[s.i]));
        // The ground round it on its own level bounds the sheet: no higher than the wall's
        // top beside it (the highest of the tops round it, so a ramp's side keeps its fall).
        for nz in cz.saturating_sub(1)..=(cz + 1).min(side - 1) {
            for nx in cx.saturating_sub(1)..=(cx + 1).min(side - 1) {
                let n = nz * side + nx;
                walled[n] = true;
                if !sinking[n] && !steep(read(levels, n) - s.level, s.step) {
                    bound[n] = bound[n].max(drawn[s.i].min(s.top));
                }
            }
        }
    }
    for (l, b) in limit.iter_mut().zip(&bound) {
        if *b > f32::NEG_INFINITY {
            *l = *b;
        }
    }
    let lowered = sunk
        .iter_mut()
        .zip(&limit)
        .map(|(h, &l)| {
            let by = (*h - l).max(0.0);
            *h -= by;
            by
        })
        .collect();
    *heights = Grid(sunk.iter().flat_map(|v| v.to_le_bytes()).collect());
    (lowered, walled)
}

/// Eases the drawn ground (the look only) no wall stands on (`walled`: its steep cells and
/// sheets, and the voids, stay as they are) wherever it rises more than
/// [`STEEPEST_GROUND`] across a cell edge, as where a hill's flank and a sculpted tilt
/// steepen together: a free vertex beside a fixed one comes to within that of it, two free
/// ones meet halfway. Returns how far each vertex moved.
pub(super) fn ease_bare_ground(heights: &mut Grid, walled: &[bool], side: usize) -> Vec<f32> {
    let _span = tracing::info_span!("blocks_ease_ground").entered();
    let start: Vec<f32> = heights
        .0
        .chunks_exact(4)
        .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        .collect();
    let mut h = start.clone();
    // Each pass settles every edge in a fixed order; a change reaches a cell or two a pass.
    for _ in 0..64 {
        let mut moved = false;
        for i in 0..side * side {
            let (x, z) = (i % side, i / side);
            for j in [
                (x + 1 < side).then(|| i + 1),
                (z + 1 < side).then(|| i + side),
            ]
            .into_iter()
            .flatten()
            {
                let excess = (h[i] - h[j]).abs() - STEEPEST_GROUND;
                if excess <= 1e-4 || (walled[i] && walled[j]) {
                    continue;
                }
                let (high, low) = if h[i] > h[j] { (i, j) } else { (j, i) };
                let (down, up) = match (walled[high], walled[low]) {
                    (true, _) => (0.0, excess),
                    (_, true) => (excess, 0.0),
                    _ => (excess * 0.5, excess * 0.5),
                };
                h[high] -= down;
                h[low] += up;
                moved = true;
            }
        }
        if !moved {
            break;
        }
    }
    *heights = Grid(h.iter().flat_map(|v| v.to_le_bytes()).collect());
    h.iter().zip(&start).map(|(a, b)| a - b).collect()
}

/// Beside a ramp, where the drop is too low for a wall, the ground slopes instead of
/// stepping cell by cell down a diagonal side (the look only).
pub(super) fn soften_ramp_sides(terrain: &mut TerrainData, cells: &Cells) {
    let side = terrain.vertices() as usize;
    let read = |bytes: &[u8], i: usize| {
        f32::from_le_bytes([
            bytes[i * 4],
            bytes[i * 4 + 1],
            bytes[i * 4 + 2],
            bytes[i * 4 + 3],
        ])
    };
    let src: Vec<f32> = (0..side * side)
        .map(|i| read(&terrain.heights.0, i))
        .collect();
    let soft: Vec<bool> = (0..side * side)
        .map(|i| {
            let (vx, vz) = (i % side, i / side);
            if !cells.by_ramp(vx, vz)
                && !(vx > 0 && cells.by_ramp(vx - 1, vz))
                && !(vz > 0 && cells.by_ramp(vx, vz - 1))
                && !cells.by_ramp(vx + 1, vz)
                && !cells.by_ramp(vx, vz + 1)
            {
                return false;
            }
            let mut most = 0.0f32;
            for z in vz.saturating_sub(1)..=(vz + 1).min(side - 1) {
                for x in vx.saturating_sub(1)..=(vx + 1).min(side - 1) {
                    most = most.max((src[z * side + x] - src[i]).abs());
                }
            }
            most > 0.01 && most < RAMP_STEP
        })
        .collect();
    let mut h = src;
    for _ in 0..2 {
        let prev = h.clone();
        for i in (0..side * side).filter(|&i| soft[i]) {
            let (vx, vz) = (i % side, i / side);
            let (mut sum, mut n) = (0.0, 0.0);
            for z in vz.saturating_sub(1)..=(vz + 1).min(side - 1) {
                for x in vx.saturating_sub(1)..=(vx + 1).min(side - 1) {
                    sum += prev[z * side + x];
                    n += 1.0;
                }
            }
            h[i] = sum / n;
        }
    }
    terrain.heights = Grid(h.iter().flat_map(|v| v.to_le_bytes()).collect());
}

/// The voids fall away (the look only: the simulation keeps the void's low ground): every
/// vertex inside one sinks to the abyss's floor under the rim of its nearest ledge, so the
/// ledges' faces drop into it ([`cliffs`]) and `scene_out` fades all of it into the
/// abyss's colour.
pub(super) fn abyss(
    terrain: &mut canopy_content::map::TerrainData,
    blocks: &Blocks,
    recipe: &BlockLook,
) {
    let heights: Vec<f32> = terrain
        .heights
        .0
        .chunks_exact(4)
        .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        .collect();
    let Some(abyss) = blocks.abyss(&heights) else {
        return;
    };
    let mut bytes = std::mem::take(&mut terrain.heights.0);
    let mut water = std::mem::take(&mut terrain.water_heights.0);
    for (i, &state) in abyss.state.iter().enumerate() {
        if state == canopy_content::map::blocks::Abyss::INSIDE {
            let h = abyss.rim[i] - recipe.abyss.depth;
            bytes[i * 4..i * 4 + 4].copy_from_slice(&h.to_le_bytes());
            // Dry: the water's surface stays under the sunken floor.
            let w = f32::from_le_bytes([
                water[i * 4],
                water[i * 4 + 1],
                water[i * 4 + 2],
                water[i * 4 + 3],
            ])
            .min(h - 1.0);
            water[i * 4..i * 4 + 4].copy_from_slice(&w.to_le_bytes());
        }
    }
    terrain.heights = Grid(bytes);
    terrain.water_heights = Grid(water);
}
