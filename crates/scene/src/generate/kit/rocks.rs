//! A rock kit's rocks along one run (D193, [`rocks_along`]): the run's line smoothed into a
//! curve and laid on the drawn curve it follows (D196, [`follow`]), then face rocks, lip
//! slabs and rubble along it, ZeroSpace's Canyon, measured.

use super::runs::{Line, Node, project};
use canopy_content::map::outline::Stretches;
use canopy_render::environment::{KitRock, KitRocks};
use canopy_render::terrain::rocks::{RockEdge, RockPiece};
use glam::Vec2;
use std::collections::BTreeMap;

/// Metres a level drops.
pub(super) const LEVEL: f32 = canopy_content::map::blocks::LEVEL_HEIGHT;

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
pub(super) struct Edges {
    buckets: BTreeMap<(i32, i32), Vec<(Vec2, Vec2)>>,
}

impl Edges {
    const BUCKET: f32 = 2.0;

    pub(super) fn new(
        curves: &[(Vec2, Vec2)],
        ground: Option<&super::super::cells::Heights>,
    ) -> Self {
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
                let w = 1.0
                    - super::super::smoothstep(FOLLOW_FULL, FOLLOW_REACH, (q - node.p).length());
                node.p += (q - node.p) * w;
            }
            node
        })
        .collect();
    Line::new(nodes)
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

/// A share in 0…1 from a hash's bits `shift`…`shift + 16`.
fn unit(h: u64, shift: u32) -> f32 {
    ((h >> shift) & 0xffff) as f32 / 65535.0
}

/// Metres a face rock's top stands under the plateau (under the lip slabs): close enough
/// that the wall's sheet never shows between them.
const FACE_UNDER: f32 = 0.15;

/// Metres a lip slab's highest point stands over the plateau before the rock shader planes
/// it (`vs_rock`): whatever of the model stands above its plane lies flat on it.
pub(super) const SLAB_RISE: f32 = 0.15;

/// Metres a lip slab's planed top lies over the plateau (and the wall's top, 1 cm over it):
/// painted with the ground up to its line, it reads as the ground there, and as stone past
/// it, behind the wall's edge too (D193).
pub(super) const LIP_LIFT: f32 = 0.02;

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
pub(super) fn rocks_along(
    kit: &KitRocks,
    line: &Line,
    edges: &Edges,
    ground: Option<&super::super::cells::Heights>,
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
