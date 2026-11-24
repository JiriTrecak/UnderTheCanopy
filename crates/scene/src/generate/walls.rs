//! The walls (D125, D159): contours of every steep drop between levels as segments
//! ([`contours`]), mitred where they meet ([`mitre`]), tails where a kit wall's drop gives
//! out ([`tails`]), each wall's sheet and top ([`wall`]), and the rock kits laid along them
//! ([`cliffs`]).

use super::cells::{Cells, Heights};
use super::sink::SteepCell;
use super::{RAMP_STEP, SLOPE_STEP, TAIL_END, TAIL_FALL, WALL_STEP, kit, steep};
use canopy_content::map::blocks::BlockKind;
use canopy_content::map::{MAP_HALO, grid::Grid};
use canopy_render::dressing::{CliffMesh, CliffVertex};
use canopy_render::environment::{BlockLook, CliffLook};
use canopy_render::terrain::rocks::RockLayout;
use canopy_render::terrain::{CapVertex, WallCaps};
use glam::{Vec2, Vec3};

/// What [`cliffs`] makes.
#[derive(Default)]
pub(super) struct Walls {
    /// The walls' sheets, one mesh per wall look.
    pub(super) meshes: Vec<CliffMesh>,
    /// The clean walls' tops (a rock kit's wall's top is the ground's own, [`super::tops`]).
    pub(super) caps: WallCaps,
    /// The cells the walls cross, with the drop that made each a wall.
    pub(super) steep: Vec<SteepCell>,
    /// Whether each of `steep` is a rock kit's.
    pub(super) rocky: Vec<bool>,
    /// The kits' rocks along the walls.
    pub(super) rocks: Option<RockLayout>,
    /// Per terrain cell, how high the top of the rock before its ground stands (−∞: none):
    /// what the tests check no sheer ground shows above.
    #[cfg(test)]
    pub(super) rock: Vec<f32>,
}

/// Marks the cells whose ground a wall's rock stands before (D159), with how high the
/// rock's top stands there: from its face back over its steep cell and the cells the
/// drop moves into ([`BACK`]), along it and a cell past each end. `rock` holds one top a
/// terrain cell (−∞: no rock), `span` a row.
#[cfg(test)]
fn mark_rock(rock: &mut [f32], span: usize, s: &Segment) {
    let halo = MAP_HALO as f32;
    let (a, b) = (s.face_at(0.0), s.face_at(1.0));
    let down = s.down.normalize_or_zero();
    let along = (b - a).normalize_or_zero();
    let length = (b - a).length();
    // A face mitred to a point (a corner's diagonal) is the corner's rock, as high as its
    // higher end.
    let top_at = |t: f32| {
        if length < 0.1 {
            s.top[0].max(s.top[1])
        } else {
            let u = (t / length).clamp(0.0, 1.0);
            s.top[0] + (s.top[1] - s.top[0]) * u
        }
    };
    let lo = a.min(b) - Vec2::splat(BACK + 1.0);
    let hi = a.max(b) + Vec2::splat(BACK + 1.0);
    let range = |l: f32, h: f32| {
        ((l + halo).floor().max(0.0) as usize)..((h + halo).ceil().max(0.0) as usize).min(span)
    };
    for z in range(lo.y, hi.y) {
        for x in range(lo.x, hi.x) {
            let c = Vec2::new(x as f32 + 0.5 - halo, z as f32 + 0.5 - halo);
            let t = (c - a).dot(along);
            let back = (a - c).dot(down);
            if (-1.0..=length + 1.0).contains(&t) && (0.0..=BACK).contains(&back) {
                let cell = &mut rock[z * span + x];
                *cell = cell.max(top_at(t));
            }
        }
    }
}

struct MeshBuilder {
    vertices: Vec<CliffVertex>,
    indices: Vec<u32>,
}

impl MeshBuilder {
    /// A grid of `rows` × `cols` points (row-major) as triangles, normals from neighbours.
    fn grid(&mut self, points: &[Vec3], rows: usize, cols: usize) {
        let base = self.vertices.len() as u32;
        for r in 0..rows {
            for c in 0..cols {
                let p = |rr: usize, cc: usize| points[rr.min(rows - 1) * cols + cc.min(cols - 1)];
                let du = p(r, c + 1) - p(r, c.saturating_sub(1));
                let dv = p(r + 1, c) - p(r.saturating_sub(1), c);
                let n = dv.cross(du).normalize_or(Vec3::Y);
                self.vertices.push(CliffVertex {
                    position: points[r * cols + c].to_array(),
                    normal: n.to_array(),
                    occlusion: 1.0,
                    wall: [0.0, 1.0],
                });
            }
        }
        for r in 0..rows - 1 {
            for c in 0..cols - 1 {
                let i = base + (r * cols + c) as u32;
                let j = i + cols as u32;
                self.indices
                    .extend_from_slice(&[i, j, i + 1, i + 1, j, j + 1]);
            }
        }
    }
}

/// One steep crossing of a level's middle height: a segment of contour, its two ends'
/// tops and bottoms and the way down.
#[derive(Clone)]
pub(super) struct Segment {
    pub(super) a: Vec2,
    pub(super) b: Vec2,
    pub(super) top: [f32; 2],
    pub(super) bottom: [f32; 2],
    pub(super) down: Vec2,
    /// From each end to the wall's face and to the back of its top: on the cells' edge
    /// (the low corners of the crossed cell edges) and [`BACK`] behind it, mitred with the
    /// segment joined there so neighbouring walls meet in a corner.
    pub(super) faces: [Vec2; 2],
    pub(super) backs: [Vec2; 2],
    /// The vertex cell (x, z, in the terrain's grid) the segment crosses, and the drop
    /// that made it a wall there.
    pub(super) cell: (usize, usize),
    pub(super) step: f32,
    /// A wall ending against a higher one in its cell (a T): its end there is no open
    /// end.
    pub(super) stem: bool,
    /// Part of a tail ([`tails`]): no drop of the levels made it, so nothing sinks behind
    /// it and no clean wall or top is drawn for it.
    pub(super) tail: bool,
}

impl Segment {
    /// How far the cells' edge lies ahead of the segment, along its way down: half a
    /// cell along an axis, half a cell's diagonal along a diagonal.
    fn edge(&self) -> f32 {
        0.5 * self.down.x.abs().max(self.down.y.abs())
    }

    /// The face's and the top's back edge's points `u` of the way from `a` to `b`.
    pub(super) fn face_at(&self, u: f32) -> Vec2 {
        let at = self.a + (self.b - self.a) * u;
        at + self.faces[0] + (self.faces[1] - self.faces[0]) * u
    }

    fn back_at(&self, u: f32) -> Vec2 {
        let at = self.a + (self.b - self.a) * u;
        at + self.backs[0] + (self.backs[1] - self.backs[0]) * u
    }
}

/// How far behind the cells' edge a wall's top reaches: over the steep cell, the one
/// behind it (the drop moves there, [`behind_walls`]) and the next, whose ground is still
/// lit as leaning towards the drop, and a little more along a diagonal.
const BACK: f32 = 3.4;

/// How far a lower wall's end runs in past the line of the higher wall it meets (a T), so
/// its rock ends inside the higher one's.
const STEM_PAST: f32 = 0.25;

/// Where the lines `p · n1 = o1` and `p · n2 = o2` meet: the corner of two walls' offset
/// lines; along one line when they run (nearly) parallel.
fn corner(n1: Vec2, o1: f32, n2: Vec2, o2: f32) -> Vec2 {
    let det = n1.x * n2.y - n1.y * n2.x;
    if det.abs() < 0.2 {
        return n1 * o1;
    }
    let p = Vec2::new(o1 * n2.y - o2 * n1.y, n1.x * o2 - n2.x * o1) / det;
    p.clamp_length_max(o1.abs().max(o2.abs()) * 2.5)
}

/// Each end's face and top offsets, mitred with the segment joined there.
pub(super) fn mitre(segments: &mut [Segment]) {
    use std::collections::BTreeMap;
    let key = |p: Vec2| ((p.x * 64.0).round() as i64, (p.y * 64.0).round() as i64);
    let mut at: BTreeMap<(i64, i64), Vec<usize>> = BTreeMap::new();
    for (i, s) in segments.iter().enumerate() {
        at.entry(key(s.a)).or_default().push(i);
        at.entry(key(s.b)).or_default().push(i);
    }
    for i in 0..segments.len() {
        let ends = [segments[i].a, segments[i].b];
        let (own, edge) = (segments[i].down, segments[i].edge());
        for (e, p) in ends.into_iter().enumerate() {
            let others = at.get(&key(p)).map_or(&[][..], |v| v.as_slice());
            // The wall joined here: the other one at this end (a wall turning back on
            // itself, a ramp's side leaving a cliff, keeps its own line).
            let joined = others
                .iter()
                .copied()
                .find(|&j| j != i && segments[j].down.dot(own) > -0.1);
            let (face, back) = match joined {
                Some(j) => {
                    let (n, o) = (segments[j].down, segments[j].edge());
                    (
                        corner(own, edge, n, o),
                        corner(own, edge - BACK, n, o - BACK),
                    )
                }
                None => (own * edge, own * (edge - BACK)),
            };
            segments[i].faces[e] = face;
            segments[i].backs[e] = back;
        }
    }
}

/// The walls along every steep drop of `base` (the ground before its sculpted shape, so a
/// sculpted slope never becomes a wall), standing on `heights` (the surface). `rocky` says
/// whether the wall at a place (world x, z) is a rock kit's (D193).
pub(super) fn contours(
    heights: &Heights,
    base: &Heights,
    cells: &Cells,
    side: usize,
    rocky: &dyn Fn(Vec2) -> bool,
) -> Vec<Segment> {
    // The least drop that makes a wall ([`WALL_STEP`]); beside a ramp less, so its sides
    // keep their walls almost to its foot; on a hill a little less, so the cliff it leans
    // on stands on into it.
    let ramp = |vx: usize, vz: usize| cells.by_sloped(vx, vz);
    let halo = MAP_HALO as f32;
    let mut out = Vec::new();
    for z in 0..side - 1 {
        for x in 0..side - 1 {
            // A slope is a hill, not a wall (D128): on its cells a wall stands only where
            // the cliff it leans on stands on above it (its flanks are gentler, D158).
            let on_slope = cells.slope(x, z);
            let h = [
                base.vertex(x, z),
                base.vertex(x + 1, z),
                base.vertex(x + 1, z + 1),
                base.vertex(x, z + 1),
            ];
            let (lo, hi) = (
                h.iter().copied().fold(f32::MAX, f32::min),
                h.iter().copied().fold(f32::MIN, f32::max),
            );
            // How far the sculpted shape lifts each corner (D122): the wall's top and foot
            // at each end follow it, so a lip falling along a slope runs smooth.
            let lift = [
                heights.vertex(x, z) - h[0],
                heights.vertex(x + 1, z) - h[1],
                heights.vertex(x + 1, z + 1) - h[2],
                heights.vertex(x, z + 1) - h[3],
            ];
            // Each end's top and foot are its own edge's: a ramp's side falls with the
            // ramp instead of stepping down cell by cell.
            let ends = |e: usize| {
                let (i, j) = (e, (e + 1) % 4);
                let (high, low) = if h[i] >= h[j] { (i, j) } else { (j, i) };
                (h[high] + lift[high], h[low] + lift[low])
            };
            let near_ramp = ramp(x, z) || ramp(x + 1, z) || ramp(x + 1, z + 1) || ramp(x, z + 1);
            let step = if on_slope {
                SLOPE_STEP
            } else if near_ramp {
                RAMP_STEP
            } else {
                WALL_STEP
            };
            if !steep(hi - lo, step) {
                continue;
            }
            let corners = [
                Vec2::new(x as f32, z as f32),
                Vec2::new(x as f32 + 1.0, z as f32),
                Vec2::new(x as f32 + 1.0, z as f32 + 1.0),
                Vec2::new(x as f32, z as f32 + 1.0),
            ];
            // A wall crosses each steep edge of the cell at its middle height, so the
            // cells either side of the edge agree where; a ramp's side, falling with the
            // ramp, keeps its wall down to where the drop gives out.
            let crossed: Vec<usize> = (0..4)
                .filter(|&e| steep((h[e] - h[(e + 1) % 4]).abs(), step))
                .collect();
            let at = |e: usize| ((corners[e] + corners[(e + 1) % 4]) * 0.5, ends(e));
            // Each wall a pair of crossings. Where three heights meet in one cell (a cliff
            // above both ground and water), the wall from the highest runs on through it
            // and the lower one's wall ends against it, a T, so neither breaks off. Where
            // a ramp's side crosses the cliff's line a wall's height under the plateau (a
            // ramp standing half before a cliff, D160), the walls down to the lowest ground
            // run on instead: the cliff turns into the ramp's side as it does beside a
            // glued ramp, and the wall above the ramp, its notch's, ends against them. A
            // rock kit's walls keep the first rule there too (D193): its rocks and slabs
            // follow the wall's top, which goes on level along the notch and would step
            // down a wall's height onto the ramp's side.
            let stemmed = crossed.len() == 3;
            // The stem's way down, known from its own edge (the high wall beside it
            // would mislead any sample of the ground).
            let mut stem_down = Vec2::ZERO;
            let pairs: Vec<[(Vec2, (f32, f32)); 2]> = match crossed.len() {
                2 | 4 => crossed
                    .chunks_exact(2)
                    .map(|p| [at(p[0]), at(p[1])])
                    .collect(),
                3 => {
                    // A ramp's side crossing the cliff's line: the cell half the ramp's
                    // (two corners between the highest and the lowest, both a ramp's), the
                    // rest the plateau's and the lower ground's, the plateau a wall
                    // ([`WALL_STEP`]) over the ramp. A ramp's top or foot touching a cliff
                    // (one corner of it), or a ramp reaching to the plateau's lip, keeps
                    // the rule.
                    let vertex = [(x, z), (x + 1, z), (x + 1, z + 1), (x, z + 1)];
                    let middle: Vec<usize> = (0..4)
                        .filter(|&c| h[c] > lo + 0.05 && h[c] < hi - 0.05)
                        .collect();
                    let over_ramp = middle.len() == 2
                        && middle
                            .iter()
                            .all(|&c| cells.by_ramp(vertex[c].0, vertex[c].1));
                    // The wall standing on the highest ground beside it: over the ramp.
                    let above = (0..3)
                        .max_by(|&i, &j| ends(crossed[i]).1.total_cmp(&ends(crossed[j]).1))
                        .unwrap_or(0);
                    let (top, foot) = ends(crossed[above]);
                    let highest = (0..4).max_by(|&i, &j| h[i].total_cmp(&h[j])).unwrap_or(0);
                    let centre = (corners[0] + corners[2]) * 0.5;
                    let plateau = corners[highest] * 2.0 - centre - Vec2::splat(halo);
                    let stem = if over_ramp && steep(top - foot, WALL_STEP) && !rocky(plateau) {
                        above
                    } else {
                        (0..3)
                            .min_by(|&i, &j| ends(crossed[i]).0.total_cmp(&ends(crossed[j]).0))
                            .unwrap_or(0)
                    };
                    let main: Vec<usize> =
                        (0..3).filter(|&i| i != stem).map(|i| crossed[i]).collect();
                    let e = crossed[stem];
                    let (from, level) = at(e);
                    let (i, j) = (e, (e + 1) % 4);
                    let (high, low) = if h[i] >= h[j] { (i, j) } else { (j, i) };
                    stem_down = corners[low] - corners[high];
                    // Straight in from its edge to the high wall's line and a little past
                    // it, so the lower wall's rock and top run into the higher one's.
                    let centre = (corners[0] + corners[2]) * 0.5;
                    let reach = if (main[0] + 2) % 4 == main[1] {
                        0.5
                    } else {
                        1.0
                    };
                    let joint = from + (centre - from) * 2.0 * (reach + STEM_PAST);
                    vec![[at(main[0]), at(main[1])], [(from, level), (joint, level)]]
                }
                _ => Vec::new(),
            };
            for (pair, [(pa, la), (pb, lb)]) in pairs.into_iter().enumerate() {
                let (mut a, mut b) = (pa - Vec2::splat(halo), pb - Vec2::splat(halo));
                let (mut ta, mut tb) = (la, lb);
                let stem = stemmed && pair == 1;
                // The way down: across the segment, to whichever side is lower (a cell's
                // own slope says nothing where two walls cross it).
                let across = Vec2::new(-(b - a).y, (b - a).x).normalize_or(Vec2::X);
                let mid = (a + b) * 0.5;
                let side = |d: Vec2| {
                    let p = mid + d * 0.3;
                    heights.at(p.x, p.y)
                };
                let down = if stem {
                    stem_down
                } else if side(across) <= side(-across) {
                    across
                } else {
                    -across
                };
                // Wound so the wall's front (dv × du) faces down the slope.
                let dir = b - a;
                if -dir.y * down.x + dir.x * down.y < 0.0 {
                    std::mem::swap(&mut a, &mut b);
                    std::mem::swap(&mut ta, &mut tb);
                }
                out.push(Segment {
                    a,
                    b,
                    top: [ta.0, tb.0],
                    bottom: [ta.1, tb.1],
                    down,
                    faces: [down * 0.5; 2],
                    backs: [down * (0.5 - BACK); 2],
                    cell: (x, z),
                    step,
                    stem,
                    tail: false,
                });
            }
        }
    }
    out
}

/// How far under the ground a tail's top has sunk where its drop is gone, so its last
/// piece dives into the ground instead of ending in a step.
const TAIL_SINK: f32 = 0.45;

/// The longest tail, metres.
const TAIL_REACH: usize = 12;

/// How much less a tail's drop is at each further metre for it to go on.
const TAIL_SHRINK: f32 = 0.02;

/// Tails: where a kit wall (`kit` per segment) ends because its drop gives out (a ramp's
/// side at its foot, a cliff meeting a slope, D128), it runs on along its line while the
/// ground still drops across it, so its pieces sink into the rising ground and the cliff
/// dies into the hill instead of ending in a cut. A tail's segments follow the surface
/// (`heights`), their tops sinking under it as the drop goes, and keep the drop of the
/// wall they end, so its pieces go on as they were and sink whole, never squashed into
/// slivers or restacked into stubs; they stop where the ground falls away faster than
/// [`TAIL_FALL`]. They sink nothing behind them and take their wall's look (`looks`).
pub(super) fn tails(
    segments: &mut Vec<Segment>,
    looks: &mut Vec<usize>,
    kit: &[bool],
    heights: &Heights,
) {
    use std::collections::BTreeMap;
    let key = |p: Vec2| ((p.x * 64.0).round() as i64, (p.y * 64.0).round() as i64);
    let mut touching: BTreeMap<(i64, i64), u32> = BTreeMap::new();
    for s in segments.iter() {
        *touching.entry(key(s.a)).or_default() += 1;
        *touching.entry(key(s.b)).or_default() += 1;
    }
    for i in 0..kit.len() {
        if !kit[i] || segments[i].stem {
            continue;
        }
        let s = segments[i].clone();
        let dir = (s.b - s.a).normalize_or_zero();
        if dir == Vec2::ZERO {
            continue;
        }
        let offset = s.down * s.edge();
        for (e, way) in [(1usize, dir), (0, -dir)] {
            let end = if e == 1 { s.b } else { s.a };
            if touching.get(&key(end)).copied().unwrap_or(0) != 1 {
                continue;
            }
            // Where the tail has come to: the point, its top and foot, and the ground's
            // own drop there.
            let open = s.top[e] - s.bottom[e];
            // The point, its top, the ground's own drop there.
            let mut from = (end, s.top[e], open);
            for step in 0..TAIL_REACH {
                let to = from.0 + way;
                let (high, low) = (to - s.down * 0.5, to + s.down * 0.5);
                let ground = heights.at(high.x, high.y);
                let bottom = heights.at(low.x, low.y).min(ground);
                let drop = ground - bottom;
                // Only where the drop gives out: it shrinks at once, and on. A drop that
                // stays is ground sloping across the line (a ramp's own fall, a hill's), not a
                // wall dying into it: the tail stops there, never crossing a ramp's head.
                let shrinks = if step == 0 {
                    drop < from.2 - 0.1
                } else {
                    drop < from.2 - TAIL_SHRINK
                };
                let sunk = TAIL_SINK * (1.0 - drop / open.max(0.1)).clamp(0.0, 1.0);
                let next = (to, ground - sunk, drop);
                if from.2 < TAIL_END || !shrinks || from.1 - next.1 > TAIL_FALL {
                    break;
                }
                let ends = if e == 1 { [from, next] } else { [next, from] };
                segments.push(Segment {
                    a: ends[0].0,
                    b: ends[1].0,
                    top: [ends[0].1, ends[1].1],
                    bottom: [ends[0].1 - open, ends[1].1 - open],
                    down: s.down,
                    faces: [offset; 2],
                    backs: [offset - s.down * BACK; 2],
                    cell: s.cell,
                    step: s.step,
                    stem: false,
                    tail: true,
                });
                looks.push(looks[i]);
                if touching.contains_key(&key(to)) {
                    break;
                }
                from = next;
            }
        }
    }
}

/// Where a wall takes its look from: this far behind the cells' edge, in the cell at the
/// wall's top (which the steep cell is).
const CAP_SAMPLE: f32 = 0.5;

/// Where a clean wall's top reads its ground's paint at its front: this far behind the
/// cells' edge, past the cell the wall crosses (along a diagonal too), where only the
/// plateau's own vertices weigh in and none of the ground at the wall's foot.
const CAP_PAINT: f32 = 1.1;

/// How far a wall's top floats over the plateau's ground: just clear of it, with no step
/// a contact shadow would outline.
const LIFT: f32 = 0.01;

/// One stretch of wall (D125, as StarCraft's cliffs): its face straight down from the
/// plateau's height past its foot, lit a little darker towards the foot, and (with `caps`)
/// its top: a flat strip of the plateau's ground reaching back over the drop's steep cell.
/// A rock kit's wall takes no top: its top is the ground's own ([`ground_tops`]).
fn wall(mesh: &mut MeshBuilder, mut caps: Option<&mut WallCaps>, s: &Segment) {
    let length = (s.b - s.a).length();
    let cols = ((length / 0.33).ceil() as usize).max(1) + 1;
    let drop = (s.top[0] - s.bottom[0]).max(0.5);
    let rows = ((drop / 0.33).ceil() as usize).max(2) + 1;
    let mut points = Vec::with_capacity(rows * cols);
    let mut bands = Vec::with_capacity(rows * cols);
    let first = caps.as_ref().map_or(0, |c| c.vertices.len() as u32);
    // Where the face turns on one point (a corner between a level wall and a ramp's side,
    // whose tops differ there), the top's front keeps one height, the lower: two heights at
    // one point would stand the top up in a sliver.
    let turns = (s.face_at(1.0) - s.face_at(0.0)).length() < 0.05;
    for r in 0..rows {
        for c in 0..cols {
            let u = c as f32 / (cols - 1) as f32;
            let face = s.face_at(u);
            let bottom = s.bottom[0] + (s.bottom[1] - s.bottom[0]) * u;
            let top = s.top[0] + (s.top[1] - s.top[0]) * u;
            let f = r as f32 / (rows - 1) as f32;
            let y = top + LIFT + (bottom - 0.3 - top - LIFT) * f;
            points.push(Vec3::new(face.x, y, face.y));
            bands.push([(top + LIFT - y) / (top - bottom).max(0.5), drop]);
            if let Some(caps) = caps.as_deref_mut().filter(|_| r == 0) {
                // The top runs to the face and reads its ground behind the cell it crosses.
                let front_top = if turns { s.top[0].min(s.top[1]) } else { top };
                let sample = face - s.down.normalize_or_zero() * CAP_PAINT;
                let back = s.back_at(u);
                for (p, sample, y) in [(back, back, top), (face, sample, front_top)] {
                    caps.vertices.push(CapVertex {
                        position: [p.x, y + LIFT, p.y],
                        sample: sample.to_array(),
                    });
                }
            }
        }
    }
    if let Some(caps) = caps {
        for c in 0..cols as u32 - 1 {
            let (i, j) = (first + 2 * c, first + 2 * c + 2);
            caps.indices
                .extend_from_slice(&[i, j, i + 1, i + 1, j, j + 1]);
        }
    }
    let base = mesh.vertices.len();
    mesh.grid(&points, rows, cols);
    for (k, (v, band)) in mesh.vertices[base..].iter_mut().zip(bands).enumerate() {
        let f = (k / cols) as f32 / (rows - 1) as f32;
        v.occlusion = 1.0 - 0.25 * f;
        v.wall = band;
    }
}

/// The walls, one mesh per wall texture (the biome's, and those a map paints cell by cell
/// at the walls' tops), and their tops.
pub(super) fn cliffs(
    heights: &Heights,
    base: &Heights,
    cells: &Cells,
    painted: Option<&Grid>,
    recipe: &BlockLook,
) -> Walls {
    let _span = tracing::info_span!("blocks_cliffs").entered();
    let mut caps = WallCaps::default();
    #[cfg(test)]
    let span = heights.side - 1;
    #[cfg(test)]
    let mut rock = vec![f32::NEG_INFINITY; span * span];
    let Some(own) = recipe.cliff.as_ref() else {
        return Walls {
            #[cfg(test)]
            rock,
            ..Walls::default()
        };
    };
    let looks: Vec<&CliffLook> = std::iter::once(own).chain(&recipe.walls).collect();
    let mut meshes: Vec<MeshBuilder> = looks
        .iter()
        .map(|_| MeshBuilder {
            vertices: Vec::new(),
            indices: Vec::new(),
        })
        .collect();
    let painted = painted.filter(|g| g.0.len() == cells.span * cells.span);
    // The wall a segment takes: the one painted on the cell at its top.
    let look_of = |s: &Segment| {
        let mid = s.face_at(0.5) - s.down.normalize_or_zero() * CAP_SAMPLE;
        let value = painted
            .zip(cells.at(mid.x, mid.y))
            .map_or(0, |(g, i)| g.0[i] as usize);
        if value < looks.len() { value } else { 0 }
    };
    // The kit each look's wall has.
    let kit_looks: Vec<Option<&canopy_render::environment::KitLook>> =
        std::iter::once(recipe.kit.as_ref())
            .chain(recipe.walls.iter().map(|w| w.kit.as_ref()))
            .collect();
    let rocky_at = |p: Vec2| {
        let value = painted
            .zip(cells.at(p.x, p.y))
            .map_or(0, |(g, i)| g.0[i] as usize);
        kit_looks[if value < looks.len() { value } else { 0 }].is_some()
    };
    let mut segments = contours(heights, base, cells, heights.side, &rocky_at);
    mitre(&mut segments);
    // Walls falling into a void end a little past where the abyss has swallowed them.
    let into_void = |s: &Segment| {
        [s.a, (s.a + s.b) * 0.5, s.b].iter().any(|&p| {
            [0.6, 1.5].iter().any(|&d| {
                let below = p + s.down * d;
                cells
                    .at(below.x, below.y)
                    .is_some_and(|i| cells.kind[i] == BlockKind::Void)
            })
        })
    };
    // The kit each segment's wall has, where it can stand (not falling into a void).
    let mut kits = Vec::new();
    let mut kit_index = vec![None; kit_looks.len()];
    for (look, k) in kit_looks.iter().enumerate() {
        if let Some(k) = k {
            kit_index[look] = Some(kits.len());
            kits.push(*k);
        }
    }
    let mut looks_of: Vec<usize> = segments.iter().map(&look_of).collect();
    // The kit walls run on where their drop gives out, and round their 45° turns.
    let stands: Vec<bool> = segments
        .iter()
        .zip(&looks_of)
        .map(|(s, &look)| kit_index[look].is_some() && !into_void(s))
        .collect();
    if !kits.is_empty() {
        tails(&mut segments, &mut looks_of, &stands, heights);
    }
    let kit_of: Vec<Option<usize>> = segments
        .iter()
        .zip(&looks_of)
        .enumerate()
        .map(|(i, (s, &look))| kit_index[look].filter(|_| s.tail || stands[i]))
        .collect();
    kit::round(&mut segments, &kit_of);
    // The segments a rock kit stands on (D193).
    let rocky: Vec<bool> = kit_of.iter().map(Option::is_some).collect();
    let placed = (!kits.is_empty()).then(|| {
        kit::place(&kit::Input {
            segments: &segments,
            kit_of,
            kits,
            ground: Some(heights),
            stretches: &cells.stretches,
            curves: &cells.curves,
        })
    });
    for (i, s) in segments.iter().enumerate() {
        if (s.b - s.a).length() < 0.05 {
            continue;
        }
        // A rock kit's wall (D193) stands straight down from its top edge, the plain wall's
        // sheet with the ground's top out to it, its rocks laid over the sheet.
        if rocky[i] && placed.as_ref().is_some_and(|p| p.covered[i]) {
            #[cfg(test)]
            mark_rock(&mut rock, span, s);
            if !s.tail {
                // The sheet only: its top is the ground's own, cell by cell (`ground_tops`).
                wall(&mut meshes[looks_of[i]], None, s);
            }
            continue;
        }
        if s.tail {
            continue;
        }
        // No kit stands here: the plain wall is its rock.
        #[cfg(test)]
        mark_rock(&mut rock, span, s);
        let mesh = &mut meshes[looks_of[i]];
        if into_void(s) {
            let reach = recipe.abyss.fade + 1.0;
            let shallow = Segment {
                bottom: [
                    s.bottom[0].max(s.top[0] - reach),
                    s.bottom[1].max(s.top[1] - reach),
                ],
                ..s.clone()
            };
            wall(mesh, Some(&mut caps), &shallow);
        } else {
            wall(mesh, Some(&mut caps), s);
        }
    }
    let meshes = meshes
        .into_iter()
        .zip(looks)
        .filter(|(mesh, _)| !mesh.indices.is_empty())
        .map(|(mesh, look)| CliffMesh {
            vertices: mesh.vertices,
            indices: mesh.indices,
            albedo: look.albedo.clone(),
            normal: look.normal.clone(),
            tile: look.tile,
            roughness: look.roughness,
        })
        .collect();
    let (steep, rocky): (Vec<SteepCell>, Vec<bool>) = segments
        .iter()
        .zip(&rocky)
        .filter(|(s, _)| !s.tail)
        .map(|(s, &r)| ((s.cell, s.step), r))
        .unzip();
    let rocks = placed.map(|p| p.layout).filter(|l| !l.kits.is_empty());
    Walls {
        meshes,
        caps,
        steep,
        rocky,
        rocks,
        #[cfg(test)]
        rock,
    }
}
