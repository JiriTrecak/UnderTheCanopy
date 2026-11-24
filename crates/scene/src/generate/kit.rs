//! Rock kits along the walls (D193): the wall segments chained into runs along one wall
//! look, each run's line smoothed into a curve and laid on the drawn curve it follows
//! (D196), and the kit's face rocks, lip slabs and rubble laid along it, a pure function of
//! the map and the biome. Render only.
//!
//! - **Runs** ([`chains`]): segments joined end to start along one wall look (painted walls
//!   split runs), open or closed; a run's line is its segments' faces ([`run_line`]).
//! - **Rounding** ([`round`]): the 45° turns of a rim are eased before the rocks stand, so
//!   the wall bends round a plateau.
//! - **Rocks** ([`rocks_along`]): ZeroSpace's Canyon, measured: face rocks about a metre
//!   apart, lip slabs along the top edge, rubble at the foot; a ramp's side is the same
//!   wall, tilted.

use super::Segment;
use canopy_content::map::outline::Stretches;
use canopy_render::environment::{KitLook, KitRock, KitRocks};
use canopy_render::terrain::rocks::{RockEdge, RockKit, RockLayout, RockPiece, RockTops};
use glam::Vec2;
use std::collections::BTreeMap;
use std::f32::consts::FRAC_PI_4;

/// Metres a level drops.
const LEVEL: f32 = canopy_content::map::blocks::LEVEL_HEIGHT;
/// The longest chamfer a convex corner's two 45° turns enclose (a cell's diagonal and a
/// little).
const CHAMFER: f32 = 1.6;

/// What the wall's segments are for the kits: the kit each segment's look has (none: the
/// clean wall, or a wall falling into a void).
pub(super) struct Input<'a> {
    pub segments: &'a [Segment],
    pub kit_of: Vec<Option<usize>>,
    pub kits: Vec<&'a KitLook>,
    /// The ground as the blocks made it (before any wall sinks it): a rock kit's rocks and
    /// slabs take their wall's top from it.
    pub ground: Option<&'a super::Heights<'a>>,
    /// Where the map's outlines run (D191): a rock kit's rocks take the seed of the stretch
    /// they stand along.
    pub stretches: &'a Stretches,
    /// The curves the ground's edges were drawn from (D191), each point with its direction:
    /// a rock kit's line follows them where a wall runs along one (D196).
    pub curves: &'a [(Vec2, Vec2)],
}

/// How far past its curve a wall's face stands: every wall falls in the metre beyond its
/// curve (D190's vertex rule), so the cells' face line runs about this far out on the low
/// side (measured on a lake's walls: 0.8–1.3 m, half of it within 1.02).
const FACE_BEYOND: f32 = 1.0;
/// How near the line the curve's face must run for the line to take it, metres: wholly
/// within [`FOLLOW_FULL`], easing back to the line's own way by [`FOLLOW_REACH`] (a ramp's
/// side, a painted wall, a curve the cells could not follow).
const FOLLOW_REACH: f32 = 0.9;
const FOLLOW_FULL: f32 = 0.5;
/// How nearly along the line a curve must run to be its own (the cosine of the angle).
const FOLLOW_ALONG: f32 = 0.85;
/// The least step of the ground across a curve that makes it an edge a wall can follow.
const FOLLOW_STEP: f32 = 0.3;

/// The drawn curves along which the ground steps, bucketed for nearness.
struct Edges {
    buckets: BTreeMap<(i32, i32), Vec<(Vec2, Vec2)>>,
}

impl Edges {
    const BUCKET: f32 = 2.0;

    fn new(curves: &[(Vec2, Vec2)], ground: Option<&super::Heights>) -> Self {
        let mut buckets: BTreeMap<(i32, i32), Vec<(Vec2, Vec2)>> = BTreeMap::new();
        if let Some(g) = ground {
            for &(p, tangent) in curves {
                let across = tangent.perp();
                let (a, b) = (p + across, p - across);
                let (ha, hb) = (g.at(a.x, a.y), g.at(b.x, b.y));
                if (ha - hb).abs() < FOLLOW_STEP {
                    continue;
                }
                // Where the face stands: the metre beyond the curve, on its low side.
                let face = p + if ha < hb { across } else { -across } * FACE_BEYOND;
                buckets
                    .entry(Self::key(face))
                    .or_default()
                    .push((face, tangent));
            }
        }
        Self { buckets }
    }

    fn key(p: Vec2) -> (i32, i32) {
        (
            (p.x / Self::BUCKET).floor() as i32,
            (p.y / Self::BUCKET).floor() as i32,
        )
    }

    /// The nearest point of a curve's face within [`FOLLOW_REACH`] of `p` running along
    /// `tangent`.
    fn nearest(&self, p: Vec2, tangent: Vec2) -> Option<Vec2> {
        let (kx, kz) = Self::key(p);
        let mut best: Option<(f32, Vec2)> = None;
        for z in kz - 1..=kz + 1 {
            for x in kx - 1..=kx + 1 {
                for &(q, along) in self.buckets.get(&(x, z)).into_iter().flatten() {
                    let d = (q - p).length_squared();
                    if d <= FOLLOW_REACH * FOLLOW_REACH
                        && along.dot(tangent).abs() >= FOLLOW_ALONG
                        && best.is_none_or(|(b, _)| d < b)
                    {
                        best = Some((d, q));
                    }
                }
            }
        }
        best.map(|(_, q)| q)
    }
}

/// `line` laid along the drawn curve it runs beside (D196): each point onto the nearest
/// point of the curve's face ([`FACE_BEYOND`]), easing back to its own way where that runs
/// further off or none does (a ramp's side, a painted wall), so the rocks follow the map's
/// own curve, never the cells' steps.
fn follow(line: Line, edges: &Edges) -> Line {
    if edges.buckets.is_empty() || line.nodes.len() < 2 {
        return line;
    }
    let n = line.nodes.len();
    let nodes = (0..n)
        .map(|k| {
            let mut node = line.nodes[k];
            let tangent = (line.nodes[(k + 1).min(n - 1)].p - line.nodes[k.saturating_sub(1)].p)
                .normalize_or_zero();
            if let Some(q) = edges.nearest(node.p, tangent) {
                let w = 1.0 - super::smoothstep(FOLLOW_FULL, FOLLOW_REACH, (q - node.p).length());
                node.p += (q - node.p) * w;
            }
            node
        })
        .collect();
    Line::new(nodes)
}

/// The rocks of every kit, and which segments they cover (every segment of a run that took
/// rocks: its wall's sheet stands behind them, its top is the ground's own).
pub(super) struct Placed {
    pub layout: RockLayout,
    pub covered: Vec<bool>,
}

/// One point of a run: on the cells' edge at the wall's top.
#[derive(Clone, Copy)]
struct Node {
    p: Vec2,
    top: f32,
    drop: f32,
}

/// A deterministic hash of a few values (SplitMix64 over them).
fn hash(values: &[i64]) -> u64 {
    let mut h = 0x9e37_79b9_7f4a_7c15u64;
    for &v in values {
        h ^= v as u64;
        h = h.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = h;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        h = z ^ (z >> 31);
    }
    h
}

fn key(p: Vec2) -> (i64, i64) {
    ((p.x * 64.0).round() as i64, (p.y * 64.0).round() as i64)
}

/// The segments of each kit, chained: runs of segment indices, and whether each closes.
fn chains(segments: &[Segment], kit_of: &[Option<usize>]) -> Vec<(usize, Vec<usize>, bool)> {
    let n = segments.len();
    let mut starts: BTreeMap<(i64, i64), Vec<usize>> = BTreeMap::new();
    for (i, s) in segments.iter().enumerate() {
        if kit_of[i].is_some() {
            starts.entry(key(s.a)).or_default().push(i);
        }
    }
    let mut next = vec![None; n];
    let mut has_prev = vec![false; n];
    for i in 0..n {
        let Some(kit) = kit_of[i] else {
            continue;
        };
        let own = segments[i].down;
        let mut candidates: Vec<usize> = starts
            .get(&key(segments[i].b))
            .map_or(&[][..], |v| v.as_slice())
            .iter()
            .copied()
            .filter(|&j| j != i && kit_of[j] == Some(kit) && segments[j].down.dot(own) > -0.1)
            .collect();
        // The least turn first, then the lowest index.
        candidates.sort_by(|&x, &y| {
            segments[y]
                .down
                .dot(own)
                .total_cmp(&segments[x].down.dot(own))
                .then(x.cmp(&y))
        });
        if let Some(&j) = candidates.iter().find(|&&j| !has_prev[j]) {
            next[i] = Some(j);
            has_prev[j] = true;
        }
    }
    let mut seen = vec![false; n];
    let mut out = Vec::new();
    // Open runs from their first segment, then the closed loops left.
    for open in [true, false] {
        for start in 0..n {
            if seen[start] || kit_of[start].is_none() || (open && has_prev[start]) {
                continue;
            }
            let mut run = Vec::new();
            let mut at = Some(start);
            let mut closed = false;
            while let Some(i) = at {
                if seen[i] {
                    closed = i == start;
                    break;
                }
                seen[i] = true;
                run.push(i);
                at = next[i];
            }
            out.push((kit_of[start].unwrap_or(0), run, closed && !open));
        }
    }
    out
}

/// How far from a 45° turn its rounding starts at the most, metres along the wall.
const ROUND: f32 = 4.0;
/// How far a rounded turn's face moves in behind the cells' edge at the most: over the
/// flat ground the drop left behind it ([`super::behind_walls`]).
const ROUND_IN: f32 = 0.8;

/// Rounds the kit walls' convex 45° turns (a cut block's, a rounded outline's): the
/// faces either side of the turn move in from the cells' edge onto a curve from half way
/// along one side to half way along the other, and the walls' tops with them, so a rim
/// of rocks bends round a plateau instead of turning at a point. The cells' edge stays
/// the rule edge: a face only ever moves in behind it (D125), which is why concave turns
/// keep their corner, and so does a convex corner's chamfer.
pub(super) fn round(segments: &mut [Segment], kit_of: &[Option<usize>]) {
    let _span = tracing::info_span!("blocks_kit_round").entered();
    struct Turn {
        at: usize,
        s: f32,
        angle: f32,
        d_in: Vec2,
        d_out: Vec2,
    }
    for (_, run, closed) in chains(segments, kit_of) {
        // Every segment's two face ends in order, and how far along the run each lies.
        let ends: Vec<Vec2> = run
            .iter()
            .flat_map(|&i| [segments[i].face_at(0.0), segments[i].face_at(1.0)])
            .collect();
        let mut arc = Vec::with_capacity(ends.len());
        let mut s = 0.0;
        for (j, p) in ends.iter().enumerate() {
            if j > 0 {
                s += (*p - ends[j - 1]).length();
            }
            arc.push(s);
        }
        let length = if closed {
            s + (ends[0] - ends[ends.len() - 1]).length()
        } else {
            s
        };
        // The distinct points, and the turns among them.
        let mut distinct: Vec<usize> = Vec::new();
        for j in 0..ends.len() {
            if distinct
                .last()
                .is_none_or(|&l| (ends[l] - ends[j]).length() > 1e-3)
            {
                distinct.push(j);
            }
        }
        if closed
            && distinct.len() > 1
            && (ends[distinct[0]] - ends[ends.len() - 1]).length() <= 1e-3
        {
            distinct.pop();
        }
        let n = distinct.len();
        if n < 3 {
            continue;
        }
        let mut turns: Vec<Turn> = Vec::new();
        let range = if closed { 0..n } else { 1..n - 1 };
        for k in range {
            let (before, here, after) = (
                ends[distinct[(k + n - 1) % n]],
                ends[distinct[k]],
                ends[distinct[(k + 1) % n]],
            );
            let (d_in, d_out) = (
                (here - before).normalize_or_zero(),
                (after - here).normalize_or_zero(),
            );
            let angle = d_in.perp_dot(d_out).atan2(d_in.dot(d_out));
            if angle.abs() > 0.05 {
                turns.push(Turn {
                    at: distinct[k],
                    s: arc[distinct[k]],
                    angle,
                    d_in,
                    d_out,
                });
            }
        }
        let count = turns.len();
        let mut moves: Vec<(usize, Vec2)> = Vec::new();
        for (v, turn) in turns.iter().enumerate() {
            // The sides before and after it: to the next turn, or to the run's end.
            let before = match (v > 0, closed) {
                (true, _) => turn.s - turns[v - 1].s,
                (false, true) => turn.s - turns[count - 1].s + length,
                (false, false) => turn.s,
            };
            let after = match (v + 1 < count, closed) {
                (true, _) => turns[v + 1].s - turn.s,
                (false, true) => turns[0].s - turn.s + length,
                (false, false) => length - turn.s,
            };
            let half = |angle: f32| (angle.abs() - FRAC_PI_4).abs() <= 0.2;
            let same = |other: &Turn| half(other.angle) && other.angle * turn.angle > 0.0;
            let chamfer = (count > 1 && before <= CHAMFER && same(&turns[(v + count - 1) % count]))
                || (count > 1 && after <= CHAMFER && same(&turns[(v + 1) % count]));
            if !half(turn.angle) || chamfer {
                continue;
            }
            let (mut cut_in, mut cut_out) = (ROUND.min(before * 0.5), ROUND.min(after * 0.5));
            // The curve's middle lies a quarter of the way from the turn to the chord's.
            let chord = turn.d_out * cut_out - turn.d_in * cut_in;
            let inward = chord.length() * 0.25;
            if inward > ROUND_IN {
                cut_in *= ROUND_IN / inward;
                cut_out *= ROUND_IN / inward;
            }
            // Only in behind the edge: a concave turn's curve would stand out past it.
            let down = segments[run[turn.at / 2]].down;
            if cut_in < 0.5 || cut_out < 0.5 || chord.dot(down) >= 0.0 {
                continue;
            }
            let corner = ends[turn.at];
            let (from, to) = (corner - turn.d_in * cut_in, corner + turn.d_out * cut_out);
            for (j, &p) in ends.iter().enumerate() {
                let mut along = arc[j] - turn.s;
                if closed {
                    along -= (along / length).round() * length;
                }
                if along <= -cut_in || along >= cut_out {
                    continue;
                }
                let t = 0.5 + 0.5 * along / if along < 0.0 { cut_in } else { cut_out };
                let curve =
                    from * ((1.0 - t) * (1.0 - t)) + corner * (2.0 * t * (1.0 - t)) + to * (t * t);
                moves.push((j, curve - p));
            }
        }
        for (j, by) in moves {
            let s = &mut segments[run[j / 2]];
            s.faces[j % 2] += by;
            s.backs[j % 2] += by;
        }
    }
}

/// A run's points: each segment's face from start to end, with consecutive duplicates
/// (a concave corner's zero-length face) merged, taking the higher wall's top and drop
/// whichever way the run goes (where a ramp's side leaves a cliff, the cliff's).
fn nodes(segments: &[Segment], run: &[usize]) -> Vec<Node> {
    let mut out: Vec<Node> = Vec::with_capacity(run.len() + 1);
    let mut push = |node: Node| match out.last_mut() {
        Some(last) if (last.p - node.p).length() <= 1e-3 => {
            last.top = last.top.max(node.top);
            last.drop = last.drop.max(node.drop);
        }
        _ => out.push(node),
    };
    for &i in run {
        let s = &segments[i];
        for (e, p) in [s.face_at(0.0), s.face_at(1.0)].into_iter().enumerate() {
            push(Node {
                p,
                top: s.top[e],
                drop: (s.top[e] - s.bottom[e]).max(0.0),
            });
        }
    }
    out
}

/// Drops the nodes where the path runs straight on (turns under 3°) and its top and drop
/// go on as they came (a flat wall, a ramp's even fall), keeping the ends.
fn simplify(nodes: Vec<Node>) -> Vec<Node> {
    if nodes.len() < 3 {
        return nodes;
    }
    let mut out = vec![nodes[0]];
    for k in 1..nodes.len() - 1 {
        let last = out[out.len() - 1];
        let (here, next) = (nodes[k], nodes[k + 1]);
        let (d0, d1) = (
            (here.p - last.p).normalize_or_zero(),
            (next.p - here.p).normalize_or_zero(),
        );
        // Where the node would lie were it left out: on the line from the last one kept
        // to the next.
        let (l0, l1) = ((here.p - last.p).length(), (next.p - here.p).length());
        let u = l0 / (l0 + l1).max(1e-4);
        let even = |from: f32, at: f32, to: f32| (from + (to - from) * u - at).abs() < 0.02;
        if d0.dot(d1) < 0.9986
            || !even(last.top, here.top, next.top)
            || !even(last.drop, here.drop, next.drop)
        {
            out.push(here);
        }
    }
    out.push(nodes[nodes.len() - 1]);
    out
}

/// A polyline with arc lengths.
struct Line {
    nodes: Vec<Node>,
    arc: Vec<f32>,
}

impl Line {
    fn new(nodes: Vec<Node>) -> Self {
        let mut arc = Vec::with_capacity(nodes.len());
        let mut s = 0.0;
        for (i, n) in nodes.iter().enumerate() {
            if i > 0 {
                s += (n.p - nodes[i - 1].p).length();
            }
            arc.push(s);
        }
        Self { nodes, arc }
    }

    fn length(&self) -> f32 {
        self.arc.last().copied().unwrap_or(0.0)
    }

    /// The node values at arc length `s`.
    fn at(&self, s: f32) -> Node {
        let n = self.nodes.len();
        if n < 2 {
            return self.nodes[0];
        }
        let i = self.arc[1..n - 1].partition_point(|&a| a <= s);
        let (a, b) = (&self.nodes[i], &self.nodes[i + 1]);
        let u = ((s - self.arc[i]) / (self.arc[i + 1] - self.arc[i]).max(1e-4)).clamp(0.0, 1.0);
        Node {
            p: a.p + (b.p - a.p) * u,
            top: a.top + (b.top - a.top) * u,
            drop: a.drop + (b.drop - a.drop) * u,
        }
    }
}

/// A share in 0…1 from a hash's bits `shift`…`shift + 16`.
fn unit(h: u64, shift: u32) -> f32 {
    ((h >> shift) & 0xffff) as f32 / 65535.0
}

/// The line a run's rocks are laid along: its segments' faces, straight stretches joined;
/// a closed run starting in the middle of its longest side, so every corner lies inside
/// it, walked round to that point again.
fn run_line(segments: &[Segment], run: &[usize], closed: bool) -> Option<Line> {
    let mut points = simplify(nodes(segments, run));
    if points.len() < 2 {
        return None;
    }
    if closed {
        points.pop();
        let m = points.len();
        let longest = (0..m)
            .max_by(|&i, &j| {
                let l = |k: usize| (points[(k + 1) % m].p - points[k].p).length();
                l(i).total_cmp(&l(j)).then(j.cmp(&i))
            })
            .unwrap_or(0);
        let (a, b) = (points[longest], points[(longest + 1) % m]);
        let mid = Node {
            p: (a.p + b.p) * 0.5,
            top: (a.top + b.top) * 0.5,
            drop: (a.drop + b.drop) * 0.5,
        };
        let mut ring = vec![mid];
        ring.extend((1..=m).map(|k| points[(longest + k) % m]));
        ring.push(mid);
        points = ring;
    }
    let line = Line::new(points);
    (line.length() >= 0.5).then_some(line)
}

pub(super) fn place(input: &Input) -> Placed {
    let _span = tracing::info_span!("blocks_kits").entered();
    let segments = input.segments;
    let mut covered = vec![false; segments.len()];
    let edges = Edges::new(input.curves, input.ground);
    let kit = |k: &KitLook, tops| RockKit {
        rock: k.rock.clone(),
        pieces: Vec::new(),
        tops,
    };
    let mut faces: Vec<RockKit> = input.kits.iter().map(|k| kit(k, RockTops::Bare)).collect();
    // The lip slabs, a kit of their own: their tops take the ground (D193).
    let mut slabs: Vec<RockKit> = input.kits.iter().map(|k| kit(k, RockTops::Ground)).collect();
    for (kit_index, run, closed) in chains(segments, &input.kit_of) {
        // The rocks lie along the run as one spline (a ramp's sides as much as a cliff's, and
        // on along the tails where the drop gives out, sinking into the ground): every
        // segment of the run is theirs.
        let rock = &mut faces[kit_index];
        let before = rock.pieces.len();
        if let Some(line) = run_line(segments, &run, closed) {
            rocks_along(
                &input.kits[kit_index].rocks,
                &line,
                &edges,
                input.ground,
                input.stretches,
                &mut rock.pieces,
                &mut slabs[kit_index].pieces,
            );
        }
        if rock.pieces.len() > before {
            for &i in &run {
                covered[i] = true;
            }
        }
    }
    faces.extend(slabs);
    Placed {
        layout: RockLayout {
            kits: faces.into_iter().filter(|k| !k.pieces.is_empty()).collect(),
        },
        covered,
    }
}

/// Metres a face rock's top stands under the plateau (under the lip slabs): close enough
/// that the wall's sheet never shows between them.
const FACE_UNDER: f32 = 0.15;
/// Metres a lip slab's highest point stands over the plateau before the rock shader planes
/// it (`vs_rock`): whatever of the model stands above its plane lies flat on it.
const SLAB_RISE: f32 = 0.15;
/// Metres a lip slab's planed top lies over the plateau (and the wall's top, 1 cm over it):
/// painted with the ground up to its line, it reads as the ground there, and as stone past
/// it, behind the wall's edge too (D193).
const LIP_LIFT: f32 = 0.02;
/// Metres between the tops of overlapping lip slabs (eight steps), so one always lies over
/// the other.
const SLAB_ORDER: f32 = 0.0003;
/// The share of its width a lip slab reaches out over the wall's line.
const LIP_OVER: f32 = 0.35;
/// The share of its width over which a lip slab's top fades from the ground to its own
/// stone past the wall's line.
const LIP_FADE: f32 = 0.25;
/// The share of its width by which a lip slab's reach out over the face varies, slab by slab
/// (from 40 % of it back to 60 % of it further out).
const LIP_JUT: f32 = 0.3;
/// How much of the lip's jut past (or back from) its usual the ground's line follows.
const LIP_GRASS: f32 = 2.0;
/// Metres between the samples of how far a wall's slabs jut out, and how many samples each
/// side the smoothing averages over (twice).
const REACH_STEP: f32 = 0.25;
/// Metres the ground's line moves back behind the curve, and out past it, at most.
const REACH_BACK: f32 = 0.4;
const REACH_OUT: f32 = 1.2;
/// How much a wall's top must change its fall per metre (a ramp's head or foot) for its
/// curve to keep a corner there.
const RAMP_TURN: f32 = 0.08;
const REACH_SMOOTH: usize = 4;
/// Metres a rubble rock sinks into the ground at the foot.
const RUBBLE_SINK: f32 = 0.3;
/// Metres behind a wall's line where a rock kit reads the ground its top follows (past the
/// cell the drop falls through), and metres before it where it reads the ground below.
const TOP_BEHIND: f32 = 1.3;
const DROP_BEFORE: f32 = 0.8;
/// The least drop that takes face rocks, lip slabs and rubble (a ramp's side runs out
/// under them).
const FACE_LEAST: f32 = 0.2;
const LIP_LEAST: f32 = 0.3;
const RUBBLE_LEAST: f32 = 1.2;
/// The face rocks filling a drop below the top row (ZeroSpace's Canyon): the least drop
/// under a row that takes them, the share of stations that do, and how far under the top
/// row's top theirs lie (metres).
const FILL_LEAST: f32 = 1.5;
const FILL_SHARE: f32 = 0.6;
const FILL_DOWN: std::ops::Range<f32> = 1.5..2.8;

/// `line` smoothed into a curve, so rocks follow the wall's line, never the cells' steps:
/// resampled every metre (so a corner rounds over about a metre, however long its sides),
/// then cut at its corners (Chaikin's, twice; the ends kept). Where its top starts or stops
/// falling (a ramp's head and foot) it keeps its corner, so a ramp's side stays one straight
/// edge.
fn smooth(line: &Line) -> Line {
    let length = line.length();
    let steps = (length.ceil() as usize).max(1);
    let samples: Vec<Node> = (0..=steps)
        .map(|k| line.at(length * k as f32 / steps as f32))
        .collect();
    let fall = |a: &Node, b: &Node| (b.top - a.top) / (b.p - a.p).length().max(1e-4);
    let mut cuts = vec![0];
    for k in 1..samples.len().saturating_sub(1) {
        let (before, after) = (
            fall(&samples[k - 1], &samples[k]),
            fall(&samples[k], &samples[k + 1]),
        );
        if (after - before).abs() > RAMP_TURN {
            cuts.push(k);
        }
    }
    cuts.push(samples.len() - 1);
    let mut out: Vec<Node> = Vec::with_capacity(samples.len() * 4);
    for pair in cuts.windows(2) {
        let mut nodes = samples[pair[0]..=pair[1]].to_vec();
        for _ in 0..2 {
            if nodes.len() < 3 {
                break;
            }
            let mut cut = Vec::with_capacity(nodes.len() * 2);
            cut.push(nodes[0]);
            for pair in nodes.windows(2) {
                let (a, b) = (pair[0], pair[1]);
                let mix = |u: f32| Node {
                    p: a.p + (b.p - a.p) * u,
                    top: a.top + (b.top - a.top) * u,
                    drop: a.drop + (b.drop - a.drop) * u,
                };
                cut.push(mix(0.25));
                cut.push(mix(0.75));
            }
            cut.push(nodes[nodes.len() - 1]);
            nodes = cut;
        }
        if !out.is_empty() {
            nodes.remove(0);
        }
        out.extend(nodes);
    }
    Line::new(out)
}

/// Four points of `line` from arc length `from` to `to`, its corners between them kept (the
/// two nearest the middle where there are more): a rock's own stretch of its wall's line.
fn span_points(line: &Line, from: f32, to: f32) -> [Vec2; 4] {
    let (a, b) = (line.at(from).p, line.at(to).p);
    let middle = (from + to) * 0.5;
    let mut inside: Vec<(f32, Vec2)> = line
        .arc
        .iter()
        .zip(&line.nodes)
        .filter(|(s, _)| **s > from + 0.05 && **s < to - 0.05)
        .map(|(s, n)| (*s, n.p))
        .collect();
    while inside.len() > 2 {
        let far = if (inside[0].0 - middle).abs() >= (inside[inside.len() - 1].0 - middle).abs() {
            0
        } else {
            inside.len() - 1
        };
        inside.remove(far);
    }
    match inside.as_slice() {
        [] => [a, a.lerp(b, 1.0 / 3.0), a.lerp(b, 2.0 / 3.0), b],
        [c] => [a, c.1, c.1, b],
        [c, d, ..] => [a, c.1, d.1, b],
    }
}

/// The wall's own top (the run's unsmoothed line) nearest `p`.
fn top_near(line: &Line, p: Vec2) -> f32 {
    let mut best = (f32::MAX, line.nodes[0].top);
    for pair in line.nodes.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let ab = b.p - a.p;
        let u = ((p - a.p).dot(ab) / ab.length_squared().max(1e-6)).clamp(0.0, 1.0);
        let d = (p - (a.p + ab * u)).length_squared();
        if d < best.0 {
            best = (d, a.top + (b.top - a.top) * u);
        }
    }
    best.1
}

/// A lip slab's footprint on the ground: its middle, its model x axis and its half sizes
/// along x and z.
struct Footprint {
    centre: Vec2,
    axis: Vec2,
    half: Vec2,
}

impl Footprint {
    /// How far past `point` the slab reaches along `outward` on the line through it, if it
    /// crosses that line.
    fn reach(&self, point: Vec2, outward: Vec2) -> Option<f32> {
        let side = Vec2::new(-self.axis.y, self.axis.x);
        let rel = point - self.centre;
        let (mut lo, mut hi) = (f32::NEG_INFINITY, f32::INFINITY);
        for (axis, half) in [(self.axis, self.half.x), (side, self.half.y)] {
            let (base, rate) = (rel.dot(axis), outward.dot(axis));
            if rate.abs() < 1e-6 {
                if base.abs() > half {
                    return None;
                }
                continue;
            }
            let (a, b) = ((-half - base) / rate, (half - base) / rate);
            lo = lo.max(a.min(b));
            hi = hi.min(a.max(b));
        }
        (hi >= lo).then_some(hi)
    }
}

/// One rock of a rock kit stood at `centre` (x, z), turned `yaw`, scaled `scale`, its top
/// at `top` (its model's highest point there) and tilted with the wall's top where it rises
/// `grade` metres a metre (a ramp's side); a lip slab with its wall line
/// (`RockPiece::edge`).
#[allow(clippy::too_many_arguments)]
fn rock_piece(
    rock: &KitRock,
    centre: Vec2,
    yaw: f32,
    scale: f32,
    top: f32,
    drop: f32,
    grade: Vec2,
    edge: Option<RockEdge>,
) -> RockPiece {
    let along = Vec2::from_angle(yaw) * scale;
    let out = Vec2::new(-along.y, along.x);
    let middle = Vec2::new(
        (rock.min[0] + rock.max[0]) * 0.5,
        (rock.min[2] + rock.max[2]) * 0.5,
    );
    let origin = centre - along * middle.x - out * middle.y;
    RockPiece {
        model: rock.model.clone(),
        origin,
        along,
        top: top - grade.dot(centre - origin),
        drop,
        grade,
        // y = top + offset·k with k = scale: the model's highest point at `top`.
        offset: -rock.max[1],
        nominal: (drop + canopy_render::terrain::rocks::FOOT_SINK) / scale,
        lift: 0.0,
        edge,
    }
}

/// A rock kit's rocks along one run (D193): the run smoothed into a curve, then walked
/// continuously: face rocks about `face_step` apart (any turn, their fronts on the curve,
/// tops just under the plateau, sunk under the foot, a row more for each further level),
/// lip slabs about `lip_step` apart along it into `slabs` (tops level with the plateau,
/// reaching out over the face, each with its wall line), rubble along the foot. Each
/// rock's choice, turn, size and spacing come from a hash of where it stands.
fn rocks_along(
    kit: &KitRocks,
    line: &Line,
    edges: &Edges,
    ground: Option<&super::Heights>,
    stretches: &Stretches,
    out: &mut Vec<RockPiece>,
    slabs: &mut Vec<RockPiece>,
) {
    use std::f32::consts::TAU;
    if kit.face.is_empty() {
        return;
    }
    let curve = follow(smooth(line), edges);
    let length = curve.length();
    let way = |s: f32| {
        let tangent = (curve.at(s + 0.4).p - curve.at(s - 0.4).p).normalize_or(Vec2::X);
        (tangent, Vec2::new(-tangent.y, tangent.x))
    };
    // The wall's top at `s`: its own line's (smoothing rounds a ramp's corner down), or the
    // ground behind it where that stands higher, as along a tail (where the line sinks on
    // into the ground past the wall's end, but a ramp's own edge runs on down to its foot):
    // the rocks and the lip follow the ground's real edge to where it meets the ground below.
    let top_of = |s: f32| {
        let p = curve.at(s).p;
        let own = top_near(line, p);
        match ground {
            Some(g) => {
                let behind = p - way(s).1 * TOP_BEHIND;
                own.max(g.at(behind.x, behind.y))
            }
            None => own,
        }
    };
    // The wall's drop at `s`: its line's, or what is left of it over the ground before it
    // (along a tail, down to none at a ramp's foot).
    let drop_of = |s: f32| {
        let at = curve.at(s);
        match ground {
            Some(g) => {
                let before = at.p + way(s).1 * DROP_BEFORE;
                at.drop.min((top_of(s) - g.at(before.x, before.y)).max(0.0))
            }
            None => at.drop,
        }
    };
    // The curve's point at `s` with the wall's top and drop there, its direction and the way
    // out.
    let frame = |s: f32| {
        let mut at = curve.at(s);
        at.top = top_of(s);
        at.drop = drop_of(s);
        let (tangent, outward) = way(s);
        (at, tangent, outward)
    };
    // How fast the wall's top rises along it, as a slope over the ground: a ramp's side
    // tilts its rocks with its fall.
    let grade = |s: f32, tangent: Vec2| {
        let (a, b) = ((s - 0.5).max(0.0), (s + 0.5).min(length));
        if b - a < 0.1 {
            return Vec2::ZERO;
        }
        tangent * ((top_of(b) - top_of(a)) / (b - a))
    };
    // How far a rock at `s` tilted with a ramp's side (`slope`, reaching `radius`) must sink
    // so its uphill end stays under the wall's top there: past a ramp's head the tilt would
    // carry it up through the flat plateau.
    let sink = |s: f32, slope: Vec2, radius: f32, tangent: Vec2| {
        let rise = slope.length();
        if rise < 1e-3 {
            return 0.0;
        }
        let up = if slope.dot(tangent) > 0.0 {
            s + radius
        } else {
            s - radius
        };
        (top_of(s) + rise * radius - top_of(up.clamp(0.0, length))).max(0.0)
    };
    // Where each rock stands along the wall comes from the place alone; which rock, its
    // turn, size and jut also from the seed of the outline's stretch there (D191), so a
    // reroll changes that stretch's rocks and no other's.
    let spaced = |p: Vec2, salt: i64| hash(&[(p.x * 16.0) as i64, (p.y * 16.0) as i64, salt]);
    let hashed = |p: Vec2, salt: i64| match stretches.seed_at(p.x, p.y) {
        0 => spaced(p, salt),
        seed => hash(&[
            (p.x * 16.0) as i64,
            (p.y * 16.0) as i64,
            salt,
            i64::from(seed),
        ]),
    };
    let pick = |list: &[KitRock], h: u64| list[(h % list.len() as u64) as usize].clone();
    let extent = |r: &KitRock| {
        [
            r.max[0] - r.min[0],
            r.max[1] - r.min[1],
            r.max[2] - r.min[2],
        ]
    };
    // Face rocks (ZeroSpace's Canyon, measured): one row of the same rock about once a metre,
    // tops just under the plateau, centres back from the edge so their fronts stand just
    // past it; under most of them another at the same setback with its top lower down the
    // drop, filling the face to the foot; a row more for each further level.
    let mut s = kit.face_step * 0.3;
    while s < length {
        let (at, tangent, outward) = frame(s);
        let step = kit.face_step * (0.8 + 0.4 * unit(spaced(at.p, 1), 32));
        // No skirt on this stretch (D191's setting): the wall is its plain sheet.
        if at.drop < FACE_LEAST || !stretches.skirt_at(at.p.x, at.p.y) {
            s += step;
            continue;
        }
        let slope = grade(s, tangent);
        let rows = ((at.drop - 0.3) / LEVEL).ceil().max(1.0) as usize;
        for row in 0..rows {
            let top = at.top - FACE_UNDER - row as f32 * LEVEL * 0.95;
            let below = (at.drop - row as f32 * LEVEL).min(LEVEL);
            for layer in 0..2 {
                let f = hashed(at.p, 4 + 2 * row as i64 + layer);
                if layer == 1 && (below < FILL_LEAST || unit(f, 48) > FILL_SHARE) {
                    continue;
                }
                let rock = pick(&kit.face, f);
                let [w, ht, d] = extent(&rock);
                let scale = kit.face_height / ht.max(0.1) * (0.9 + 0.2 * unit(f, 8));
                let radius = w.max(d) * scale * 0.5;
                let centre = at.p - outward * (radius * 0.55 - 0.15 * unit(f, 24))
                    + tangent * (0.3 * (unit(f, 40) - 0.5));
                let top = if layer == 0 {
                    top
                } else {
                    top - FILL_DOWN.start - (FILL_DOWN.end - FILL_DOWN.start) * unit(f, 56)
                } - sink(s, slope, radius, tangent);
                // Its wall's line over its own stretch: nothing of it is drawn behind that
                // line, on the ground's side (it lies under the ground there).
                let along = project(line, at.p, tangent);
                let reach = radius * 1.5 + 0.5;
                out.push(rock_piece(
                    &rock,
                    centre,
                    unit(f, 16) * TAU,
                    scale,
                    top,
                    at.drop,
                    slope,
                    Some(RockEdge {
                        points: span_points(line, along - reach, along + reach),
                        reach: [0.0; 4],
                        tops: [0.0; 4],
                        fade: 0.0,
                    }),
                ));
            }
        }
        s += step;
    }
    // Lip slabs, model z out over the drop, tilted with a ramp's side as the wall's top is.
    if !kit.lip.is_empty() {
        // First where each lies: (its arc length, its footprint, the slab).
        let mut laid: Vec<(f32, Footprint, RockPiece)> = Vec::new();
        let mut s = kit.lip_step * 0.4;
        while s < length {
            let (at, tangent, outward) = frame(s);
            let h = hashed(at.p, 2);
            let slope = grade(s, tangent);
            if at.drop < LIP_LEAST {
                s += kit.lip_step * (0.85 + 0.3 * unit(spaced(at.p, 2), 32));
                continue;
            }
            let rock = pick(&kit.lip, h);
            let [w, _, d] = extent(&rock);
            let scale = kit.lip_width / w.max(0.1) * (0.9 + 0.2 * unit(h, 8));
            let across = d * scale;
            // Turned any way, as laid stones are; its middle back from the line by as much
            // as it reaches out past it, each by its own amount, so the lip's line wanders.
            let yaw = tangent.to_angle() + unit(h, 16) * TAU;
            let jut = (unit(h, 40) - 0.4) * LIP_JUT * across;
            let centre = at.p - outward * (across * (0.5 - LIP_OVER) - jut);
            // Its top at the wall's top, tilted with it along a ramp's side, the model raised a
            // little past it (never its underside): the shader planes its top onto the wall's
            // top surface.
            let mut slab = rock_piece(
                &rock,
                centre,
                yaw,
                scale,
                at.top + LIP_LIFT,
                at.drop,
                slope,
                None,
            );
            slab.lift = SLAB_RISE;
            let footprint = Footprint {
                centre,
                axis: Vec2::from_angle(yaw),
                half: Vec2::new(w * scale * 0.5, across * 0.5),
            };
            laid.push((s, footprint, slab));
            s += kit.lip_step * (0.85 + 0.3 * unit(spaced(at.p, 2), 32));
        }
        // How far the slabs stick out past the curve, every quarter metre along it,
        // smoothed: the ground's line runs along the wall's curve, out past it by as much as
        // the lip juts past its usual and back behind it where the lip sits back, changing
        // continuously along the wall.
        let samples = (length / REACH_STEP).ceil() as usize + 1;
        let mut jut: Vec<Option<f32>> = (0..samples)
            .map(|k| {
                let s = (k as f32 * REACH_STEP).min(length);
                let (at, _, outward) = frame(s);
                laid.iter()
                    .filter(|(si, f, _)| (si - s).abs() < f.half.length() + 0.5)
                    .filter_map(|(_, f, _)| f.reach(at.p, outward))
                    .reduce(f32::max)
            })
            .collect();
        let known: Vec<f32> = jut.iter().flatten().copied().collect();
        if !known.is_empty() {
            let mut sorted = known.clone();
            sorted.sort_by(f32::total_cmp);
            let usual = sorted[sorted.len() / 2];
            for v in &mut jut {
                v.get_or_insert(usual);
            }
            let mut extra: Vec<f32> = jut.iter().map(|v| v.unwrap_or(usual)).collect();
            for _ in 0..2 {
                extra = (0..samples)
                    .map(|k| {
                        let (a, b) = (
                            k.saturating_sub(REACH_SMOOTH),
                            (k + REACH_SMOOTH).min(samples - 1),
                        );
                        extra[a..=b].iter().sum::<f32>() / (b - a + 1) as f32
                    })
                    .collect();
            }
            let reach = |s: f32| {
                let u = (s / REACH_STEP).clamp(0.0, (samples - 1) as f32);
                let k = (u.floor() as usize).min(samples.saturating_sub(2));
                let t = u - k as f32;
                let v = extra[k] + (extra[(k + 1).min(samples - 1)] - extra[k]) * t;
                ((v - usual) * LIP_GRASS).clamp(-REACH_BACK, REACH_OUT)
            };
            // Each slab carries its wall's line over its own stretch (its corners exact, so a
            // bay or a tongue a block wide keeps its shape), with the reach and the wall's
            // top at each point, so overlapping slabs agree, round corners too.
            for (index, (si, footprint, mut slab)) in laid.into_iter().enumerate() {
                let half = footprint.half.length() + 0.25;
                let along = project(line, curve.at(si).p, way(si).0);
                let points = span_points(line, along - half, along + half);
                let on_curve = points.map(|p| project(&curve, p, Vec2::ZERO));
                // Overlapping slabs a hair apart, so one always lies over the other.
                let order = (index % 8) as f32 * SLAB_ORDER;
                slab.edge = Some(RockEdge {
                    points,
                    reach: on_curve.map(&reach),
                    tops: on_curve.map(|s| top_of(s) + LIP_LIFT + order),
                    fade: footprint.half.y * 2.0 * LIP_FADE,
                });
                slabs.push(slab);
            }
        }
    }
    // Rubble along the foot.
    if !kit.rubble.is_empty() {
        let mut s = kit.rubble_step * 0.5;
        while s < length {
            let (at, _, outward) = frame(s);
            let h = hashed(at.p, 3);
            if at.drop < RUBBLE_LEAST || !stretches.skirt_at(at.p.x, at.p.y) {
                s += kit.rubble_step * (0.6 + 0.8 * unit(spaced(at.p, 3), 32));
                continue;
            }
            let rock = pick(&kit.rubble, h);
            let [w, ht, d] = extent(&rock);
            let size = 0.8 + 1.2 * unit(h, 8);
            let scale = size / w.max(d).max(0.1);
            let centre = at.p + outward * (0.4 + 1.0 * unit(h, 16));
            let top = at.top - at.drop - RUBBLE_SINK + ht * scale;
            out.push(rock_piece(
                &rock,
                centre,
                unit(h, 24) * TAU,
                scale,
                top,
                at.drop,
                Vec2::ZERO,
                None,
            ));
            s += kit.rubble_step * (0.6 + 0.8 * unit(spaced(at.p, 3), 32));
        }
    }
}

/// The arc length along `line` of the point nearest `p` on a side running the way of
/// `direction` (so a run passing close by itself, a narrow tongue's two sides, finds its
/// own side).
fn project(line: &Line, p: Vec2, direction: Vec2) -> f32 {
    let d = direction.normalize_or_zero();
    let mut best = (f32::MAX, 0.0);
    for k in 0..line.nodes.len() - 1 {
        let (a, b) = (line.nodes[k].p, line.nodes[k + 1].p);
        let ab = b - a;
        if d != Vec2::ZERO && ab.normalize_or_zero().dot(d) < 0.3 {
            continue;
        }
        let t = ((p - a).dot(ab) / ab.length_squared().max(1e-8)).clamp(0.0, 1.0);
        let distance = (a + ab * t - p).length_squared();
        if distance < best.0 {
            best = (distance, line.arc[k] + t * ab.length());
        }
    }
    best.1
}

#[cfg(test)]
pub(super) mod tests {
    use super::super::{Heights, classify, cliffs, contours, mitre, tails};
    use super::*;
    use canopy_content::map::blocks::{Block, BlockKind, Blocks, Cut};
    use canopy_render::environment::BlockLook;
    use canopy_render::terrain::rocks::{PieceModel, transform, triangles};
    use glam::Vec3;

    /// Flat level-1 ground of 4 m blocks for a 128-cell map: the scenes here are laid out a
    /// block per 4 × 4 cells, then refined to the map's blocks (`Blocks::refined`).
    pub(in super::super) fn coarse() -> Blocks {
        let side = Blocks::flat(128).side / 4;
        Blocks {
            side,
            columns: vec![Block::ground(1); (side * side) as usize],
            shape: None,
            ramps: Vec::new(),
            outlines: Vec::new(),
            curves: Default::default(),
            base: None,
        }
    }

    /// How tall each stand-in rock of [`recipe`] is: a box a metre across ([`model`]).
    fn rock_height(name: &str) -> f32 {
        match name {
            "face" => 1.0,
            "lip" => 0.2,
            _ => 0.5,
        }
    }

    /// A rock kit of one face rock, one lip slab and one rubble rock.
    pub(in super::super) fn recipe() -> BlockLook {
        let rock = |model: &str| {
            serde_json::json!({"model": model, "min": [-0.5, 0.0, -0.5], "max": [0.5, rock_height(model), 0.5]})
        };
        serde_json::from_value(serde_json::json!({
            "cliff": {"albedo": "a", "tile": 4, "roughness": 0.8},
            "kit": {"rocks": {"face": [rock("face")], "lip": [rock("lip")], "rubble": [rock("rubble")]},
                    "rock": {"albedo": "r", "band": 6, "tile": 6, "roughness": 0.8}}
        }))
        .unwrap()
    }

    /// A rock's stand-in: a closed box a metre across, as tall as [`rock_height`] says.
    fn model(name: &str) -> PieceModel {
        let h = rock_height(name);
        let positions: Vec<Vec3> = (0..8)
            .map(|i| {
                Vec3::new(
                    if i & 1 == 0 { -0.5 } else { 0.5 },
                    if i & 2 == 0 { 0.0 } else { h },
                    if i & 4 == 0 { -0.5 } else { 0.5 },
                )
            })
            .collect();
        let indices = vec![
            0, 1, 3, 0, 3, 2, 4, 6, 7, 4, 7, 5, 0, 4, 5, 0, 5, 1, 2, 3, 7, 2, 7, 6, 0, 2, 6, 0, 6,
            4, 1, 5, 7, 1, 7, 3,
        ];
        PieceModel {
            normals: vec![Vec3::Y; positions.len()],
            colors: vec![Vec3::ONE; positions.len()],
            positions,
            indices,
            ..Default::default()
        }
    }

    /// The clean walls' triangles and the kits' layout for `blocks`.
    fn walls(blocks: &Blocks) -> (usize, RockLayout) {
        let terrain = blocks.terrain(128);
        let side = terrain.vertices() as usize;
        let heights = Heights {
            bytes: &terrain.heights.0,
            side,
        };
        let cells = classify(blocks, terrain.span() as usize);
        let (meshes, _, _, rocks, _, _) = cliffs(&heights, &heights, &cells, None, &recipe());
        let clean = meshes.iter().map(|m| m.indices.len() / 3).sum();
        (clean, rocks.unwrap_or_default())
    }

    /// A circle outline at level 2 (D191) makes a round plateau: the generator's walls run
    /// round it, their tops (where the plateau's walkable ground ends) within about half a
    /// metre of the curve; each wall falls in the metre beyond.
    #[test]
    fn a_circle_outline_walls_follow_its_curve() {
        use canopy_content::map::outline::{Outline, OutlineKind};
        let (cx, cz, r) = (63.4f32, 61.8f32, 21.0f32);
        let outline = Outline {
            id: "hill".into(),
            points: (0..10)
                .map(|i| {
                    let a = i as f32 / 10.0 * std::f32::consts::TAU;
                    [cx + r * a.cos(), cz + r * a.sin()]
                })
                .collect(),
            sharp: Vec::new(),
            level: 2,
            kind: OutlineKind::Ground,
            settings: Default::default(),
        };
        // The curve's distance from the middle by angle.
        let mut polar: Vec<(f32, f32)> = outline
            .curve()
            .iter()
            .map(|s| {
                let (dx, dz) = (s.p[0] as f32 - cx, s.p[1] as f32 - cz);
                (dz.atan2(dx), (dx * dx + dz * dz).sqrt())
            })
            .collect();
        polar.sort_by(|a, b| a.0.total_cmp(&b.0));
        let past = |p: Vec2| {
            let (dx, dz) = (p.x - cx, p.y - cz);
            let k = polar
                .partition_point(|q| q.0 < dz.atan2(dx))
                .min(polar.len() - 1);
            (dx * dx + dz * dz).sqrt() - polar[k].1
        };
        let mut blocks = Blocks::flat(128);
        blocks.outlines = vec![outline];
        blocks.lay_outlines();
        let terrain = blocks.terrain(128);
        let side = terrain.vertices() as usize;
        let heights = Heights {
            bytes: &terrain.heights.0,
            side,
        };
        let cells = classify(&blocks, terrain.span() as usize);
        let segments = contours(&heights, &heights, &cells, side, &|_| false);
        assert!(segments.len() > 60, "{} walls", segments.len());
        // Each wall's top edge, at its middle: as far behind the contour between its low
        // and high vertices as its face lies before it.
        let (low, high) = segments
            .iter()
            .map(|sg| past((sg.a + sg.b) - sg.face_at(0.5)))
            .fold((f32::MAX, f32::MIN), |(l, h), d| (l.min(d), h.max(d)));
        assert!(
            low > -0.55 && high < 0.55,
            "the walls' tops run {low} to {high} m from the curve"
        );
    }

    /// An outline's seed (D191) changes a rock kit's rocks along its own stretch only: an
    /// outline laid where the blocks already are leaves them as they were until a stretch
    /// is rerolled, and then only the rocks along it change; and a stretch without its skirt
    /// has a plain wall under its lip.
    #[test]
    fn an_outline_reroll_changes_the_rocks_of_its_stretch_alone() {
        use canopy_content::map::outline::{Outline, OutlineKind};
        let rock = |model: &str, top: f32| serde_json::json!({"model": model, "min": [-0.5, 0.0, -0.5], "max": [0.5, top, 0.5]});
        let recipe: BlockLook = serde_json::from_value(serde_json::json!({
            "cliff": {"albedo": "a", "tile": 4, "roughness": 0.8},
            "kit": {"rocks": {"face": [rock("face-a", 1.0), rock("face-b", 1.2)],
                              "lip": [rock("lip", 0.2)], "rubble": [rock("rubble", 0.5)]},
                    "rock": {"albedo": "r", "band": 6, "tile": 6, "roughness": 0.8}}
        }))
        .unwrap();
        // A square plateau 40 m across, two levels up, drawn as an outline of corners.
        let mut outline = Outline {
            id: "mesa".into(),
            points: vec![[40.0, 40.0], [80.0, 40.0], [80.0, 80.0], [40.0, 80.0]],
            sharp: vec![0, 1, 2, 3],
            level: 3,
            kind: OutlineKind::Ground,
            settings: Default::default(),
        };
        let lay = |outline: &Outline| {
            let mut blocks = Blocks::flat(128);
            blocks.outlines = vec![outline.clone()];
            blocks.lay_outlines();
            let terrain = blocks.terrain(128);
            let heights = Heights {
                bytes: &terrain.heights.0,
                side: terrain.vertices() as usize,
            };
            let cells = classify(&blocks, terrain.span() as usize);
            let (_, _, _, rocks, _, _) = cliffs(&heights, &heights, &cells, None, &recipe);
            let mut rocks: Vec<(String, [f32; 4], [f32; 4])> = rocks
                .unwrap_or_default()
                .kits
                .into_iter()
                .flat_map(|k| k.pieces)
                .map(|p| {
                    let rows = transform(&p);
                    (p.model, rows[0], rows[2])
                })
                .collect();
            rocks.sort_by(|a, b| a.1[3].total_cmp(&b.1[3]).then(a.2[3].total_cmp(&b.2[3])));
            rocks
        };
        let before = lay(&outline);
        assert!(before.len() > 80, "{} rocks", before.len());
        // The north side (z = 40, from point 0 to 1) rerolled.
        outline.reroll(0);
        let after = lay(&outline);
        let north = |r: &(String, [f32; 4], [f32; 4])| r.2[3] < 45.0;
        let (kept_before, kept_after): (Vec<_>, Vec<_>) = (
            before.iter().filter(|r| !north(r)).collect(),
            after.iter().filter(|r| !north(r)).collect(),
        );
        assert_eq!(kept_before, kept_after, "the other sides keep their rocks");
        let (was, now): (Vec<_>, Vec<_>) = (
            before.iter().filter(|r| north(r)).collect(),
            after.iter().filter(|r| north(r)).collect(),
        );
        assert!(
            !was.is_empty() && was != now,
            "the north side's rocks change"
        );
        // The north side without its skirt (D193): its wall keeps its lip slabs, with no face
        // rocks or rubble; the other sides keep theirs.
        outline.set_skirt(0, false);
        let bare = lay(&outline);
        let skirt = |r: &&(String, [f32; 4], [f32; 4])| r.0 != "lip";
        // Along its middle, clear of the corners the side walls share.
        let middle = |r: &&(String, [f32; 4], [f32; 4])| north(r) && r.1[3] > 50.0 && r.1[3] < 70.0;
        assert!(
            !bare.iter().filter(middle).any(|r| skirt(&r)),
            "no rocks on the north wall"
        );
        assert!(
            bare.iter().filter(middle).any(|r| r.0 == "lip"),
            "its lip stays"
        );
        assert_eq!(
            bare.iter().filter(|r| !north(r)).collect::<Vec<_>>(),
            kept_after,
            "the other sides keep their rocks"
        );
    }

    /// A rock kit (D193) lays its own rocks along every wall: face rocks, lip slabs on top and
    /// rubble at the foot, the slabs' tops a little over the plateau, over the plain wall's
    /// sheet straight down from its top edge.
    #[test]
    fn a_rock_kit_lays_face_rocks_lip_slabs_and_rubble() {
        let recipe = recipe();
        let mut blocks = Blocks::flat(128);
        plateau(&mut blocks, 40, 40, 83, 83, 3);
        let terrain = blocks.terrain(128);
        let side = terrain.vertices() as usize;
        let heights = Heights {
            bytes: &terrain.heights.0,
            side,
        };
        let cells = classify(&blocks, terrain.span() as usize);
        let (meshes, caps, steep, rocks, _, rocky) = cliffs(&heights, &heights, &cells, None, &recipe);
        assert!(
            meshes.iter().any(|m| !m.indices.is_empty()),
            "a sheet straight down under the rocks"
        );
        assert!(
            caps.indices.is_empty(),
            "no top strip: its top is the ground's own (`ground_tops`)"
        );
        assert!(!steep.is_empty() && rocky.iter().all(|&r| r));
        let layout = rocks.expect("rocks laid");
        let count = |name: &str| {
            layout
                .kits
                .iter()
                .flat_map(|k| &k.pieces)
                .filter(|p| p.model == name)
                .count()
        };
        // The plateau's rim is about 4 × 44 m.
        assert!(
            count("face") > 120,
            "face rocks about a metre apart: {}",
            count("face")
        );
        assert!(
            count("lip") > 60,
            "lip slabs about two metres apart: {}",
            count("lip")
        );
        assert!(
            count("rubble") > 30,
            "rubble along the foot: {}",
            count("rubble")
        );
        let slabs = layout
            .kits
            .iter()
            .find(|k| k.tops == RockTops::Ground)
            .expect("slabs");
        assert!(
            slabs
                .pieces
                .iter()
                .all(|p| p.model == "lip" && p.edge.is_some())
        );
        for piece in &slabs.pieces {
            let rows = transform(piece);
            let top = piece.top;
            let highest = rows[1][3] + rows[1][1] * 0.2;
            assert!(
                (highest - (top + SLAB_RISE)).abs() < 1e-3,
                "raised past its top"
            );
            assert!(
                (top - (3.0 * LEVEL + LIP_LIFT)).abs() < 1e-3,
                "just over the plateau: {top}"
            );
        }
    }

    /// Plateau blocks from (x0, z0) to (x1, z1) (block columns, inclusive) at `level`.
    fn plateau(blocks: &mut Blocks, x0: i32, z0: i32, x1: i32, z1: i32, level: u8) {
        for z in z0..=z1 {
            for x in x0..=x1 {
                blocks.set(x, z, Block::ground(level));
            }
        }
    }

    /// Every model the layouts name, as its stand-in.
    fn models(layout: &RockLayout) -> BTreeMap<String, PieceModel> {
        layout
            .kits
            .iter()
            .flat_map(|k| &k.pieces)
            .map(|p| (p.model.clone(), model(&p.model)))
            .collect()
    }

    /// A mesa (outer corners), notched (inner corners), with a higher half (three-level
    /// walls meeting two-level ones): every wall takes rock, face rocks stacked down the
    /// taller drops.
    #[test]
    fn kits_cover_every_wall() {
        let mut blocks = coarse();
        plateau(&mut blocks, 8, 8, 15, 13, 2);
        plateau(&mut blocks, 11, 8, 12, 9, 1);
        plateau(&mut blocks, 8, 11, 11, 13, 4);
        let blocks = blocks.refined(4);
        let (segments, placed) = laid(&blocks);
        for (i, s) in segments.iter().enumerate().filter(|(_, s)| !s.tail) {
            assert!(placed.covered[i], "wall {i} at {} takes no rock", s.a);
        }
        let faces = &placed.layout.kits[0];
        assert_eq!(faces.tops, RockTops::Bare);
        // A face rock's top stands under its wall's top: on the nine-metre walls some stand
        // a row further down.
        let low = faces
            .pieces
            .iter()
            .filter(|p| p.model == "face" && p.drop > 8.0)
            .map(|p| transform(p)[1][3])
            .fold(f32::MAX, f32::min);
        assert!(low < 4.0 * LEVEL - 2.0, "rows stack down the drop: {low}");
    }

    /// A placed ramp (D160) standing before a cliff, glued to its face or half cut into
    /// it: each of its sides takes the cliff on round it as one wall of rock, from the
    /// plateau's edge to the ramp's foot, rocks standing along the side's whole length.
    #[test]
    fn ramps_before_a_cliff_take_its_rock_round_onto_their_sides() {
        use canopy_content::map::ramp::{self, Edges, Fall, Ramp};
        let mut blocks = coarse();
        let side = blocks.side as i32;
        // A plateau two levels up, its edge at world x 64.
        for z in 0..side {
            for x in 20..side {
                blocks.set(x, z, Block::ground(3));
            }
        }
        let mut blocks = blocks.refined(4);
        // Glued (its foot 16 cells out) and half cut in (8 out), each 12 cells wide.
        let cases = [(26, 0, 48.0), (74, 8, 56.0)];
        for (z, cut, _) in cases {
            let r = Ramp {
                x: 64,
                z,
                fall: Fall::W,
                width: 12,
                length: 16,
                cut,
                edges: Edges::Straight,
            };
            assert_eq!(
                ramp::fit(&blocks, &r, &ramp::occupied(&blocks, None)),
                Ok((3, 1))
            );
            blocks.ramps.push(r);
        }
        let (_, placed) = laid(&blocks);
        // Where the rocks stand: a stand-in's origin is its middle.
        let rocks: Vec<Vec2> = placed
            .layout
            .kits
            .iter()
            .flat_map(|k| &k.pieces)
            .map(|p| p.origin)
            .collect();
        for (z, cut, foot) in cases {
            // Each side's face, a cell outside the ramp.
            for face in [z as f32 - 7.0, z as f32 + 7.0] {
                let mut x = foot + 1.0;
                while x < 63.0 {
                    let stands = rocks
                        .iter()
                        .any(|p| (p.x - x).abs() < 1.5 && (p.y - face).abs() < 3.0);
                    assert!(
                        stands,
                        "ramp {z} (cut {cut}): no rock along its side at x {x}"
                    );
                    x += 0.5;
                }
            }
        }
    }

    /// A cliff meeting a slope (D128): its rocks run on into the slope's rows, sinking as
    /// the drop across them gives out, instead of ending in a cut where it begins.
    #[test]
    fn a_cliff_dies_into_the_slope_it_meets() {
        let mut blocks = coarse();
        let side = blocks.side as i32;
        for z in 0..side {
            for x in 20..side {
                blocks.set(x, z, Block::ground(2));
            }
        }
        let halo = canopy_content::map::MAP_HALO as f32;
        let rows = 10.0 * 4.0 - halo..20.0 * 4.0 - halo;
        let reach = |layout: &RockLayout| {
            layout.kits[0]
                .pieces
                .iter()
                .map(|p| p.origin)
                .filter(|p| rows.contains(&p.y))
                .map(|p| (p.y - rows.start).min(rows.end - p.y))
                .fold(0.0f32, f32::max)
        };
        for z in 10..20 {
            for x in 18..20 {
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
        let blocks = blocks.refined(4);
        let (_, layout) = walls(&blocks);
        let far = reach(&layout);
        assert!(far >= 2.0, "the cliff runs {far} m into the slope");
        assert!(far <= 13.0, "the cliff runs on across the slope: {far} m");
        let sunk = tails_sunk(&blocks);
        assert!(
            sunk.iter().any(|&d| d > 0.2),
            "its rocks sink into the slope: tails sunk {sunk:?}"
        );
        let (_, again) = walls(&blocks);
        assert_eq!(layout, again, "the same blocks give the same rocks");
    }

    /// How far each tail's far end has sunk under the ground there (metres), with its drop
    /// the same along it as at the wall it ends.
    fn tails_sunk(blocks: &Blocks) -> Vec<f32> {
        let terrain = blocks.terrain(128);
        let side = terrain.vertices() as usize;
        let heights = Heights {
            bytes: &terrain.heights.0,
            side,
        };
        let (segments, _) = laid(blocks);
        segments
            .iter()
            .filter(|s| s.tail)
            .map(|s| {
                let drops = [0, 1].map(|e| s.top[e] - s.bottom[e]);
                assert!(
                    (drops[0] - drops[1]).abs() < 1e-3,
                    "a tail keeps its wall's drop: {drops:?}"
                );
                // Where the tail reads its ground: half a metre behind its line.
                [s.a, s.b]
                    .iter()
                    .zip(s.top)
                    .map(|(&p, top)| {
                        let high = p - s.down * 0.5;
                        heights.at(high.x, high.y) - top
                    })
                    .fold(f32::MIN, f32::max)
            })
            .collect()
    }

    /// The segments as [`cliffs`] lays them (mitred, tailed, rounded) and the kit's rocks on
    /// them.
    fn laid(blocks: &Blocks) -> (Vec<Segment>, Placed) {
        let terrain = blocks.terrain(128);
        let side = terrain.vertices() as usize;
        let heights = Heights {
            bytes: &terrain.heights.0,
            side,
        };
        let cells = classify(blocks, terrain.span() as usize);
        let recipe = recipe();
        let mut segments = contours(&heights, &heights, &cells, side, &|_| true);
        mitre(&mut segments);
        let mut looks = vec![0; segments.len()];
        let stands = vec![true; segments.len()];
        tails(&mut segments, &mut looks, &stands, &heights);
        let kit_of = vec![Some(0); segments.len()];
        round(&mut segments, &kit_of);
        let placed = place(&Input {
            segments: &segments,
            kit_of,
            kits: vec![recipe.kit.as_ref().unwrap()],
            ground: None,
            stretches: &cells.stretches,
            curves: &cells.curves,
        });
        (segments, placed)
    }

    /// Where a ray from `origin` along `direction` (unit) meets triangle `t`.
    fn hit(origin: Vec3, direction: Vec3, t: &[Vec3; 3]) -> Option<f32> {
        let (e1, e2) = (t[1] - t[0], t[2] - t[0]);
        let p = direction.cross(e2);
        let det = e1.dot(p);
        if det.abs() < 1e-7 {
            return None;
        }
        let s = origin - t[0];
        let u = s.dot(p) / det;
        let q = s.cross(e1);
        let v = direction.dot(q) / det;
        (u >= -1e-4 && v >= -1e-4 && u + v <= 1.0001).then(|| e2.dot(q) / det)
    }

    /// A mesa thirteen levels tall, its corners cut, with a notch at a floor one level
    /// over the ground: the notch floor's wall ends against the mesa's on both sides
    /// (a T). It faces its own low side there and lies in one line with the rest of its
    /// wall, and rock stands before every wall through its whole height.
    #[test]
    fn tall_walls_and_the_low_walls_ending_on_them_stay_covered() {
        let mut blocks = coarse();
        plateau(&mut blocks, 6, 4, 17, 9, 14);
        plateau(&mut blocks, 11, 8, 12, 9, 2);
        for (x, z, cut) in [
            (6, 4, Cut::NorthWest),
            (17, 4, Cut::NorthEast),
            (17, 9, Cut::SouthEast),
            (6, 9, Cut::SouthWest),
            (10, 9, Cut::SouthEast),
            (13, 9, Cut::SouthWest),
        ] {
            blocks.set(
                x,
                z,
                Block {
                    cut,
                    ..Block::ground(14)
                },
            );
        }
        let blocks = blocks.refined(4);
        let (segments, placed) = laid(&blocks);
        let triangles: Vec<[Vec3; 3]> = placed
            .layout
            .kits
            .iter()
            .flat_map(|kit| triangles(kit, &models(&placed.layout)))
            .collect();
        // By half-metre rows of height.
        let mut rows: BTreeMap<i32, Vec<usize>> = BTreeMap::new();
        for (i, t) in triangles.iter().enumerate() {
            let lo = t.iter().map(|p| p.y).fold(f32::MAX, f32::min);
            let hi = t.iter().map(|p| p.y).fold(f32::MIN, f32::max);
            for r in (lo * 2.0).floor() as i32..=(hi * 2.0).floor() as i32 {
                rows.entry(r).or_default().push(i);
            }
        }
        let stems: Vec<&Segment> = segments.iter().filter(|s| s.stem).collect();
        assert_eq!(stems.len(), 2, "the notch's wall ends on the mesa's twice");
        for stem in stems {
            let next = segments
                .iter()
                .find(|s| !s.stem && (s.a == stem.b || s.b == stem.a) && s.top == stem.top)
                .expect("a stem carries on as its wall");
            assert!(
                stem.down.dot(next.down) > 0.9,
                "a stem faces the way its wall does: {:?} beside {:?}",
                stem.down,
                next.down
            );
        }
        // A point of another wall's face (one turned away from this one) within reach:
        // a ray there starts inside that wall's rock.
        let apart = |p: Vec2, a: Vec2, b: Vec2| {
            let t = ((p - a).dot(b - a) / (b - a).length_squared().max(1e-6)).clamp(0.0, 1.0);
            (p - (a + (b - a) * t)).length()
        };
        // The notch and the walls round its mouth.
        let near = |p: Vec2| p.x > 18.0 && p.x < 42.0 && p.y > 10.0 && p.y < 28.0;
        for (i, s) in segments.iter().enumerate() {
            if !near(s.a) || s.tail {
                continue;
            }
            assert!(placed.covered[i], "the kit covers wall {i}");
            for u in [0.25, 0.75] {
                let face = s.face_at(u);
                let (top, bottom) = (
                    s.top[0] + (s.top[1] - s.top[0]) * u,
                    s.bottom[0] + (s.bottom[1] - s.bottom[0]) * u,
                );
                let mut y = bottom + 0.4;
                while y < top - 0.6 {
                    let crowded = segments.iter().any(|o| {
                        o.down.dot(s.down) < 0.5
                            && y > o.bottom[0].min(o.bottom[1])
                            && y < o.top[0].max(o.top[1])
                            && apart(face, o.face_at(0.0), o.face_at(1.0)) < 0.5
                    });
                    if crowded {
                        y += 0.25;
                        continue;
                    }
                    let origin = Vec3::new(face.x + s.down.x * 4.0, y, face.y + s.down.y * 4.0);
                    let direction = Vec3::new(-s.down.x, 0.0, -s.down.y);
                    let found = rows.get(&((y * 2.0).floor() as i32)).is_some_and(|row| {
                        row.iter().any(|&t| {
                            hit(origin, direction, &triangles[t])
                                .is_some_and(|d| (0.0..=5.2).contains(&d))
                        })
                    });
                    assert!(found, "no rock before wall {i} at {face:?}, height {y}");
                    y += 0.25;
                }
            }
        }
    }
    /// A ramp cut half into a plateau, under a rock kit (D193): the plateau's wall turns
    /// into the notch with its top level, and the ramp's side below is a wall of its own,
    /// so no wall's top steps down a wall's height within a metre (which stood its slabs
    /// on end).
    #[test]
    fn a_rock_kits_wall_keeps_its_top_into_a_half_cut_ramps_notch() {
        use canopy_content::map::ramp::{Edges, Fall, Ramp};
        let mut blocks = coarse();
        let side = blocks.side as i32;
        for z in 0..side {
            for x in 20..side {
                blocks.set(x, z, Block::ground(2));
            }
        }
        let mut blocks = blocks.refined(4);
        blocks.ramps.push(Ramp {
            x: 64,
            z: 74,
            fall: Fall::W,
            width: 8,
            length: 8,
            cut: 4,
            edges: Edges::Straight,
        });
        let segments = laid(&blocks).0;
        let kit_of = vec![Some(0); segments.len()];
        let mut notch = false;
        for (_, run, closed) in chains(&segments, &kit_of) {
            let Some(line) = run_line(&segments, &run, closed) else {
                continue;
            };
            for pair in line.nodes.windows(2) {
                let (a, b) = (pair[0], pair[1]);
                assert!(
                    (a.top - b.top).abs() <= (a.p - b.p).length() + 0.05,
                    "a wall's top steps from {} to {} between {} and {}",
                    a.top,
                    b.top,
                    a.p,
                    b.p
                );
                // The plateau's wall (three metres) going on into the notch (less).
                notch |= (a.drop - 3.0).abs() < 0.05 && b.drop < 2.0 && a.top == b.top;
            }
        }
        assert!(notch, "the plateau's wall turns into the notch");
    }
    /// A natural ramp (D160) before a cliff: the cliff dies into its spill on either side,
    /// and no wall, rock or slab runs across its head, where the ramp's own fall would
    /// read as a drop.
    #[test]
    fn a_natural_ramps_head_stays_open() {
        use canopy_content::map::ramp::{Edges, Fall, Ramp};
        let mut blocks = coarse();
        let side = blocks.side as i32;
        for z in 0..side {
            for x in 20..side {
                blocks.set(x, z, Block::ground(2));
            }
        }
        let mut blocks = blocks.refined(4);
        // Its middle from z 70 to 78 at the cliff (x 64).
        blocks.ramps.push(Ramp {
            x: 64,
            z: 74,
            fall: Fall::W,
            width: 8,
            length: 8,
            cut: 0,
            edges: Edges::Natural,
        });
        let (segments, _) = laid(&blocks);
        let across = |p: Vec2| p.x > 58.0 && p.x < 66.0 && p.y > 70.5 && p.y < 77.5;
        for s in &segments {
            let middle = (s.a + s.b) * 0.5;
            assert!(
                !across(middle),
                "a wall crosses the ramp's head at {middle}"
            );
        }
        // The cliff on either side still runs on into the spill.
        assert!(
            segments.iter().any(|s| s.tail),
            "the cliff dies into the spill"
        );
    }
}
