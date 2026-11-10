//! Cliff kits along the walls (the Charred brief's piece contract): the wall segments
//! chained into runs, each run's corners found, and kit pieces stood along it, a pure
//! function of the map and the biome. Render only.
//!
//! - **Runs**: segments joined end to start along one wall look (painted walls split
//!   runs), open or closed; the cells' edge at the wall's top is the path pieces bend
//!   along, mitred where it turns.
//! - **Corners**: a 90° turn (a sharp concave corner, or the two 45° turns of a convex
//!   corner's chamfer) takes an `outer` or `inner` piece at the sharp corner of the cells'
//!   edge, its arms reaching along both edges; at a 45° turn the straight segments bend
//!   round (fanned, their seams square to the rim); sharper turns break the run.
//! - **Stretches** between corners take `straight` pieces fitted to their length (each
//!   stretched at most 15 %), variants by a hash of where they stand, one- or two-level
//!   pieces by the drop, stacked for three levels and more. A ramp's sides and a wall
//!   dying into a slope take them too, their tops falling with the edge until the drop
//!   is gone.
//! - **Rounding** ([`round`]): the 45° turns of a rim are eased before pieces stand, so
//!   a plateau's chain of pieces bends round it.
//! - Whatever no piece covers (kits without a role, stretches nothing fits) keeps the
//!   clean wall.

use super::{Segment, corner};
use canopy_render::environment::{KitLook, KitPieceLook, KitRole};
use canopy_render::terrain::rocks::{
    RockKit, RockLayout, RockPath, RockPiece, RockPlace, RockSheet, Vary,
};
use glam::Vec2;
use std::collections::BTreeMap;
use std::f32::consts::{FRAC_PI_2, FRAC_PI_4};

/// Metres a level drops.
const LEVEL: f32 = canopy_content::map::blocks::LEVEL_HEIGHT;
/// How far short of whole levels a drop may fall and still take that many (their height
/// scales).
const DROP_SLACK: f32 = 0.75;
/// The lowest drop that still takes pieces (a ramp's side at its foot, a wall where a
/// slope has all but swallowed it): they sink with the drop until nothing shows.
const LOW_DROP: f32 = 0.05;
/// How much a straight piece may stretch or shrink to fit its stretch.
const STRETCH: f32 = 0.15;
/// How far each straight piece reaches over its neighbours at either end (a 4 m piece
/// advances 3.4 m), so one piece's bulge covers the next one's recessed end and a run
/// reads as one mass, not a row of columns.
const OVERLAP: f32 = 0.3;
/// The longest chamfer a convex corner's two 45° turns enclose (a cell's diagonal and a
/// little).
const CHAMFER: f32 = 1.6;
/// How far a tall wall's plain face laps the pieces above and below it, metres.
const SHEET_LAP: f32 = 0.3;
/// How far a plain face runs on past either end of its stretch, metres.
const SHEET_OVERRUN: f32 = 0.75;

/// What the wall's segments are for the kits: the kit each segment's look has (none: the
/// clean wall), and whether it can take pieces at all (not falling into a void).
pub(super) struct Input<'a> {
    pub segments: &'a [Segment],
    pub kit_of: Vec<Option<usize>>,
    pub kits: Vec<&'a KitLook>,
}

/// The pieces of every kit, and which segments they cover (no clean wall there).
pub(super) struct Placed {
    pub layout: RockLayout,
    pub covered: Vec<bool>,
    /// Per segment, how far in the top plates of the pieces near each end reach (0: a
    /// piece with no plate, such as a corner, stands there), so the wall's top meets
    /// whatever rock is there.
    pub plates: Vec<[f32; 2]>,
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
/// of pieces bends round a plateau instead of turning at a point. The cells' edge stays
/// the rule edge: a face only ever moves in behind it (D125), which is why concave turns
/// keep their corner, and a convex corner's chamfer keeps its corner piece.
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
            s.fronts[j % 2] += by;
            s.backs[j % 2] += by;
        }
    }
}

/// A run's points: each segment's face from start to end, with consecutive duplicates
/// (a concave corner's zero-length face) merged.
fn nodes(segments: &[Segment], run: &[usize]) -> Vec<Node> {
    let mut out: Vec<Node> = Vec::with_capacity(run.len() + 1);
    let mut push = |node: Node| {
        if out
            .last()
            .is_none_or(|last| (last.p - node.p).length() > 1e-3)
        {
            out.push(node);
        }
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

    fn direction(&self, segment: usize) -> Vec2 {
        (self.nodes[segment + 1].p - self.nodes[segment].p).normalize_or(Vec2::X)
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

    /// The path pieces bend along: the points with their mitred outward vectors.
    fn path(&self) -> RockPath {
        let n = self.nodes.len();
        let normal = |d: Vec2| Vec2::new(-d.y, d.x);
        let outward = (0..n)
            .map(|k| {
                let before = (k > 0).then(|| normal(self.direction(k - 1)));
                let after = (k + 1 < n).then(|| normal(self.direction(k)));
                match (before, after) {
                    (Some(a), Some(b)) => corner(a, 1.0, b, 1.0),
                    (Some(a), None) | (None, Some(a)) => a,
                    (None, None) => Vec2::Y,
                }
            })
            .collect();
        RockPath {
            points: self.nodes.iter().map(|n| n.p).collect(),
            outward,
            top: self.nodes.iter().map(|n| n.top).collect(),
            drop: self.nodes.iter().map(|n| n.drop).collect(),
        }
    }
}

/// One layer of a wall's pieces: `levels` tall, its top `below` levels under the wall's.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Layer {
    levels: u8,
    below: u8,
}

/// The pieces down a drop of `levels` levels, from the top.
#[derive(Debug, Clone, PartialEq)]
struct Stack {
    levels: u8,
    layers: Vec<Layer>,
}

impl Stack {
    /// The levels no piece stands on (from, to, under the wall's top): a tall wall's
    /// plain face.
    fn bare(&self) -> Option<(u8, u8)> {
        self.layers.windows(2).find_map(|pair| {
            let from = pair[0].below + pair[0].levels;
            (from < pair[1].below).then_some((from, pair[1].below))
        })
    }
}

/// The layers of a drop: a one-level piece along the top (the kit's rim) over a foot of
/// two levels, two-level pieces where the kit has them; on a wall taller than that the
/// levels between stay bare, a plain face of rock ([`RockSheet`]). A drop of two levels
/// is one piece (or two). None for a low step.
fn layers(drop: f32, has_two: bool) -> Option<Stack> {
    // As many levels as the drop holds (a little short still counts); the pieces' height
    // scales to the rest, so a wall into deep water reaches its bed and a lower drop (a
    // ramp's side as it falls) sinks its feet, down to where only a low step is left.
    if drop < LOW_DROP {
        return None;
    }
    let levels = ((drop + DROP_SLACK) / LEVEL).floor().clamp(1.0, 250.0) as u8;
    let mut layers = Vec::new();
    let mut fill = |from: u8, count: u8| {
        let mut below = from;
        while below < from + count {
            let take = if has_two && from + count - below >= 2 {
                2
            } else {
                1
            };
            layers.push(Layer {
                levels: take,
                below,
            });
            below += take;
        }
    };
    if levels <= 2 {
        fill(0, levels);
    } else {
        fill(0, 1);
        fill(levels - 2, 2);
    }
    Some(Stack { levels, layers })
}

/// Something at a vertex of a run that straight pieces don't run through: a corner piece
/// (its arms from `from` to `to`) or a break (the clean wall between `from` and `to`).
struct Event {
    from: f32,
    to: f32,
    pieces: Vec<RockPiece>,
}

impl Event {
    fn broken(first: f32, last: f32) -> Self {
        Self {
            from: first,
            to: last,
            pieces: Vec::new(),
        }
    }
}

/// The kit pieces for a role at a level count, by variant.
fn pieces(kit: &KitLook, role: KitRole, levels: u8, concave: bool) -> Vec<&KitPieceLook> {
    kit.pieces
        .iter()
        .filter(|p| {
            p.role == role
                && p.levels == levels
                && p.variants().next().is_some()
                && (role != KitRole::Diagonal || p.concave() == concave)
        })
        .collect()
}

/// One model of `options` for a piece standing at `at`, by a hash of the place.
/// Never `previous` while there is another model to take.
fn choose<'a>(
    options: &[&'a KitPieceLook],
    at: Vec2,
    salt: i64,
    previous: Option<&str>,
) -> (&'a KitPieceLook, &'a str) {
    let h = hash(&[
        (at.x * 4.0).round() as i64,
        (at.y * 4.0).round() as i64,
        salt,
    ]);
    let all: Vec<(&KitPieceLook, &str)> = options
        .iter()
        .flat_map(|p| p.variants().map(move |m| (*p, m)))
        .collect();
    let fresh: Vec<(&KitPieceLook, &str)> = all
        .iter()
        .copied()
        .filter(|(_, m)| Some(*m) != previous)
        .collect();
    let from = if fresh.is_empty() { &all } else { &fresh };
    from[(h % from.len() as u64) as usize]
}

/// A share in 0…1 from a hash's bits `shift`…`shift + 16`.
fn unit(h: u64, shift: u32) -> f32 {
    ((h >> shift) & 0xffff) as f32 / 65535.0
}

/// A piece's variation at `at`: its face's depth and height, how far it stands back,
/// (where `mirrors`) whether it is mirrored, and (where `plated`: a slab lying on the
/// plateau) how high it lies, so slabs overlap as laid stones do. A piece without a plate
/// keeps its top level with the wall's top, which runs over it.
fn vary(at: Vec2, salt: i64, mirrors: bool, plated: bool) -> Vary {
    let h = hash(&[
        (at.x * 8.0).round() as i64,
        (at.y * 8.0).round() as i64,
        salt,
        7,
    ]);
    Vary {
        mirror: mirrors && h & 1 == 1,
        depth: 0.85 + 0.27 * unit(h, 8),
        shift: -0.18 * unit(h, 24),
        height: 0.82 + 0.36 * unit(h, 40),
        bulge: -0.15 + 0.3 * unit(h, 48),
        // ±3–5°, either way: small enough that no gap opens at a seam.
        yaw: {
            let degrees = 3.0 + 2.0 * unit(h, 16);
            let sign = if h & 2 == 2 { 1.0 } else { -1.0 };
            (sign * degrees).to_radians()
        },
        lift: if plated {
            -0.05 + 0.1 * unit(h, 32)
        } else {
            0.0
        },
    }
}

/// A corner or diagonal piece stack standing at `origin`, or none when a layer lacks one.
fn rigid(
    kit: &KitLook,
    role: KitRole,
    node: Node,
    origin: Vec2,
    along: Vec2,
    turn: f32,
) -> Option<(f32, Vec<RockPiece>)> {
    let has_two = !pieces(kit, role, 2, turn > 0.0).is_empty();
    let stack = layers(node.drop, has_two)?;
    let nominal = f32::from(stack.levels) * LEVEL;
    let mut out = Vec::new();
    let mut arm = 0.0f32;
    for (layer, &Layer { levels, below }) in stack.layers.iter().enumerate() {
        let options = pieces(kit, role, levels, turn > 0.0);
        if options.is_empty() {
            return None;
        }
        let (piece, model) = choose(&options, origin, layer as i64, None);
        arm = arm.max(piece.length * 0.5);
        out.push(RockPiece {
            model: model.to_owned(),
            length: piece.length,
            place: RockPlace::Rigid {
                origin,
                along,
                turn,
                top: node.top,
                drop: node.drop,
            },
            offset: -f32::from(below) * LEVEL,
            height: f32::from(levels) * LEVEL,
            nominal,
            plate: piece.plate.unwrap_or(0.0),
            vary: vary(origin, layer as i64, false, piece.plate.is_some()),
        });
    }
    Some((arm, out))
}

/// One straight piece stack laid across a turn at `apex` from `d_in` to `d_out` (unit
/// directions), along the mean of the two: on a concave turn its lip runs from one edge
/// to the other, filling the corner; on a convex one it stands half as far back from the
/// apex, so its ends reach a little past the edges and the apex is rock. With how far
/// back along the incoming edge and on along the outgoing one the straight pieces stop
/// (lapping it), or none when a layer has no straight piece.
fn across(
    kit: &KitLook,
    node: Node,
    apex: Vec2,
    d_in: Vec2,
    d_out: Vec2,
) -> Option<(f32, f32, Vec<RockPiece>)> {
    let along = (d_in + d_out).normalize_or_zero();
    if along == Vec2::ZERO {
        return None;
    }
    let out = Vec2::new(-along.y, along.x);
    let convex = d_in.perp_dot(d_out) < 0.0;
    let half_turn = d_in.angle_to(d_out).abs() * 0.5;
    let has_two = !pieces(kit, KitRole::Straight, 2, false).is_empty();
    let stack = layers(node.drop, has_two)?;
    let nominal = f32::from(stack.levels) * LEVEL;
    let (mut back, mut ahead) = (f32::MAX, f32::MAX);
    let mut placed = Vec::new();
    for (layer, &Layer { levels, below }) in stack.layers.iter().enumerate() {
        let options = pieces(kit, KitRole::Straight, levels, false);
        if options.is_empty() {
            return None;
        }
        let (piece, model) = choose(&options, apex, layer as i64 + 50, None);
        let half = piece.length * 0.5;
        let reach = half * half_turn.tan();
        let edge = apex + out * if convex { -0.5 * reach } else { reach };
        let origin = edge - along * half;
        // Where its ends stand along the two edges.
        back = back.min((apex - origin).dot(d_in) - OVERLAP);
        ahead = ahead.min((origin + along * piece.length - apex).dot(d_out) - OVERLAP);
        placed.push(RockPiece {
            model: model.to_owned(),
            length: piece.length,
            place: RockPlace::Rigid {
                origin,
                along,
                turn: 0.0,
                top: node.top,
                drop: node.drop,
            },
            offset: -f32::from(below) * LEVEL,
            height: f32::from(levels) * LEVEL,
            nominal,
            plate: piece.plate.unwrap_or(0.0),
            vary: vary(apex, layer as i64 + 50, false, piece.plate.is_some()),
        });
    }
    Some((back.max(0.0), ahead.max(0.0), placed))
}

/// The events of a line: its corners, diagonals and breaks, in order.
fn events(kit: &KitLook, line: &Line) -> Vec<Event> {
    let n = line.nodes.len();
    let turn = |k: usize| {
        let (a, b) = (line.direction(k - 1), line.direction(k));
        a.perp_dot(b).atan2(a.dot(b))
    };
    let near = |angle: f32, target: f32, slack: f32| (angle - target).abs() <= slack;
    let mut out: Vec<Event> = Vec::new();
    let mut k = 1;
    while k + 1 < n {
        let t = turn(k);
        let s = line.arc[k];
        // A convex corner's chamfer: two 45° turns the same way round a short diagonal.
        let chamfer = k + 2 < n
            && near(t.abs(), FRAC_PI_4, 0.2)
            && near(turn(k + 1), t, 0.2)
            && line.arc[k + 1] - s <= CHAMFER;
        let (role, origin, span, turned, along) = if chamfer {
            let (a, b) = (line.nodes[k].p, line.nodes[k + 1].p);
            let (d_in, d_out) = (line.direction(k - 1), line.direction(k + 1));
            // Where the two edges meet: a + d_in · t = b − d_out · u.
            let det = d_in.perp_dot(-d_out);
            let t_in = if det.abs() > 1e-4 {
                (b - a).perp_dot(-d_out) / det
            } else {
                0.0
            };
            let c = a + d_in * t_in;
            let role = if t < 0.0 {
                KitRole::Outer
            } else {
                KitRole::Inner
            };
            (
                role,
                c,
                (s, line.arc[k + 1], (c - a).length(), (c - b).length()),
                t * 2.0,
                d_in,
            )
        } else {
            // A right angle takes a corner, and so does a diagonal turning back along the
            // cells (135°): the corner's arms meet the runs a little askew, but the rock
            // runs on round it.
            let role = if near(t.abs(), FRAC_PI_2, 0.26) || near(t.abs(), 3.0 * FRAC_PI_4, 0.2) {
                Some(if t < 0.0 {
                    KitRole::Outer
                } else {
                    KitRole::Inner
                })
            } else if near(t.abs(), FRAC_PI_4, 0.2) {
                // A rounded outline: the straight segments fan round it, bent to the
                // edge, their seams square to the rim.
                None
            } else {
                None
            };
            match role {
                Some(role) => (
                    role,
                    line.nodes[k].p,
                    (s, s, 0.0, 0.0),
                    t,
                    line.direction(k - 1),
                ),
                // Gentle turns bend; other sharp ones break the run.
                None if t.abs() < 0.6 => {
                    k += 1;
                    continue;
                }
                None => {
                    out.push(Event::broken(s, s));
                    k += 1;
                    continue;
                }
            }
        };
        let (first, last, before, after) = span;
        let snapped = if role == KitRole::Diagonal {
            std::f32::consts::FRAC_PI_4.copysign(turned)
        } else {
            FRAC_PI_2.copysign(turned)
        };
        // The deepest drop round the corner: where a corner turns from a high wall to a
        // lower one (a T), the taller piece's foot sinks into the higher ground.
        let mut node = line.at((first + last) * 0.5);
        node.drop = [first - 1.0, first, last, last + 1.0]
            .iter()
            .map(|&s| line.at(s).drop)
            .fold(node.drop, f32::max);
        // A right angle takes one slab along the mean of its two runs instead of a corner
        // piece, so the rim rounds it as a run of slabs would, with no notch or shard where
        // a corner model met the slabs: just behind a convex corner's apex, across a
        // concave one from edge to edge.
        let (d_in, d_out) = (
            line.direction(k - 1),
            line.direction(if chamfer { k + 1 } else { k }),
        );
        let slab = (near(turned.abs(), FRAC_PI_2, 0.26)
            && (role == KitRole::Outer || role == KitRole::Inner))
            .then(|| across(kit, node, origin, d_in, d_out))
            .flatten();
        if let Some((back, ahead, pieces)) = slab {
            // Its reach is from the apex, which a chamfer's vertices stand short of.
            out.push(Event {
                from: first + before - back,
                to: last - after + ahead,
                pieces,
            });
            k += if chamfer { 2 } else { 1 };
            continue;
        }
        match rigid(kit, role, node, origin, along, snapped) {
            Some((arm, pieces)) => out.push(Event {
                from: first - (arm - before).max(0.0),
                to: last + (arm - after).max(0.0),
                pieces,
            }),
            // Without a piece a diagonal bends; a corner keeps the clean wall.
            None if role == KitRole::Diagonal => {}
            None => out.push(Event::broken(first, last)),
        }
        k += if chamfer { 2 } else { 1 };
    }
    out
}

/// Straight pieces along `line` from `from` to `to`, layer by layer for the drop there:
/// split where the drop changes its levels, fitted to each part's length.
fn straights(
    kit: &KitLook,
    line: &Line,
    path: usize,
    from: f32,
    to: f32,
    out: &mut Vec<RockPiece>,
) {
    if to - from < 0.05 {
        return;
    }
    let has_two = !pieces(kit, KitRole::Straight, 2, false).is_empty();
    // The drop's layers every half metre; a part runs while they stay the same.
    let steps = ((to - from) / 0.5).ceil().max(1.0) as usize;
    let samples: Vec<(f32, Option<Stack>)> = (0..=steps)
        .map(|i| {
            let s = from + (to - from) * i as f32 / steps as f32;
            (s, layers(line.at(s).drop, has_two))
        })
        .collect();
    let mut start = from;
    for pair in samples.windows(2) {
        if pair[0].1 != pair[1].1 {
            let cut = (pair[0].0 + pair[1].0) * 0.5;
            if let Some(stack) = &pair[0].1 {
                fit(kit, line, path, start, cut, stack, out);
            }
            start = cut;
        }
    }
    if let Some(stack) = &samples[steps].1 {
        fit(kit, line, path, start, to, stack, out);
    }
}

/// Fills `from`…`to` with straight pieces of each layer of `stack`: the counts of the
/// kit's lengths whose total is nearest the part's length within the stretch allowed.
fn fit(
    kit: &KitLook,
    line: &Line,
    path: usize,
    from: f32,
    to: f32,
    stack: &Stack,
    out: &mut Vec<RockPiece>,
) {
    let length = to - from;
    let nominal = f32::from(stack.levels) * LEVEL;
    let mut layers_out = Vec::new();
    for (layer, &Layer { levels, below }) in stack.layers.iter().enumerate() {
        let options = pieces(kit, KitRole::Straight, levels, false);
        // Fitted by how far each piece advances (its length less the overlaps).
        let mut lengths: Vec<f32> = options
            .iter()
            .map(|p| (p.length - 2.0 * OVERLAP).max(p.length * 0.5))
            .collect();
        lengths.sort_by(|a, b| b.total_cmp(a));
        lengths.dedup();
        // Every mix of up to three lengths that fits; of those near the fewest pieces,
        // one chosen by where the part starts, so lengths vary along a run.
        let mut fits: Vec<(usize, f32, Vec<f32>)> = Vec::new();
        let max = |l: f32| (length / l / (1.0 - STRETCH)).floor() as usize + 1;
        let a = lengths.first().copied();
        let b = lengths.get(1).copied();
        let c = lengths.get(2).copied();
        for na in 0..=a.map_or(0, max) {
            for nb in 0..=b.map_or(0, max) {
                for nc in 0..=c.map_or(0, max) {
                    let total = na as f32 * a.unwrap_or(0.0)
                        + nb as f32 * b.unwrap_or(0.0)
                        + nc as f32 * c.unwrap_or(0.0);
                    if total <= 0.0 {
                        continue;
                    }
                    let error = (length / total - 1.0).abs();
                    if error > STRETCH {
                        continue;
                    }
                    let mut list = vec![a.unwrap_or(0.0); na];
                    list.extend(vec![b.unwrap_or(0.0); nb]);
                    list.extend(vec![c.unwrap_or(0.0); nc]);
                    fits.push((na + nb + nc, error, list));
                }
            }
        }
        // A part too short for any piece takes the shortest anyway, overlapping its
        // neighbours (rock may overlap rock); none at all keeps the clean wall.
        if fits.is_empty() {
            let Some(&shortest) = lengths.last() else {
                return;
            };
            if length < 0.3 {
                return;
            }
            let count = (length / shortest).round().max(1.0);
            fits.push((count as usize, 0.0, vec![shortest; count as usize]));
        }
        let fewest = fits.iter().map(|f| f.0).min().unwrap_or(1);
        let easy: Vec<&(usize, f32, Vec<f32>)> = fits
            .iter()
            .filter(|f| f.0 <= fewest + 1 && f.1 <= STRETCH * 0.7)
            .collect();
        let start = line.at(from).p;
        // By the layer too: a wall's top row and its foot row then often differ in their
        // count of pieces, and their seams don't stand over each other.
        let pick = hash(&[
            (start.x * 4.0).round() as i64,
            (start.y * 4.0).round() as i64,
            11,
            layer as i64,
        ]);
        let list = if easy.is_empty() {
            fits.iter()
                .min_by(|x, y| x.1.total_cmp(&y.1).then(x.0.cmp(&y.0)))
                .map(|f| f.2.clone())
                .unwrap_or_default()
        } else {
            easy[(pick % easy.len() as u64) as usize].2.clone()
        };
        // Mixed lengths in an order of their own, and each piece stretched a little
        // differently (within the allowance), so seams never fall at even intervals and
        // walls facing each other don't match.
        let h = hash(&[
            (line.at(from).p.x * 4.0).round() as i64,
            (line.at(from).p.y * 4.0).round() as i64,
            layer as i64,
            path as i64,
        ]);
        let mut list = list;
        for i in (1..list.len()).rev() {
            let j = (hash(&[h as i64, i as i64]) % (i as u64 + 1)) as usize;
            list.swap(i, j);
        }
        let base = length / list.iter().sum::<f32>();
        let mut stretch: Vec<f32> = (0..list.len())
            .map(|i| base * (0.86 + 0.28 * unit(hash(&[h as i64, i as i64, 3]), 0)))
            .collect();
        // Each within the allowance, together adding up.
        for _ in 0..6 {
            let total: f32 = list.iter().zip(&stretch).map(|(l, f)| l * f).sum();
            let k = length / total;
            for f in &mut stretch {
                *f = (*f * k).clamp(1.0 - STRETCH, 1.0 + STRETCH);
            }
        }
        // Centred on the part: what the allowance can't take overlaps both neighbours.
        let total: f32 = list.iter().zip(&stretch).map(|(l, f)| l * f).sum();
        let mut s = from + (length - total) * 0.5;
        let mut previous: Option<String> = None;
        for (i, &l) in list.iter().enumerate() {
            let at = line.at(s).p;
            let same: Vec<&KitPieceLook> = options
                .iter()
                .copied()
                .filter(|p| ((p.length - 2.0 * OVERLAP).max(p.length * 0.5) - l).abs() < 1e-4)
                .collect();
            let salt = (layer * 1000 + i) as i64;
            let (piece, model) = choose(&same, at, salt, previous.as_deref());
            previous = Some(model.to_owned());
            let f = stretch[i];
            let end = s + l * f;
            let reach = (piece.length - l) * 0.5 * f;
            layers_out.push(RockPiece {
                model: model.to_owned(),
                length: piece.length,
                place: RockPlace::Bent {
                    path,
                    from: s - reach,
                    to: end + reach,
                },
                offset: -f32::from(below) * LEVEL,
                height: f32::from(levels) * LEVEL,
                nominal,
                plate: piece.plate.unwrap_or(0.0),
                vary: vary(at, salt, piece.mirrors, piece.plate.is_some()),
            });
            s = end;
        }
    }
    out.extend(layers_out);
}

/// The plain faces of `line`, for each run of one height: on a tall stretch what stands
/// between the pieces along its top and those at its foot.
fn sheets(kit: &KitLook, line: &Line, path: usize, out: &mut Vec<RockSheet>) {
    let has_two = !pieces(kit, KitRole::Straight, 2, false).is_empty();
    let length = line.length();
    let steps = (length / 0.5).ceil().max(1.0) as usize;
    let at = |i: usize| length * i as f32 / steps as f32;
    let stack = |i: usize| layers(line.at(at(i)).drop, has_two);
    let mut open: Option<(f32, Stack)> = None;
    for i in 0..=steps + 1 {
        let here = if i <= steps { stack(i) } else { None };
        if open.as_ref().map(|o| &o.1) == here.as_ref() {
            continue;
        }
        // A cut falls halfway between two samples, as the pieces' own.
        let cut = if i == 0 {
            0.0
        } else if i > steps {
            length
        } else {
            (at(i - 1) + at(i)) * 0.5
        };
        if let Some((from, stack)) = open {
            let nominal = f32::from(stack.levels) * LEVEL;
            // Each runs on past its ends, behind its neighbour's (or straight on past the
            // line's), so no gap opens between them.
            let sheet = |upper: f32, lower: f32| RockSheet {
                path,
                from: from - SHEET_OVERRUN,
                to: cut + SHEET_OVERRUN,
                upper,
                lower,
                nominal,
            };
            // The face between runs a little up into the pieces above and down into those
            // below. (A deep water's bed is a level down, D141: the pieces reach it.)
            if let Some((upper, lower)) = stack.bare() {
                out.push(sheet(
                    f32::from(upper) * LEVEL - SHEET_LAP,
                    f32::from(lower) * LEVEL + SHEET_LAP,
                ));
            }
        }
        open = here.map(|h| (cut, h));
    }
}

/// Stands the kits' pieces along the walls.
pub(super) fn place(input: &Input) -> Placed {
    let _span = tracing::info_span!("blocks_kits").entered();
    let segments = input.segments;
    let mut covered = vec![false; segments.len()];
    let mut plates = vec![[0.0f32; 2]; segments.len()];
    let mut kits: Vec<RockKit> = input
        .kits
        .iter()
        .map(|k| RockKit {
            rock: k.rock.clone(),
            paths: Vec::new(),
            pieces: Vec::new(),
            sheets: Vec::new(),
        })
        .collect();
    for (kit_index, run, closed) in chains(segments, &input.kit_of) {
        let kit = input.kits[kit_index];
        let mut points = simplify(nodes(segments, &run));
        if points.len() < 2 {
            continue;
        }
        // A closed run starts in the middle of its longest side, so every corner lies
        // inside it; it is walked twice over so the stretch across the seam can bend on.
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
        let length = line.length();
        if length < 0.5 {
            continue;
        }
        let found = events(kit, &line);
        let rock = &mut kits[kit_index];
        let path = rock.paths.len();
        // Each span pieces cover, with how far in their plates reach (the least of them).
        let mut spans: Vec<(f32, f32, f32)> = Vec::new();
        let mut placed = Vec::new();
        // Corner pieces, every one, even where it overlaps the one before or runs past
        // the run's end (in a cove or round a bump a block wide): rock may overlap rock,
        // and a gap would be a plain wall.
        let kept: Vec<Event> = found;
        for e in &kept {
            placed.extend(e.pieces.iter().cloned());
            // A corner's rock (a corner piece, or a slab turned across it) stands askew to
            // both runs, so their tops keep to just behind the lips there, under it.
            if !e.pieces.is_empty() {
                spans.push((e.from, e.to, 0.0));
            }
        }
        // The stretches between them (across the seam of a closed run).
        let mut bounds: Vec<(f32, f32)> = Vec::new();
        if kept.is_empty() {
            bounds.push((0.0, length));
        } else {
            if !closed {
                bounds.push((0.0, kept[0].from));
            }
            for pair in kept.windows(2) {
                bounds.push((pair[0].to, pair[1].from));
            }
            let last = &kept[kept.len() - 1];
            if closed {
                bounds.push((last.to, kept[0].from + length));
            } else {
                bounds.push((last.to, length));
            }
        }
        // Bent pieces of a closed run may run past its seam onto the second lap.
        let bent_line = if closed {
            let mut twice = line.nodes.clone();
            twice.extend(line.nodes[1..].iter().copied());
            Line::new(twice)
        } else {
            Line::new(line.nodes.clone())
        };
        let before = placed.len();
        for (from, to) in bounds {
            straights(kit, &bent_line, path, from, to, &mut placed);
        }
        for p in &placed[before..] {
            if let RockPlace::Bent { from, to, .. } = p.place {
                spans.push((from, to, p.plate));
            }
        }
        if placed.is_empty() {
            continue;
        }
        sheets(kit, &line, path, &mut rock.sheets);
        rock.paths.push(bent_line.path());
        rock.pieces.extend(placed);
        // The segments the pieces cover: those whose middle lies inside one.
        let inside = |x: f32| {
            spans
                .iter()
                .any(|&(f, t, _)| x >= f - 1e-3 && x <= t + 1e-3)
        };
        let plate = |x: f32| {
            spans
                .iter()
                .filter(|&&(f, t, _)| {
                    (x >= f - 1e-3 && x <= t + 1e-3)
                        || (closed && x + length >= f - 1e-3 && x + length <= t + 1e-3)
                })
                .map(|s| s.2)
                .fold(f32::MAX, f32::min)
        };
        for &i in &run {
            let seg = &segments[i];
            let (a, b) = (seg.face_at(0.0), seg.face_at(1.0));
            let along = project(&line, (a + b) * 0.5, b - a);
            if inside(along) || (closed && inside(along + length)) {
                covered[i] = true;
                // Near each end, a little in, where the piece standing there is.
                plates[i] = [0.15, 0.85].map(|u| {
                    let p = plate(project(&line, a + (b - a) * u, b - a));
                    if p == f32::MAX { 0.0 } else { p }
                });
            }
        }
    }
    Placed {
        layout: RockLayout {
            kits: kits.into_iter().filter(|k| !k.pieces.is_empty()).collect(),
        },
        covered,
        plates,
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
mod tests {
    use super::super::{Heights, classify, cliffs, contours, mitre, tails};
    use super::*;
    use canopy_content::map::blocks::{Block, BlockKind, Blocks, Cut};
    use canopy_render::environment::BlockLook;
    use canopy_render::terrain::rocks::{PieceModel, bake};
    use glam::Vec3;
    use std::sync::Arc;

    /// A kit of straight pieces (4 m and 3 m, one and two levels) and corners.
    fn recipe() -> BlockLook {
        let mut pieces = Vec::new();
        for levels in [1, 2] {
            for (length, name) in [(4.0, "a"), (4.0, "b"), (3.0, "c")] {
                pieces.push(serde_json::json!({
                    "role": "straight", "levels": levels, "length": length,
                    "models": [format!("straight-{levels}{name}")]
                }));
            }
            for role in ["outer", "inner"] {
                pieces.push(serde_json::json!({
                    "role": role, "levels": levels, "length": 4.0,
                    "models": [format!("{role}-{levels}")]
                }));
            }
        }
        serde_json::from_value(serde_json::json!({
            "cliff": {"albedo": "a", "tile": 4, "roughness": 0.8},
            "kit": {"pieces": pieces, "rock": {"albedo": "r", "band": 6, "tile": 6, "roughness": 0.8}}
        }))
        .unwrap()
    }

    /// A piece's stand-in: its top back to z −2, the lip at the edge, the face bulging
    /// out to 0.5 m below 1 m, down to its foot; corners as their two arms.
    fn model(name: &str) -> PieceModel {
        let levels: f32 = if name.contains('2') { 2.0 } else { 1.0 };
        let length = if name.ends_with('c') { 3.0 } else { 4.0 };
        let section = [
            (-2.0, 0.0),
            (-0.3, 0.0),
            (0.0, -0.3),
            (0.5, -1.2),
            (0.2, -3.0 * levels),
            (0.0, -3.0 * levels - 0.3),
        ];
        // Along x, or round a corner's two arms (−2…0 on x, then 0…2 along the second).
        let path: Vec<(f32, f32, f32, f32)> = if name.starts_with("straight") {
            (0..=8)
                .map(|i| (length * i as f32 / 8.0, 0.0, 0.0, 1.0))
                .collect()
        } else {
            let second = if name.starts_with("outer") { -1.0 } else { 1.0 };
            let mut p: Vec<(f32, f32, f32, f32)> = (0..=4)
                .map(|i| (-2.0 + i as f32 * 0.5, 0.0, 0.0, 1.0))
                .collect();
            p.extend((1..=4).map(|i| (0.0, second * i as f32 * 0.5, -second, 0.0)));
            p
        };
        let mut positions = Vec::new();
        for &(z, y) in &section {
            for &(x, zz, nx, nz) in &path {
                positions.push(Vec3::new(x + nx * z, y, zz + nz * z));
            }
        }
        let cols = path.len() as u32;
        let mut indices = Vec::new();
        for r in 0..section.len() as u32 - 1 {
            for c in 0..cols - 1 {
                let (i, j) = (r * cols + c, (r + 1) * cols + c);
                indices.extend([i, j, i + 1, i + 1, j, j + 1]);
            }
        }
        PieceModel {
            normals: vec![Vec3::Z; positions.len()],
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
        let (meshes, _, _, rocks, _) = cliffs(&heights, &heights, &cells, None, &recipe());
        let clean = meshes.iter().map(|m| m.indices.len() / 3).sum();
        (clean, rocks.unwrap_or_default())
    }

    /// Plateau blocks from (x0, z0) to (x1, z1) (block columns, inclusive) at `level`.
    fn plateau(blocks: &mut Blocks, x0: i32, z0: i32, x1: i32, z1: i32, level: u8) {
        for z in z0..=z1 {
            for x in x0..=x1 {
                blocks.set(x, z, Block::ground(level));
            }
        }
    }

    /// Every piece baked with the stand-ins: no point of a lip or top stands out past the
    /// cells' edge. (Not the slabs laid across convex corners: they round the corner off,
    /// their ends reaching a little past both edges by design.)
    fn assert_behind_the_edge(blocks: &Blocks, layout: &RockLayout) {
        let mut models = |name: &str| Some(Arc::new(model(name)));
        for kit in &layout.kits {
            let kit = RockKit {
                pieces: kit
                    .pieces
                    .iter()
                    .filter(|p| !matches!(p.place, RockPlace::Rigid { turn, .. } if turn == 0.0))
                    .cloned()
                    .collect(),
                ..kit.clone()
            };
            let mesh = bake(&kit, &mut models);
            assert!(!mesh.vertices.is_empty());
            for v in &mesh.vertices {
                let [x, y, z] = v.position;
                let top = y + v.below;
                if v.below > 0.6 {
                    continue;
                }
                // The cells' edge: a wall stands on the far edge of the high column's
                // neighbouring cell (D125), so within a cell of the high ground.
                let reach = [-1.05, 0.0, 1.05];
                let on_plateau = reach.iter().any(|&dx| {
                    reach.iter().any(|&dz| {
                        let (cx, cz) = blocks.column_at(x + dx, z + dz);
                        f32::from(blocks.at(cx, cz).level) * 3.0 >= top - 0.01
                    })
                });
                assert!(
                    on_plateau,
                    "lip at ({x}, {y}, {z}) stands past the edge (top {top})"
                );
            }
        }
    }

    /// A mesa (outer corners), notched (inner corners), with a higher half (three-level
    /// walls, stacked, meeting two-level ones): every wall takes pieces, each stretch of the path
    /// once, and no lip stands out past the cells' edge.
    #[test]
    fn kits_cover_every_wall_once_behind_the_edge() {
        let mut blocks = Blocks::flat(128);
        plateau(&mut blocks, 8, 8, 15, 13, 2);
        plateau(&mut blocks, 11, 8, 12, 9, 1);
        plateau(&mut blocks, 8, 11, 11, 13, 4);
        let (clean, layout) = walls(&blocks);
        assert_eq!(clean, 0, "every wall takes pieces");
        assert_eq!(layout.kits.len(), 1);
        let kit = &layout.kits[0];
        let corners = kit
            .pieces
            .iter()
            .filter(|p| matches!(p.place, RockPlace::Rigid { .. }))
            .count();
        assert!(corners >= 8, "outer and inner corners: {corners}");
        // Bent pieces of one layer overlap only by their designed reach.
        let mut spans: BTreeMap<(usize, i32), Vec<(f32, f32)>> = BTreeMap::new();
        for p in &kit.pieces {
            if let RockPlace::Bent { path, from, to } = p.place {
                let stretch = (to - from) / p.length;
                assert!(
                    (stretch - 1.0).abs() <= STRETCH + 1e-3,
                    "stretched {stretch}"
                );
                spans
                    .entry((path, p.offset as i32))
                    .or_default()
                    .push((from, to));
            }
        }
        for list in spans.values_mut() {
            list.sort_by(|a, b| a.0.total_cmp(&b.0));
            for pair in list.windows(2) {
                let reach = 2.0 * OVERLAP * (1.0 + STRETCH) + 1e-3;
                assert!(pair[1].0 >= pair[0].1 - reach, "{pair:?} overlap");
                assert!(pair[1].0 > pair[0].0, "{pair:?} in order");
            }
        }
        assert!(
            kit.pieces.iter().any(|p| p.offset < 0.0),
            "three levels stack"
        );
        assert_behind_the_edge(&blocks, &layout);
    }

    /// Cut corners (45°) and a ramp: pieces bend through the diagonals, the ramp's sides
    /// take pieces falling with the ramp, and the layout comes out the same every time.
    #[test]
    fn diagonals_bend_ramps_take_pieces_and_layouts_repeat() {
        let mut blocks = Blocks::flat(128);
        plateau(&mut blocks, 8, 8, 15, 15, 2);
        for (x, z, cut) in [
            (8, 8, Cut::NorthWest),
            (15, 8, Cut::NorthEast),
            (15, 15, Cut::SouthEast),
            (8, 15, Cut::SouthWest),
        ] {
            blocks.set(
                x,
                z,
                Block {
                    cut,
                    ..Block::ground(2)
                },
            );
        }
        // A ramp two blocks long (a level over two blocks, as the editor makes them).
        for x in [16, 17] {
            blocks.set(
                x,
                11,
                Block {
                    kind: BlockKind::Ramp,
                    ramp: 1,
                    ..Block::ground(2)
                },
            );
        }
        let (_, layout) = walls(&blocks);
        let kit = &layout.kits[0];
        let sloped = kit.paths.iter().any(|p| {
            let (lo, hi) = p
                .top
                .iter()
                .fold((f32::MAX, f32::MIN), |(l, h), &t| (l.min(t), h.max(t)));
            hi - lo > 1.0
        });
        assert!(
            sloped,
            "the ramp's sides take pieces, falling with the ramp"
        );
        let bent = kit
            .pieces
            .iter()
            .filter(|p| matches!(p.place, RockPlace::Bent { .. }))
            .count();
        assert!(bent >= 12, "{bent} straight pieces");
        // The cut corners are rounded: no path turns 45° at a point any more.
        let turns = kit.paths.iter().flat_map(|p| {
            p.points.windows(3).map(|w| {
                let (a, b) = (
                    (w[1] - w[0]).normalize_or_zero(),
                    (w[2] - w[1]).normalize_or_zero(),
                );
                a.perp_dot(b).atan2(a.dot(b)).abs()
            })
        });
        assert!(
            !turns.into_iter().any(|t| (0.5..1.0).contains(&t)),
            "a cut corner still turns at a point"
        );
        // The ramp's sides run on to where their drop is gone (a tail), sinking there.
        assert!(
            kit.paths.iter().any(|p| p.drop.iter().any(|&d| d < 0.2)),
            "the ramp's sides end before its foot"
        );
        assert_behind_the_edge(&blocks, &layout);
        let (_, again) = walls(&blocks);
        assert_eq!(layout, again, "the same blocks give the same pieces");
    }

    /// A cliff meeting a slope (D128): its pieces run on into the slope's rows, sinking
    /// as the drop across them gives out, instead of ending in a cut where it begins.
    #[test]
    fn a_cliff_dies_into_the_slope_it_meets() {
        let mut blocks = Blocks::flat(128);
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
                .paths
                .iter()
                .flat_map(|p| p.points.iter().zip(&p.drop))
                .filter(|(p, _)| rows.contains(&p.y))
                .map(|(p, &drop)| ((p.y - rows.start).min(rows.end - p.y), drop))
                .fold((0.0f32, f32::MAX), |(far, low), (in_, drop)| {
                    (far.max(in_), low.min(drop))
                })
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
        let (_, layout) = walls(&blocks);
        let (far, low) = reach(&layout);
        assert!(far >= 2.0, "the cliff runs {far} m into the slope");
        assert!(far <= 13.0, "the cliff runs on across the slope: {far} m");
        assert!(low < 0.3, "its drop there falls to {low} m");
        let (_, again) = walls(&blocks);
        assert_eq!(layout, again, "the same blocks give the same pieces");
    }

    /// The segments as [`cliffs`] lays them (mitred, tailed, rounded) and the kit's pieces
    /// on them.
    fn laid(blocks: &Blocks) -> (Vec<Segment>, Placed) {
        let terrain = blocks.terrain(128);
        let side = terrain.vertices() as usize;
        let heights = Heights {
            bytes: &terrain.heights.0,
            side,
        };
        let cells = classify(blocks, terrain.span() as usize);
        let recipe = recipe();
        let mut segments = contours(&heights, &heights, &cells, side);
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
        let mut blocks = Blocks::flat(128);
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
        let (segments, placed) = laid(&blocks);
        let kit = &placed.layout.kits[0];
        // The mesa's wall (thirteen levels, twelve over the notch): pieces along its top
        // level and its lowest two only, and a plain face over the levels between.
        let mut tall = 0;
        for p in kit.pieces.iter().filter(|p| p.nominal > 30.0) {
            assert!(
                (p.offset, p.height) == (0.0, 3.0)
                    || (p.offset, p.height) == (6.0 - p.nominal, 6.0),
                "a piece {} m down a wall of {} m",
                -p.offset,
                p.nominal
            );
            tall += 1;
        }
        assert!(tall > 20, "the mesa keeps its rim and its foot");
        assert!(
            kit.sheets.iter().any(|s| (s.upper, s.lower, s.nominal)
                == (3.0 - SHEET_LAP, 33.0 + SHEET_LAP, 39.0)
                && s.to - s.from > 20.0),
            "{:?}",
            kit.sheets
        );
        let mut models = |name: &str| Some(Arc::new(model(name)));
        let mesh = bake(kit, &mut models);
        let triangles: Vec<[Vec3; 3]> = mesh
            .indices
            .chunks_exact(3)
            .map(|t| [0, 1, 2].map(|k| Vec3::from(mesh.vertices[t[k] as usize].position)))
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
        assert!(
            kit.paths.iter().all(|p| p.points.len() > 2),
            "no stem lies apart from its wall"
        );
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
}
