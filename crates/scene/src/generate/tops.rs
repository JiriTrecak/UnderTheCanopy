//! A rock kit's walls' tops (D193): the ground as it stood before the walls sank it, drawn
//! cell by cell as the walls' tops ([`ground_tops`]).

use super::sink::SteepCell;
use super::steep;
use canopy_content::map::{MAP_HALO, grid::Grid};
use canopy_render::terrain::{CapVertex, WallCaps};

/// How many cells out from a rock kit's steep cells its tops follow the disturbed ground.
const TOP_REACH: usize = 6;

/// The most a cell's ground may rise across it to take a top where no wall of the kit falls
/// through it (a ramp's edge at its foot does; a cell another wall falls through does not).
const TOP_STEEPEST: f32 = 1.0;

/// A rock kit's walls' tops (D193): the ground as it stood before the walls sank it
/// (`standing`; `heights` are the sunk ones), cell by cell of the ground's own grid, drawn as
/// walls' tops are (`caps`), at exactly the height it stood (where it meets ground nothing
/// moved, the two are one surface). Every vertex has one height, so no corner cracks or gaps:
///
/// - a steep cell's high corners stand as they stood; its low corners beside one (on the
///   wall's face line) rise to that ground's height, the lower where two meet (a ramp's
///   head); its other low corners (past a diagonal wall's face) stay down, and the triangle
///   holding one is not drawn, so the top ends exactly on the face line;
/// - every other cell the sinking disturbed beside those walls, past their ends and round
///   their corners, stands as it stood.
///
/// So no dent shows where the kit's lip slabs are not drawn (they are the ground there), and
/// a wall's end runs out into the ground over the cell past it.
pub(super) fn ground_tops(
    caps: &mut WallCaps,
    standing: &[f32],
    heights: &Grid,
    levels: &[u8],
    side: usize,
    cells: &[SteepCell],
    rocky: &[bool],
) {
    let span = side - 1;
    let read = |b: &[u8], i: usize| {
        f32::from_le_bytes([b[i * 4], b[i * 4 + 1], b[i * 4 + 2], b[i * 4 + 3]])
    };
    let corners_of = |x: usize, z: usize| {
        [(x, z), (x + 1, z), (x + 1, z + 1), (x, z + 1)]
            .map(|(cx, cz)| cz.min(side - 1) * side + cx.min(side - 1))
    };
    // Per vertex: the height a low corner on a face line rises to, and which low corners
    // stay down; per cell: whether a wall falls through it, and whether it is the kit's.
    let mut raised = vec![f32::INFINITY; side * side];
    let mut down = vec![false; side * side];
    let mut wall = vec![false; span * span];
    let mut own = vec![false; span * span];
    for (&((x, z), step), &rocky) in cells.iter().zip(rocky) {
        if x >= span || z >= span {
            continue;
        }
        wall[z * span + x] = true;
        if !rocky {
            continue;
        }
        own[z * span + x] = true;
        let corners = corners_of(x, z);
        let lowest = corners
            .iter()
            .map(|&i| read(levels, i))
            .fold(f32::MAX, f32::min);
        let high = |i: usize| steep(read(levels, i) - lowest, step);
        for k in 0..4 {
            let i = corners[k];
            if high(i) {
                continue;
            }
            let beside = [corners[(k + 1) % 4], corners[(k + 3) % 4]]
                .into_iter()
                .filter(|&n| high(n))
                .map(|n| standing[n])
                .fold(f32::INFINITY, f32::min);
            if beside.is_finite() {
                raised[i] = raised[i].min(beside);
            } else {
                down[i] = true;
            }
        }
    }
    let halo = MAP_HALO as f32;
    let disturbed = |cx: usize, cz: usize| {
        [(cx, cz), (cx + 1, cz), (cx, cz + 1), (cx + 1, cz + 1)]
            .iter()
            .any(|&(vx, vz)| {
                let i = vz * side + vx;
                standing[i] - read(&heights.0, i) > 0.01
            })
    };
    // Out from the kit's steep cells through the ground their sinking disturbed, a few
    // cells at most (ground eased for its own steepness further off stays eased).
    let mut reach = vec![u8::MAX; span * span];
    let mut queue: std::collections::VecDeque<(usize, usize)> = std::collections::VecDeque::new();
    for (&((x, z), _), &rocky) in cells.iter().zip(rocky) {
        if rocky && x < span && z < span && reach[z * span + x] != 0 {
            reach[z * span + x] = 0;
            queue.push_back((x, z));
        }
    }
    let mut order: Vec<(usize, usize)> = Vec::new();
    while let Some((x, z)) = queue.pop_front() {
        order.push((x, z));
        let depth = reach[z * span + x];
        if depth as usize >= TOP_REACH {
            continue;
        }
        for nz in z.saturating_sub(1)..=(z + 1).min(span - 1) {
            for nx in x.saturating_sub(1)..=(x + 1).min(span - 1) {
                let n = nz * span + nx;
                if reach[n] != u8::MAX || (wall[n] && !own[n]) || !disturbed(nx, nz) {
                    continue;
                }
                reach[n] = depth + 1;
                queue.push_back((nx, nz));
            }
        }
    }
    {
        {
            for (cx, cz) in order {
                let cell = cz * span + cx;
                // In the ground's own order: (x, z), (x + 1, z), (x, z + 1), (x + 1, z + 1).
                let corners = [(cx, cz), (cx + 1, cz), (cx, cz + 1), (cx + 1, cz + 1)]
                    .map(|(vx, vz)| (vx, vz, vz * side + vx));
                // A corner's height, or none where it stays down (the kit's own cells only).
                let top = |i: usize| {
                    if raised[i].is_finite() {
                        Some(raised[i])
                    } else if own[cell] && down[i] && !raised[i].is_finite() {
                        None
                    } else {
                        Some(standing[i])
                    }
                };
                let tops = corners.map(|(_, _, i)| top(i));
                if !own[cell] {
                    let (low, high) = tops
                        .iter()
                        .flatten()
                        .fold((f32::MAX, f32::MIN), |(l, h), &t| (l.min(t), h.max(t)));
                    if high - low > TOP_STEEPEST {
                        continue;
                    }
                }
                let missing: Vec<usize> = (0..4).filter(|&k| tops[k].is_none()).collect();
                // All four: the ground's own split; one down: the triangle of the other three.
                let triangles: &[[usize; 3]] = match missing.as_slice() {
                    [] => &[[0, 2, 1], [1, 2, 3]],
                    [0] => &[[1, 2, 3]],
                    [1] => &[[0, 2, 3]],
                    [2] => &[[0, 3, 1]],
                    [3] => &[[0, 2, 1]],
                    _ => &[],
                };
                if triangles.is_empty() {
                    continue;
                }
                let first = caps.vertices.len() as u32;
                for (k, (vx, vz, _)) in corners.into_iter().enumerate() {
                    let (wx, wz) = (vx as f32 - halo, vz as f32 - halo);
                    caps.vertices.push(CapVertex {
                        position: [wx, tops[k].unwrap_or(0.0), wz],
                        sample: [wx, wz],
                    });
                }
                for t in triangles {
                    caps.indices.extend(t.iter().map(|&k| first + k as u32));
                }
            }
        }
    }
}
