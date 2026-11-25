//! A kit's wall runs: wall segments chained end to start along one wall look ([`chains`]),
//! their convex 45° turns rounded ([`round`]), and each run's line through its segments'
//! faces ([`run_line`]).

use super::super::walls::Segment;
use glam::Vec2;
use std::collections::BTreeMap;
use std::f32::consts::FRAC_PI_4;

/// The longest chamfer a convex corner's two 45° turns enclose (a cell's diagonal and a
/// little).
const CHAMFER: f32 = 1.6;

/// One point of a run: on the cells' edge at the wall's top.
#[derive(Clone, Copy)]
pub(super) struct Node {
    pub(super) p: Vec2,
    pub(super) top: f32,
    pub(super) drop: f32,
}

fn key(p: Vec2) -> (i64, i64) {
    ((p.x * 64.0).round() as i64, (p.y * 64.0).round() as i64)
}

/// The segments of each kit, chained: runs of segment indices, and whether each closes.
pub(super) fn chains(
    segments: &[Segment],
    kit_of: &[Option<usize>],
) -> Vec<(usize, Vec<usize>, bool)> {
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
pub(in super::super) fn round(segments: &mut [Segment], kit_of: &[Option<usize>]) {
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
pub(super) fn nodes(segments: &[Segment], run: &[usize]) -> Vec<Node> {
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
pub(super) struct Line {
    pub(super) nodes: Vec<Node>,
    pub(super) arc: Vec<f32>,
}

impl Line {
    pub(super) fn new(nodes: Vec<Node>) -> Self {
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

    pub(super) fn length(&self) -> f32 {
        self.arc.last().copied().unwrap_or(0.0)
    }

    /// The node values at arc length `s`.
    pub(super) fn at(&self, s: f32) -> Node {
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

/// The line a run's rocks are laid along: its segments' faces, straight stretches joined;
/// a closed run starting in the middle of its longest side, so every corner lies inside
/// it, walked round to that point again.
pub(super) fn run_line(segments: &[Segment], run: &[usize], closed: bool) -> Option<Line> {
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

/// The arc length along `line` of the point nearest `p` on a side running the way of
/// `direction` (so a run passing close by itself, a narrow tongue's two sides, finds its
/// own side).
pub(super) fn project(line: &Line, p: Vec2, direction: Vec2) -> f32 {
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
