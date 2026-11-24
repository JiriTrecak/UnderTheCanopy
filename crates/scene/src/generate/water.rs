//! The water's ground: water levelled where shallow meets deep and reaching in under its
//! banks ([`level_water`]), and the soft banks (D196, [`soft_banks`]) where a lake's or
//! river's curve divides water from ground with a step lower than a wall.

use super::cells::{Cells, Heights};
use super::{WALL_STEP, steep};
use canopy_content::map::blocks::BlockKind;
use canopy_content::map::{MAP_HALO, TerrainData, grid::Grid};
use glam::Vec2;

/// The water as the blocks made it, levelled: shallow and deep water side by side lie at one
/// level (the higher), and the surface reaches in under the banks round it, where the ground
/// hides it, so it meets every wall and bank without a gap.
pub(super) fn level_water(terrain: &mut TerrainData) {
    let side = terrain.vertices() as usize;
    let read = |b: &[u8], i: usize| {
        f32::from_le_bytes([b[i * 4], b[i * 4 + 1], b[i * 4 + 2], b[i * 4 + 3]])
    };
    let n = side * side;
    let ground: Vec<f32> = (0..n).map(|i| read(&terrain.heights.0, i)).collect();
    let mut water: Vec<f32> = (0..n).map(|i| read(&terrain.water_heights.0, i)).collect();
    let wet: Vec<bool> = (0..n).map(|i| water[i] > ground[i] + 0.05).collect();
    // A river's surface slopes along it (D191): its vertices keep their own level.
    let span = side - 1;
    let flowing: Vec<bool> =
        if terrain.curves.rivers.is_empty() || terrain.water_flow.0.len() != span * span * 4 {
            vec![false; n]
        } else {
            let still = |cx: usize, cz: usize| {
                let k = (cz.min(span - 1) * span + cx.min(span - 1)) * 4;
                terrain.water_flow.0[k..k + 3] == [128, 128, 0]
            };
            (0..n)
                .map(|i| {
                    let (x, z) = (i % side, i / side);
                    let (x0, z0) = (x.saturating_sub(1), z.saturating_sub(1));
                    !(still(x0, z0) && still(x, z0) && still(x0, z) && still(x, z))
                })
                .collect()
        };
    let neighbours = |i: usize| {
        let (x, z) = ((i % side) as i32, (i / side) as i32);
        [
            (1i32, 0i32),
            (-1, 0),
            (0, 1),
            (0, -1),
            (1, 1),
            (-1, -1),
            (1, -1),
            (-1, 1),
        ]
        .into_iter()
        .filter_map(move |(dx, dz)| {
            let (nx, nz) = (x + dx, z + dz);
            (nx >= 0 && nz >= 0 && nx < side as i32 && nz < side as i32)
                .then(|| nz as usize * side + nx as usize)
        })
    };
    for _ in 0..4 {
        let prev = water.clone();
        for i in (0..n).filter(|&i| wet[i] && !flowing[i]) {
            for j in neighbours(i).take(4) {
                if wet[j] && prev[j] > water[i] && prev[j] - water[i] < 0.5 {
                    water[i] = prev[j];
                }
            }
        }
    }
    // Only under ground clearly above the level, which hides it: over ground at or
    // near the level a raised vertex lifted whole cells of surface over the bank in
    // cell steps. The renderer lays its surface on the water's plane from the wet
    // vertices anyway (`canopy_render::water::medium`); there the ground's own
    // meeting with that plane is the waterline.
    for _ in 0..2 {
        let prev = water.clone();
        for i in (0..n).filter(|&i| !wet[i]) {
            if let Some(level) = neighbours(i)
                .filter(|&j| prev[j] > ground[j] + 0.05 || wet[j])
                .map(|j| prev[j])
                .reduce(f32::max)
                && level > water[i]
                && ground[i] > level + 0.3
            {
                water[i] = level;
            }
        }
    }
    terrain.water_heights = Grid(water.iter().flat_map(|v| v.to_le_bytes()).collect());
}

/// How steeply a soft bank falls at its curve at the most, metres per metre, and how far
/// either side of the curve it keeps one slope: past every vertex of the triangles the
/// curve crosses (a cell's diagonal), so the drawn ground, linear between its vertices,
/// crosses its anchor (a shore's water surface) where the curve runs, not where the cells
/// end. Gentler where the step is lower; beyond, the high side levels off and the low side
/// falls on at the steepest slope.
const BANK_SLOPE: f32 = 0.5;

const BANK_LINEAR: f32 = 1.5;

/// How far either side of a curve its bank may reach, metres.
const BANK_REACH: f32 = 4.0;

/// How far either side of a curve the cells are read to tell its sides apart: past the half
/// metre the cells may lie off the curve (D191).
const BANK_SIDE: f32 = 1.0;

/// How far either side of a curve the ground is read for the heights its bank runs between:
/// past the metre the vertex rule gives the higher side (D191), short of the next step.
const BANK_READ: [f32; 3] = [1.5, 2.0, 2.5];

/// How far past a step's two heights a vertex's ground may lie and still be part of it.
const BANK_PART: f32 = 0.05;

/// A point of a soft step: on the curve, the way to its low side, the height the drawn
/// ground passes through on the curve (a shore's water surface; halfway between two beds),
/// and the heights either side.
#[derive(Clone, Copy)]
struct BankSample {
    pub(super) p: Vec2,
    down: Vec2,
    anchor: f32,
    low: f32,
    high: f32,
}

/// The soft banks (D196): where a lake's or river's curve divides water from walkable ground,
/// or shallower water from deeper, with a step lower than a wall, the drawn ground falls
/// across the step along the curve itself, at [`BANK_SLOPE`] through it, instead of along
/// the cells' edges: a shore crosses the water's surface on the curve, a shelf's edge in a
/// lake runs where its outline does. Per terrain vertex the metres it moves (`None` where
/// nothing moves), over the sculpted shape (`sculpt`); the simulation's ground is the cells'
/// as before, and these join the sculpted shape units and scenery stand on.
///
/// Every outline's curve and every river's two edges are candidates; a stretch counts where
/// the cells differ either side of it (so an outline buried under another counts nowhere),
/// neither side is closed, and one side is water: steps a wall ([`WALL_STEP`]) or more keep
/// their walls and their rock.
pub(super) fn soft_banks(
    terrain: &canopy_content::map::TerrainData,
    cells: &Cells,
    sculpt: Option<&[i16]>,
) -> Option<Vec<f32>> {
    if cells.curves.is_empty() {
        return None;
    }
    let _span = tracing::info_span!("soft_banks").entered();
    let side = terrain.vertices() as usize;
    // The ground as drawn: the sculpted shape (D122) over the cells' heights, so a step the
    // shape smooths away is none, and one it makes is.
    let drawn: Option<Vec<u8>> = sculpt.map(|offsets| {
        terrain
            .heights
            .0
            .chunks_exact(4)
            .zip(offsets)
            .flat_map(|(b, &cm)| {
                (f32::from_le_bytes([b[0], b[1], b[2], b[3]]) + f32::from(cm) / 100.0).to_le_bytes()
            })
            .collect()
    });
    let heights = Heights {
        bytes: drawn.as_deref().unwrap_or(&terrain.heights.0),
        side,
    };
    let water = Heights {
        bytes: &terrain.water_heights.0,
        side,
    };
    let kind = |p: Vec2| cells.at(p.x, p.y).map(|i| cells.kind[i]);
    let mut banks: Vec<BankSample> = Vec::new();
    // A point `p` of a curve running across `normal`.
    let mut consider = |p: Vec2, normal: Vec2| {
        let (Some(a), Some(b)) = (kind(p + normal * BANK_SIDE), kind(p - normal * BANK_SIDE))
        else {
            return;
        };
        if a.closed() || b.closed() || !(a.water() || b.water()) {
            return;
        }
        // A waterfall's banks: the water's own sheet falls there, no bank is laid.
        if cells
            .falls
            .iter()
            .any(|&(f, half)| (f - p).length() < half + BANK_REACH)
        {
            return;
        }
        // No step across it here (a curve under another, a lake's outline inside a shelf
        // laid over it): nothing to follow.
        let (pa, pb) = (p + normal * BANK_SIDE, p - normal * BANK_SIDE);
        if a == b && (heights.at(pa.x, pa.y) - heights.at(pb.x, pb.y)).abs() < 0.05 {
            return;
        }
        // Each side's ground a little way out: the higher side's highest, the lower's
        // lowest, and the water's highest surface.
        let read = |way: Vec2| {
            let (mut lo, mut hi, mut surface) = (f32::MAX, f32::MIN, f32::MIN);
            for d in BANK_READ {
                let q = p + way * d;
                let (h, w) = (heights.at(q.x, q.y), water.at(q.x, q.y));
                lo = lo.min(h);
                hi = hi.max(h);
                if w > h + 0.05 {
                    surface = surface.max(w);
                }
            }
            (lo, hi, surface)
        };
        let (on_a, on_b) = (read(normal), read(-normal));
        let (down, low, high) = if on_a.0 < on_b.0 {
            (normal, on_a.0, on_b.1)
        } else {
            (-normal, on_b.0, on_a.1)
        };
        if high - low < 0.05 || steep(high - low, WALL_STEP) {
            return;
        }
        let anchor = if a.water() && b.water() {
            (high + low) * 0.5
        } else {
            // A shore: through the water's surface, which must lie between the two.
            let surface = on_a.2.max(on_b.2);
            if surface <= low || surface >= high {
                return;
            }
            surface
        };
        banks.push(BankSample {
            p,
            down,
            anchor,
            low,
            high,
        });
    };
    for &(p, tangent) in &cells.curves {
        consider(p, tangent.perp());
    }
    if banks.is_empty() {
        return None;
    }
    // Each vertex near a bank takes the nearest bank point whose step it is part of (its
    // ground between the step's two heights: an islet's top never takes the edge of a shelf
    // beside it); never one beside a ramp or a slope, whose ground has its own rules.
    let halo = MAP_HALO as f32;
    let mut nearest: Vec<(f32, usize)> = vec![(f32::MAX, usize::MAX); side * side];
    let reach = BANK_REACH.ceil() as i64;
    for (k, s) in banks.iter().enumerate() {
        let (cx, cz) = ((s.p.x + halo).round() as i64, (s.p.y + halo).round() as i64);
        for z in (cz - reach).max(0)..=(cz + reach).min(side as i64 - 1) {
            for x in (cx - reach).max(0)..=(cx + reach).min(side as i64 - 1) {
                let at = Vec2::new(x as f32 - halo, z as f32 - halo);
                let d = (at - s.p).length_squared();
                let i = z as usize * side + x as usize;
                let own = heights.vertex(x as usize, z as usize);
                let part = own >= s.low - BANK_PART && own <= s.high + BANK_PART;
                if part && d < nearest[i].0 && d <= BANK_REACH * BANK_REACH {
                    nearest[i] = (d, k);
                }
            }
        }
    }
    let mut moved = vec![0.0f32; side * side];
    let mut any = false;
    for (i, &(_, k)) in nearest.iter().enumerate() {
        let Some(s) = banks.get(k) else { continue };
        let (vx, vz) = (i % side, i / side);
        if cells.by_sloped(vx, vz) || cells.by(vx, vz, |k| k == BlockKind::Void) {
            continue;
        }
        let own = heights.vertex(vx, vz);
        let at = Vec2::new(vx as f32 - halo, vz as f32 - halo);
        // How far down the step from the curve (negative on its high side).
        let down = (at - s.p).dot(s.down);
        // Ground on the wrong side of the curve further than the cells ever put it (the
        // metre and a half of D191's vertex rule) stands there for another reason (a
        // sculpted bar): it keeps its height.
        if (down > BANK_LINEAR && own > s.anchor) || (down < -BANK_LINEAR && own < s.anchor) {
            continue;
        }
        // The bank between the two heights, through the anchor on the curve; a vertex
        // already lower than the bank on the high side or higher on the low side keeps to
        // its own side of it, so the bank meets the ground round it without a step.
        let (low, high) = if own > s.anchor {
            (s.low, own)
        } else {
            (own, s.high)
        };
        let k = BANK_SLOPE
            .min((s.high - s.anchor) / BANK_LINEAR)
            .min((s.anchor - s.low) / BANK_LINEAR);
        let profile = if down <= BANK_LINEAR {
            s.anchor - k * down
        } else {
            s.anchor - k * BANK_LINEAR - BANK_SLOPE * (down - BANK_LINEAR)
        };
        let h = profile.clamp(low.min(high), high.max(low));
        if (h - own).abs() > 0.005 {
            moved[i] = h - own;
            any = true;
        }
    }
    any.then_some(moved)
}
