//! Outlines (D191): curve terrain over the 1 m cells. An outline is a closed curve through
//! control points (centripetal Catmull-Rom, smooth through every point unless a point is
//! sharp), with a level chosen from the block levels and a kind (ground, closed rock or
//! void). Outlines stack in their order in `terrain/outlines.json`, the last on top.
//!
//! - **Cells**: whenever the outlines change, they are laid over the base layer (the blocks
//!   the cell tools painted, kept in `terrain/blocks-base.grid`) into the blocks
//!   ([`rasterise`]): a cell whose middle lies in an outline takes the topmost one's level
//!   and kind; where the curve crosses a cell from corner to corner the cell takes the
//!   higher side and a diagonal cut towards the lower (D190), so the walkable edge lies
//!   within about half a metre of the curve. The result is stored in `blocks.grid` with the
//!   grids it makes, so a map plays the same however the curve maths changes later.
//! - **Settings** per control point, read "from this point on along the curve": today
//!   `seed` (the rock kit's rocks there, D193, rerolled) and `skirt` (whether the walls there
//!   wear their rocks); later fields join the same
//!   object.
//! - **Deterministic**: plain `f64` arithmetic and `sqrt` only, in index order.

use super::blocks::{Block, BlockKind, Cut, MAX_LEVEL};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The longest step between the curve's samples, metres.
pub const SAMPLE_STEP: f64 = 0.25;

/// What an outline's inside is.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "lowercase")]
pub enum OutlineKind {
    /// Walkable ground at its level.
    #[default]
    Ground,
    /// Solid rock (the frame): nothing walks or builds there.
    Closed,
    /// A bottomless chasm.
    Void,
    /// A lake (D191): water with a free surface and depth ([`super::curves::Lake`]); without
    /// one, deep water at its level as painted water lies (D141).
    Water,
}

impl OutlineKind {
    pub const ALL: [OutlineKind; 4] = [
        OutlineKind::Ground,
        OutlineKind::Closed,
        OutlineKind::Void,
        OutlineKind::Water,
    ];

    /// The block kind its cells take (a lake's: shallow or deep by its depth,
    /// [`super::curves::Lake::kind`]).
    pub fn block(self) -> BlockKind {
        match self {
            OutlineKind::Ground => BlockKind::Ground,
            OutlineKind::Closed => BlockKind::Rock,
            OutlineKind::Void => BlockKind::Void,
            OutlineKind::Water => BlockKind::Deep,
        }
    }

    /// As the editor names it.
    pub fn name(self) -> &'static str {
        match self {
            OutlineKind::Ground => "Ground",
            OutlineKind::Closed => "Rock",
            OutlineKind::Void => "Void",
            OutlineKind::Water => "Water",
        }
    }

    /// As the file names it.
    pub fn key(self) -> &'static str {
        match self {
            OutlineKind::Ground => "ground",
            OutlineKind::Closed => "closed",
            OutlineKind::Void => "void",
            OutlineKind::Water => "water",
        }
    }

    /// The kind named `name` (`ground`, `closed` or `rock`, `void`, `water`).
    pub fn named(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|k| k.key().eq_ignore_ascii_case(name) || k.name().eq_ignore_ascii_case(name))
    }
}

/// What a control point sets for the curve from it on, until a later point sets the same.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PointSettings {
    /// The rock kit's rocks along the walls there (D193): another seed, other rocks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seed: Option<u32>,
    /// Whether the walls there wear their skirt (D193: a rock kit's face rocks and
    /// rubble); without it the wall is its plain sheet under the lip. Absent: they do.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skirt: Option<bool>,
}

impl PointSettings {
    pub fn is_empty(&self) -> bool {
        self.seed.is_none() && self.skirt.is_none()
    }
}

/// One outline, as the map stores it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Outline {
    pub id: String,
    /// Control points in world metres (x, z), a closed loop: the last joins the first.
    pub points: Vec<[f32; 2]>,
    /// The points that are corners: the curve passes through them with no tangent
    /// continuity. Every other point is smooth.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sharp: Vec<usize>,
    /// The block level its inside takes (0–15).
    pub level: u8,
    pub kind: OutlineKind,
    /// Per control point (its index), what holds from it on along the curve.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub settings: BTreeMap<usize, PointSettings>,
}

// Points are never NaN: the map check and the editor keep them on the map.
impl Eq for Outline {}

/// A point of an outline's curve: where it is (world metres) and the stretch it lies on
/// (the control point it runs from).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sample {
    pub p: [f64; 2],
    pub segment: usize,
    /// How far along its stretch: 0 at its control point, towards 1 at the next.
    pub t: f64,
}

impl Sample {
    /// Its curve parameter: the stretch and the fraction along it.
    pub fn along(&self) -> f64 {
        self.segment as f64 + self.t
    }
}

/// A point or direction in world metres (x, z).
pub type V = [f64; 2];

fn sub(a: V, b: V) -> V {
    [a[0] - b[0], a[1] - b[1]]
}

fn add(a: V, b: V) -> V {
    [a[0] + b[0], a[1] + b[1]]
}

fn scale(a: V, s: f64) -> V {
    [a[0] * s, a[1] * s]
}

fn length(a: V) -> f64 {
    (a[0] * a[0] + a[1] * a[1]).sqrt()
}

/// The Hermite tangents at `p1` and `p2` of the centripetal Catmull-Rom segment from `p1`
/// to `p2` (no cusps or loops however unevenly the points lie); a sharp end takes the
/// chord, so a corner keeps the angle its neighbours make.
fn tangents(p: [V; 4], sharp: [bool; 2]) -> (V, V) {
    let [p0, p1, p2, p3] = p;
    let chord = sub(p2, p1);
    let d01 = length(sub(p1, p0)).sqrt();
    let d12 = length(chord).sqrt();
    let d23 = length(sub(p3, p2)).sqrt();
    if d12 < 1e-9 {
        return ([0.0; 2], [0.0; 2]);
    }
    let m1 = if sharp[0] || d01 < 1e-9 {
        chord
    } else {
        add(
            chord,
            scale(
                sub(
                    scale(sub(p1, p0), 1.0 / d01),
                    scale(sub(p2, p0), 1.0 / (d01 + d12)),
                ),
                d12,
            ),
        )
    };
    let m2 = if sharp[1] || d23 < 1e-9 {
        chord
    } else {
        add(
            chord,
            scale(
                sub(
                    scale(sub(p3, p2), 1.0 / d23),
                    scale(sub(p3, p1), 1.0 / (d12 + d23)),
                ),
                d12,
            ),
        )
    };
    (m1, m2)
}

/// Control point `i` of a curve as `f64`: round the loop, or held at an open curve's ends.
fn control(points: &[[f32; 2]], i: isize, closed: bool) -> V {
    let n = points.len() as isize;
    let k = if closed {
        i.rem_euclid(n)
    } else {
        i.clamp(0, n - 1)
    };
    let q = points[k as usize];
    [f64::from(q[0]), f64::from(q[1])]
}

/// Stretch `i` of a curve (from control point `i` to the next): its ends and Hermite
/// tangents. An open curve's ends take their chord.
fn stretch(points: &[[f32; 2]], sharp: &[usize], closed: bool, i: usize) -> [V; 4] {
    let n = points.len();
    let k = i as isize;
    let (p1, p2) = (control(points, k, closed), control(points, k + 1, closed));
    let (m1, m2) = tangents(
        [
            control(points, k - 1, closed),
            p1,
            p2,
            control(points, k + 2, closed),
        ],
        [sharp.contains(&(i % n)), sharp.contains(&((i + 1) % n))],
    );
    [p1, p2, m1, m2]
}

/// How many stretches a curve of `n` points has.
fn stretches(n: usize, closed: bool) -> usize {
    match (n, closed) {
        (0 | 1, _) => 0,
        (_, true) => n,
        (_, false) => n - 1,
    }
}

/// The point at `t` of a Hermite stretch and its derivative.
fn hermite([p1, p2, m1, m2]: [V; 4], t: f64) -> (V, V) {
    let (t2, t3) = (t * t, t * t * t);
    let p = add(
        add(
            scale(p1, 2.0 * t3 - 3.0 * t2 + 1.0),
            scale(m1, t3 - 2.0 * t2 + t),
        ),
        add(scale(p2, -2.0 * t3 + 3.0 * t2), scale(m2, t3 - t2)),
    );
    let d = add(
        add(
            scale(p1, 6.0 * t2 - 6.0 * t),
            scale(m1, 3.0 * t2 - 4.0 * t + 1.0),
        ),
        add(
            scale(p2, -6.0 * t2 + 6.0 * t),
            scale(m2, 3.0 * t2 - 2.0 * t),
        ),
    );
    (p, d)
}

/// A curve through `points` (centripetal Catmull-Rom, smooth through every point but the
/// `sharp` ones), sampled at most [`SAMPLE_STEP`] apart (on each stretch's control
/// polygon): a closed loop from its first point round to just before it again, an open
/// curve from its first point to its last.
pub fn sample(points: &[[f32; 2]], sharp: &[usize], closed: bool) -> Vec<Sample> {
    let n = points.len();
    let count = stretches(n, closed);
    if count == 0 {
        return (0..n)
            .map(|i| Sample {
                p: control(points, i as isize, closed),
                segment: i,
                t: 0.0,
            })
            .collect();
    }
    let mut out = Vec::new();
    for i in 0..count {
        let s = stretch(points, sharp, closed, i);
        let [p1, p2, m1, m2] = s;
        // The stretch's Bézier control polygon: three times its longest leg bounds the
        // curve's speed.
        let legs = [
            length(m1) / 3.0,
            length(sub(sub(p2, p1), scale(add(m1, m2), 1.0 / 3.0))),
            length(m2) / 3.0,
        ];
        let fastest = 3.0 * legs.into_iter().fold(0.0, f64::max);
        let steps = ((fastest / SAMPLE_STEP).ceil() as usize).clamp(1, 1 << 16);
        for k in 0..steps {
            let t = k as f64 / steps as f64;
            out.push(Sample {
                p: hermite(s, t).0,
                segment: i,
                t,
            });
        }
    }
    if !closed {
        out.push(Sample {
            p: control(points, n as isize - 1, false),
            segment: count - 1,
            t: 1.0,
        });
    }
    out
}

/// The point of a curve at `along` (stretch `floor(along)` and the fraction of the way
/// along it) and its direction there (not normalised); `along` wraps round a loop and is
/// held to an open curve's ends.
pub fn evaluate(points: &[[f32; 2]], sharp: &[usize], closed: bool, along: f64) -> (V, V) {
    let count = stretches(points.len(), closed);
    if count == 0 {
        let p = points
            .first()
            .map_or([0.0; 2], |q| [f64::from(q[0]), f64::from(q[1])]);
        return (p, [1.0, 0.0]);
    }
    let along = if along.is_finite() { along } else { 0.0 };
    let along = if closed {
        along.rem_euclid(count as f64)
    } else {
        along.clamp(0.0, count as f64)
    };
    let i = (along.floor() as usize).min(count - 1);
    hermite(stretch(points, sharp, closed, i), along - i as f64)
}

/// Twice the signed area the control points enclose (positive anticlockwise in x, z).
fn signed_area(points: &[[f32; 2]]) -> f64 {
    let n = points.len();
    (0..n)
        .map(|i| {
            let (a, b) = (points[i], points[(i + 1) % n]);
            f64::from(a[0]) * f64::from(b[1]) - f64::from(b[0]) * f64::from(a[1])
        })
        .sum()
}

/// The unit normal pointing out of the closed curve through `points` at `along`.
pub fn outward(points: &[[f32; 2]], sharp: &[usize], along: f64) -> V {
    let (_, d) = evaluate(points, sharp, true, along);
    let l = length(d).max(1e-12);
    let (tx, tz) = (d[0] / l, d[1] / l);
    if signed_area(points) > 0.0 {
        [tz, -tx]
    } else {
        [-tz, tx]
    }
}

/// The parameter (`along`) of the sample of `curve` nearest world point `p`, and how far
/// from it `p` lies.
pub fn nearest(curve: &[Sample], p: V) -> Option<(f64, f64)> {
    curve
        .iter()
        .map(|s| (s.along(), length(sub(s.p, p))))
        .min_by(|a, b| a.1.total_cmp(&b.1))
}

/// Where along a curve its length's fraction `f` (0–1) lies, as a parameter (`along`).
pub fn along_fraction(curve: &[Sample], closed: bool, f: f64) -> f64 {
    let n = curve.len();
    if n == 0 {
        return 0.0;
    }
    let last = if closed { n } else { n - 1 };
    let total: f64 = (0..last)
        .map(|k| length(sub(curve[(k + 1) % n].p, curve[k].p)))
        .sum();
    let goal = total * f.clamp(0.0, 1.0);
    let mut run = 0.0;
    for k in 0..last {
        let leg = length(sub(curve[(k + 1) % n].p, curve[k].p));
        if run + leg >= goal && leg > 0.0 {
            let (a, b) = (curve[k].along(), curve[(k + 1) % n].along());
            // Round the loop the next sample's parameter starts again at 0.
            let b = if b < a { stretches_of(curve) as f64 } else { b };
            return a + (b - a) * (goal - run) / leg;
        }
        run += leg;
    }
    curve[n - 1].along()
}

/// The stretches the samples run over.
fn stretches_of(curve: &[Sample]) -> usize {
    curve.last().map_or(0, |s| s.segment + 1)
}

impl Outline {
    pub fn is_sharp(&self, i: usize) -> bool {
        self.sharp.contains(&i)
    }

    fn point(&self, i: usize) -> V {
        let q = self.points[i % self.points.len()];
        [f64::from(q[0]), f64::from(q[1])]
    }

    /// The area its control points enclose, square metres.
    pub fn area(&self) -> f64 {
        let n = self.points.len();
        let twice: f64 = (0..n)
            .map(|i| {
                let (a, b) = (self.point(i), self.point(i + 1));
                a[0] * b[1] - b[0] * a[1]
            })
            .sum();
        (twice * 0.5).abs()
    }

    /// The block a cell inside it takes over `under` (the base layer's block there, whose
    /// face style it keeps).
    pub fn block(&self, under: Block) -> Block {
        Block {
            level: self.level.min(MAX_LEVEL),
            kind: self.kind.block(),
            cut: Cut::None,
            ramp: 0,
            style: under.style,
        }
    }

    /// The curve, sampled at most [`SAMPLE_STEP`] apart (on its control polygon), from the
    /// first point round to just before it again.
    pub fn curve(&self) -> Vec<Sample> {
        sample(&self.points, &self.sharp, true)
    }

    /// The point of the curve at `along` (control point `floor(along)` and the fraction of
    /// the way to the next, round the loop) and the curve's direction there (not
    /// normalised).
    pub fn at(&self, along: f64) -> (V, V) {
        evaluate(&self.points, &self.sharp, true, along)
    }

    /// Whether its points run anticlockwise in the (x, z) plane (x right, z down the
    /// page): its outward side is then to the right of its direction.
    pub fn anticlockwise(&self) -> bool {
        signed_area(&self.points) > 0.0
    }

    /// The unit normal pointing out of it at `along`.
    pub fn outward(&self, along: f64) -> V {
        outward(&self.points, &self.sharp, along)
    }

    /// What `get` reads from the settings in force on stretch `segment` (from control
    /// point `segment` to the next): the nearest point at or before it that sets it,
    /// round the loop.
    pub fn setting<T>(
        &self,
        segment: usize,
        get: impl Fn(&PointSettings) -> Option<T>,
    ) -> Option<T> {
        let n = self.points.len().max(1);
        (0..n).find_map(|back| {
            let i = (segment % n + n - back) % n;
            self.settings.get(&i).and_then(&get)
        })
    }

    /// The rocks' seed on stretch `segment` (0 where nothing sets one).
    pub fn seed(&self, segment: usize) -> u32 {
        self.setting(segment, |s| s.seed).unwrap_or(0)
    }

    /// Another seed for stretch `segment` alone: its own seed one up, the next stretch
    /// keeping the seed it had.
    pub fn reroll(&mut self, segment: usize) {
        let n = self.points.len();
        if n == 0 {
            return;
        }
        let (i, next) = (segment % n, (segment + 1) % n);
        let (here, after) = (self.seed(i), self.seed(next));
        if next != i && self.settings.get(&next).is_none_or(|s| s.seed.is_none()) {
            self.settings.entry(next).or_default().seed = Some(after);
        }
        self.settings.entry(i).or_default().seed = Some(here.wrapping_add(1));
    }

    /// Whether stretch `segment`'s walls wear their skirt (they do where nothing says).
    pub fn skirt(&self, segment: usize) -> bool {
        self.setting(segment, |s| s.skirt).unwrap_or(true)
    }

    /// The skirt on or off for stretch `segment` alone: the next stretch keeps what it had.
    pub fn set_skirt(&mut self, segment: usize, on: bool) {
        let n = self.points.len();
        if n == 0 {
            return;
        }
        let (i, next) = (segment % n, (segment + 1) % n);
        let after = self.skirt(next);
        if next != i && self.settings.get(&next).is_none_or(|s| s.skirt.is_none()) {
            self.settings.entry(next).or_default().skirt = Some(after);
        }
        self.settings.entry(i).or_default().skirt = Some(on);
    }

    /// A new control point at `p` after point `segment`: the stretch keeps its settings.
    pub fn insert(&mut self, segment: usize, p: [f32; 2]) {
        let at = (segment + 1).min(self.points.len());
        self.points.insert(at, p);
        for s in &mut self.sharp {
            if *s >= at {
                *s += 1;
            }
        }
        self.settings = std::mem::take(&mut self.settings)
            .into_iter()
            .map(|(k, v)| (if k >= at { k + 1 } else { k }, v))
            .collect();
    }

    /// Takes control point `i` away, with its corner and settings.
    pub fn remove(&mut self, i: usize) {
        if i >= self.points.len() {
            return;
        }
        self.points.remove(i);
        self.sharp.retain(|&s| s != i);
        for s in &mut self.sharp {
            if *s > i {
                *s -= 1;
            }
        }
        self.settings = std::mem::take(&mut self.settings)
            .into_iter()
            .filter(|(k, _)| *k != i)
            .map(|(k, v)| (if k > i { k - 1 } else { k }, v))
            .collect();
    }

    /// Makes point `i` a corner, or smooth again.
    pub fn set_sharp(&mut self, i: usize, sharp: bool) {
        self.sharp.retain(|&s| s != i);
        if sharp && i < self.points.len() {
            self.sharp.push(i);
            self.sharp.sort_unstable();
        }
    }

    /// Whether world point (`x`, `z`) lies inside its curve.
    pub fn contains(&self, x: f64, z: f64) -> bool {
        let curve = self.curve();
        let n = curve.len();
        let mut inside = false;
        for k in 0..n {
            let (a, b) = (curve[k].p, curve[(k + 1) % n].p);
            if (a[1] > z) != (b[1] > z) {
                let cx = a[0] + (z - a[1]) * (b[0] - a[0]) / (b[1] - a[1]);
                if x < cx {
                    inside = !inside;
                }
            }
        }
        inside
    }
}

/// Why the outlines of a map of `size` cells cannot be laid, one message each.
pub fn check(outlines: &[Outline], size: u32) -> Vec<String> {
    let mut out = Vec::new();
    let halo = super::MAP_HALO as f32;
    let (low, high) = (-halo, size as f32 + halo);
    let mut seen = std::collections::BTreeSet::new();
    for o in outlines {
        let name = if o.id.is_empty() {
            "an outline".to_string()
        } else {
            format!("outline {}", o.id)
        };
        if o.id.is_empty() {
            out.push(format!("{name} has no id"));
        } else if !seen.insert(o.id.as_str()) {
            out.push(format!("{name}: its id is taken by another outline"));
        }
        if o.points.len() < 3 {
            out.push(format!("{name} needs at least 3 points"));
        } else if o.area() < 0.01 {
            out.push(format!("{name} encloses no area"));
        }
        if o.level > MAX_LEVEL {
            out.push(format!(
                "{name}: level {} is over the highest, {MAX_LEVEL}",
                o.level
            ));
        }
        for (i, p) in o.points.iter().enumerate() {
            if !p.iter().all(|v| v.is_finite() && (low..=high).contains(v)) {
                out.push(format!("{name}: point {i} lies off the map"));
            }
        }
        for &s in &o.sharp {
            if s >= o.points.len() {
                out.push(format!("{name}: sharp point {s} does not exist"));
            }
        }
        for &k in o.settings.keys() {
            if k >= o.points.len() {
                out.push(format!(
                    "{name}: settings for point {k}, which does not exist"
                ));
            }
        }
    }
    out
}

/// Which outline covers each sample of a lattice three a cell (at a sixth, half and five
/// sixths of each cell), over the cells `x0..x1` × `z0..z1`: 0 none, otherwise the
/// outline's index plus one, the topmost winning.
struct Lattice {
    x0: i64,
    z0: i64,
    width: usize,
    height: usize,
    labels: Vec<u16>,
}

impl Lattice {
    fn new(outlines: &[Outline], side: u32) -> Option<Self> {
        let halo = f64::from(super::MAP_HALO);
        let last = i64::from(side);
        // The cells every outline's curve reaches, clamped to the grid.
        let mut bounds: Option<(f64, f64, f64, f64)> = None;
        let curves: Vec<Vec<Sample>> = outlines.iter().map(Outline::curve).collect();
        for curve in &curves {
            for s in curve {
                let (x, z) = (s.p[0] + halo, s.p[1] + halo);
                bounds = Some(match bounds {
                    Some((a, b, c, d)) => (a.min(x), b.min(z), c.max(x), d.max(z)),
                    None => (x, z, x, z),
                });
            }
        }
        let (bx0, bz0, bx1, bz1) = bounds?;
        let x0 = (bx0.floor() as i64).clamp(0, last);
        let z0 = (bz0.floor() as i64).clamp(0, last);
        let x1 = (bx1.ceil() as i64 + 1).clamp(0, last);
        let z1 = (bz1.ceil() as i64 + 1).clamp(0, last);
        if x1 <= x0 || z1 <= z0 {
            return None;
        }
        let (width, height) = (3 * (x1 - x0) as usize, 3 * (z1 - z0) as usize);
        let mut labels = vec![0u16; width * height];
        // The lattice's k-th row or column lies at (k + 0.5) / 3 cells from the grid's
        // corner.
        let first = |v: f64| ((3.0 * v - 0.5).ceil() as i64).max(0);
        for (index, curve) in curves.iter().enumerate() {
            let n = curve.len();
            if n < 3 {
                continue;
            }
            let label = (index + 1).min(usize::from(u16::MAX)) as u16;
            let mut rows: Vec<Vec<f64>> = vec![Vec::new(); height];
            for k in 0..n {
                let (a, b) = (curve[k].p, curve[(k + 1) % n].p);
                let (ax, az, bx, bz) = (a[0] + halo, a[1] + halo, b[0] + halo, b[1] + halo);
                if az == bz {
                    continue;
                }
                let (lo, hi) = if az < bz { (az, bz) } else { (bz, az) };
                // Rows with lo <= y < hi, in the lattice's own rows.
                let from = first(lo - z0 as f64);
                let to = first(hi - z0 as f64).min(height as i64);
                for row in from..to {
                    let y = (row as f64 + 0.5) / 3.0 + z0 as f64;
                    rows[row as usize].push(ax + (y - az) * (bx - ax) / (bz - az));
                }
            }
            for (row, xs) in rows.iter_mut().enumerate() {
                xs.sort_by(f64::total_cmp);
                for pair in xs.chunks_exact(2) {
                    let from = first(pair[0] - x0 as f64);
                    let to = first(pair[1] - x0 as f64).min(width as i64);
                    for column in from..to {
                        labels[row * width + column as usize] = label;
                    }
                }
            }
        }
        Some(Self {
            x0,
            z0,
            width,
            height,
            labels,
        })
    }

    /// The label at lattice sample (`i`, `j`) of cell (`x`, `z`) (each 0–2).
    fn at(&self, x: i64, z: i64, i: i64, j: i64) -> u16 {
        let (lx, lz) = (3 * (x - self.x0) + i, 3 * (z - self.z0) + j);
        if lx < 0 || lz < 0 || lx >= self.width as i64 || lz >= self.height as i64 {
            return 0;
        }
        self.labels[lz as usize * self.width + lx as usize]
    }
}

/// The blocks `outlines` make over the base layer `base` (`side` × `side` blocks, row by
/// row from the halo's corner), and which cells an outline took.
///
/// A cell takes what lies at its middle: the topmost outline there, or the base. Where the
/// curve crosses a cell from corner to corner (two triangles of the cell on each side,
/// by their middles), the cell takes the higher side and a diagonal cut whose triangle
/// gives way to the lower one, when the cell's neighbours there are what the cut takes
/// (D190's rule: a cut triangle takes the lower of its two neighbours).
pub fn rasterise(
    outlines: &[Outline],
    lakes: &[super::curves::Lake],
    base: &[Block],
    side: u32,
) -> (Vec<Block>, Vec<bool>) {
    let _span = tracing::info_span!("outlines_rasterise").entered();
    let mut columns = base.to_vec();
    let mut taken = vec![false; base.len()];
    let n = side as i64;
    if base.len() != (n * n) as usize {
        return (columns, taken);
    }
    let Some(lattice) = Lattice::new(outlines, side) else {
        return (columns, taken);
    };
    let (x0, z0) = (lattice.x0, lattice.z0);
    let (x1, z1) = (
        x0 + lattice.width as i64 / 3,
        z0 + lattice.height as i64 / 3,
    );
    let index = |x: i64, z: i64| (z * n + x) as usize;
    let block = |label: u16, x: i64, z: i64| -> Block {
        let under = base[index(x, z)];
        match label {
            0 => under,
            l => super::curves::outline_block(&outlines[usize::from(l) - 1], lakes, under),
        }
    };
    // First what each cell takes, and the cut it would want: (its label, the other side's
    // label and the corner given to it).
    let mut wants: Vec<(i64, i64, Cut, u16)> = Vec::new();
    for z in z0..z1 {
        for x in x0..x1 {
            let centre = lattice.at(x, z, 1, 1);
            let (north, south) = (lattice.at(x, z, 1, 0), lattice.at(x, z, 1, 2));
            let (west, east) = (lattice.at(x, z, 0, 1), lattice.at(x, z, 2, 1));
            // A diagonal split: (one half's label, the other's, the corners of each half).
            let split = if north == west && south == east && north != south {
                Some((north, south, Cut::NorthWest, Cut::SouthEast))
            } else if north == east && south == west && north != south {
                Some((north, south, Cut::NorthEast, Cut::SouthWest))
            } else {
                None
            };
            let mut label = centre;
            if let Some((a, b, corner_a, corner_b)) = split {
                let (da, db) = (block(a, x, z).depth(), block(b, x, z).depth());
                let keep_a = match da.cmp(&db) {
                    std::cmp::Ordering::Greater => true,
                    std::cmp::Ordering::Less => false,
                    std::cmp::Ordering::Equal => centre != b,
                };
                // The cut removes the other half's corner.
                let (keep, other, cut) = if keep_a {
                    (a, b, corner_b)
                } else {
                    (b, a, corner_a)
                };
                label = keep;
                wants.push((x, z, cut, other));
            }
            let i = index(x, z);
            columns[i] = block(label, x, z);
            taken[i] = label != 0;
        }
    }
    // Then the cuts whose triangle takes what lies beyond the curve.
    for (x, z, cut, other) in wants {
        let (cx, cz) = cut.corner().unwrap_or((0, 0));
        let at = |x: i64, z: i64| columns[index(x.clamp(0, n - 1), z.clamp(0, n - 1))];
        let (a, b) = (at(x + i64::from(cx), z), at(x, z + i64::from(cz)));
        let fill = if a.depth() <= b.depth() { a } else { b };
        let wanted = block(other, x, z);
        let same = fill.kind == wanted.kind
            && (fill.level == wanted.level || wanted.kind == BlockKind::Void);
        if same {
            columns[index(x, z)].cut = cut;
        }
    }
    (columns, taken)
}

/// The cells (index `z × side + x`, halo included) whose middle lies inside one of
/// `outlines`, with the topmost one's index plus one.
pub fn middles(outlines: &[Outline], side: u32) -> Vec<(u32, u16)> {
    let Some(lattice) = Lattice::new(outlines, side) else {
        return Vec::new();
    };
    let (x0, z0) = (lattice.x0, lattice.z0);
    let mut out = Vec::new();
    for z in z0..z0 + lattice.height as i64 / 3 {
        for x in x0..x0 + lattice.width as i64 / 3 {
            let label = lattice.at(x, z, 1, 1);
            if label != 0 {
                out.push(((z * i64::from(side) + x) as u32, label));
            }
        }
    }
    out
}

/// Where the outlines' curves run, for the settings of the stretch nearest a point: the
/// rock kit (D193) reads the seed of the wall it lays along.
#[derive(Debug, Clone, Default)]
pub struct Stretches {
    /// Pieces of curve: ends (world metres), and the seed and the skirt in force there.
    pieces: Vec<([f32; 2], [f32; 2], u32, bool)>,
    /// The pieces by [`BUCKET`]-metre square.
    buckets: BTreeMap<(i32, i32), Vec<u32>>,
}

/// How far from a curve a wall still takes its stretch's settings, metres.
pub const REACH: f32 = 2.0;
const BUCKET: f32 = 4.0;

impl Stretches {
    pub fn new(outlines: &[Outline]) -> Self {
        let mut out = Self::default();
        for o in outlines {
            let curve = o.curve();
            let n = curve.len();
            if n < 2 {
                continue;
            }
            for k in 0..n {
                let (a, b) = (curve[k].p, curve[(k + 1) % n].p);
                let a = [a[0] as f32, a[1] as f32];
                let b = [b[0] as f32, b[1] as f32];
                let index = out.pieces.len() as u32;
                out.pieces
                    .push((a, b, o.seed(curve[k].segment), o.skirt(curve[k].segment)));
                let bucket = |v: f32| (v / BUCKET).floor() as i32;
                for bx in bucket(a[0].min(b[0]))..=bucket(a[0].max(b[0])) {
                    for bz in bucket(a[1].min(b[1]))..=bucket(a[1].max(b[1])) {
                        out.buckets.entry((bx, bz)).or_default().push(index);
                    }
                }
            }
        }
        out
    }

    /// The seed of the stretch of curve nearest world point (`x`, `z`) within [`REACH`];
    /// 0 with none near.
    pub fn seed_at(&self, x: f32, z: f32) -> u32 {
        self.nearest(x, z).map_or(0, |(seed, _)| seed)
    }

    /// Whether the stretch of curve nearest world point (`x`, `z`) within [`REACH`] wears
    /// its skirt; with none near, it does.
    pub fn skirt_at(&self, x: f32, z: f32) -> bool {
        self.nearest(x, z).is_none_or(|(_, skirt)| skirt)
    }

    /// The seed and the skirt of the stretch of curve nearest (`x`, `z`) within [`REACH`].
    fn nearest(&self, x: f32, z: f32) -> Option<(u32, bool)> {
        if self.pieces.is_empty() {
            return None;
        }
        let (bx, bz) = ((x / BUCKET).floor() as i32, (z / BUCKET).floor() as i32);
        let mut best = (REACH * REACH, None);
        for dz in -1..=1 {
            for dx in -1..=1 {
                for &i in self.buckets.get(&(bx + dx, bz + dz)).into_iter().flatten() {
                    let (a, b, seed, skirt) = self.pieces[i as usize];
                    let (abx, abz) = (b[0] - a[0], b[1] - a[1]);
                    let len = abx * abx + abz * abz;
                    let t = if len > 0.0 {
                        (((x - a[0]) * abx + (z - a[1]) * abz) / len).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    let (px, pz) = (a[0] + abx * t - x, a[1] + abz * t - z);
                    let d = px * px + pz * pz;
                    if d < best.0 {
                        best = (d, Some((seed, skirt)));
                    }
                }
            }
        }
        best.1
    }
}

#[cfg(test)]
mod tests {
    use super::super::MAP_HALO;
    use super::super::blocks::{BASE_HEIGHT, Blocks, LEVEL_HEIGHT};
    use super::*;

    /// A circle of `n` smooth points round (`cx`, `cz`).
    fn circle(id: &str, cx: f32, cz: f32, r: f32, n: usize, level: u8) -> Outline {
        Outline {
            id: id.into(),
            points: (0..n)
                .map(|i| {
                    let a = i as f32 / n as f32 * std::f32::consts::TAU;
                    [cx + r * a.cos(), cz + r * a.sin()]
                })
                .collect(),
            sharp: Vec::new(),
            level,
            kind: OutlineKind::Ground,
            settings: BTreeMap::new(),
        }
    }

    fn laid(outlines: Vec<Outline>) -> Blocks {
        let mut blocks = Blocks::flat(128);
        let (columns, _) = rasterise(&outlines, &[], &blocks.columns, blocks.side);
        blocks.columns = columns;
        blocks
    }

    /// The effective block under world point (`x`, `z`), its cut taken into account.
    fn under(blocks: &Blocks, x: f32, z: f32) -> Block {
        let (wx, wz) = (x + MAP_HALO as f32, z + MAP_HALO as f32);
        let (cx, cz) = (wx.floor(), wz.floor());
        blocks.sample(cx as i32, cz as i32, wx - cx, wz - cz)
    }

    /// Smooth by default: the curve through eight points of a circle stays within a few
    /// centimetres of the circle all round, with no corner at the points.
    #[test]
    fn a_curve_is_smooth_through_its_points_unless_a_point_is_sharp() {
        let smooth = circle("a", 64.0, 64.0, 20.0, 8, 2);
        let curve = smooth.curve();
        for s in &curve {
            let r = length(sub(s.p, [64.0, 64.0]));
            assert!((r - 20.0).abs() < 0.5, "{r} m from the middle");
        }
        // Samples lie at most a step apart, and the curve turns gently everywhere.
        let n = curve.len();
        let mut sharpest: f64 = 1.0;
        for k in 0..n {
            let (a, b, c) = (curve[k].p, curve[(k + 1) % n].p, curve[(k + 2) % n].p);
            assert!(length(sub(b, a)) <= SAMPLE_STEP + 1e-9);
            let (u, v) = (sub(b, a), sub(c, b));
            sharpest =
                sharpest.min((u[0] * v[0] + u[1] * v[1]) / (length(u) * length(v)).max(1e-12));
        }
        assert!(sharpest > 0.99, "a smooth curve turns {sharpest} at most");
        // One sharp point: a corner there, the curve still through it.
        let mut cornered = smooth.clone();
        cornered.set_sharp(2, true);
        assert_eq!(cornered.sharp, vec![2]);
        let curve = cornered.curve();
        let at = curve.iter().position(|s| s.segment == 2).unwrap();
        let point = cornered.point(2);
        assert!(length(sub(curve[at].p, point)) < 1e-9, "it passes through");
        let (u, v) = (
            sub(curve[at].p, curve[at - 1].p),
            sub(curve[at + 1].p, curve[at].p),
        );
        let turn = (u[0] * v[0] + u[1] * v[1]) / (length(u) * length(v));
        assert!(turn < 0.9, "a corner at the sharp point ({turn})");
        // Every point sharp: the outline is its polygon.
        let mut square = circle("s", 0.0, 0.0, 1.0, 4, 1);
        square.points = vec![[10.0, 10.0], [30.0, 10.0], [30.0, 30.0], [10.0, 30.0]];
        square.sharp = vec![0, 1, 2, 3];
        for s in square.curve() {
            let on_edge = [s.p[0] - 10.0, 30.0 - s.p[0], s.p[1] - 10.0, 30.0 - s.p[1]]
                .iter()
                .any(|d| d.abs() < 1e-9);
            assert!(on_edge, "{:?} off the square", s.p);
        }
    }

    /// A circle at level 2 on level-1 ground makes a round plateau: the walkable edge (its
    /// cells and their cuts) within about half a metre of the circle all round.
    #[test]
    fn a_circle_makes_a_round_plateau_within_half_a_metre_of_its_curve() {
        let (cx, cz, r) = (60.3, 58.7, 17.5);
        let hill = circle("hill", cx, cz, r, 9, 2);
        // The curve's distance from the middle by angle (it is round enough to measure
        // across it along the radius).
        let mut polar: Vec<(f64, f64)> = hill
            .curve()
            .iter()
            .map(|s| {
                let (dx, dz) = (s.p[0] - f64::from(cx), s.p[1] - f64::from(cz));
                (dz.atan2(dx), (dx * dx + dz * dz).sqrt())
            })
            .collect();
        polar.sort_by(|a, b| a.0.total_cmp(&b.0));
        let radius = |a: f64| {
            let k = polar.partition_point(|p| p.0 < a).min(polar.len() - 1);
            polar[k].1
        };
        let blocks = laid(vec![hill.clone()]);
        let mut cuts = 0;
        for z in 0..1200 {
            for x in 0..1200 {
                let (px, pz) = (30.0 + x as f32 * 0.05, 30.0 + z as f32 * 0.05);
                let (dx, dz) = (f64::from(px - cx), f64::from(pz - cz));
                let d = (dx * dx + dz * dz).sqrt() - radius(dz.atan2(dx));
                let level = under(&blocks, px, pz).level;
                if level == 2 {
                    assert!(d < 0.55, "plateau at {px}, {pz}: {d} m past the curve");
                } else {
                    assert!(d > -0.55, "plain at {px}, {pz}: {d} m inside the curve");
                }
            }
        }
        cuts += blocks.columns.iter().filter(|b| b.cut != Cut::None).count();
        assert!(cuts > 20, "its diagonal stretches are cut ({cuts})");
        // And the heights the blocks make: its top at level 2, the plain at 1.
        let terrain = blocks.terrain(128);
        let h = |x: u32, z: u32| {
            let i = ((z + MAP_HALO) * terrain.vertices() + x + MAP_HALO) as usize * 4;
            f32::from_le_bytes(terrain.heights.0[i..i + 4].try_into().unwrap())
        };
        assert_eq!(h(60, 58), BASE_HEIGHT + 2.0 * LEVEL_HEIGHT);
        assert_eq!(h(20, 20), BASE_HEIGHT + LEVEL_HEIGHT);
    }

    /// The topmost outline wins where they overlap; closed and void kinds close their
    /// cells; cells outside every outline keep the base.
    #[test]
    fn outlines_stack_and_close_their_cells() {
        let mut low = circle("low", 50.0, 50.0, 20.0, 8, 3);
        low.kind = OutlineKind::Closed;
        let high = circle("high", 50.0, 50.0, 8.0, 6, 0);
        let mut chasm = circle("chasm", 100.0, 100.0, 6.0, 5, 0);
        chasm.kind = OutlineKind::Void;
        let mut base = Blocks::flat(128);
        let h = MAP_HALO as i32;
        base.set(10 + h, 10 + h, Block::ground(5));
        let (columns, taken) = rasterise(
            &[low.clone(), high.clone(), chasm.clone()],
            &[],
            &base.columns,
            base.side,
        );
        let at = |x: i32, z: i32| columns[((z + h) * base.side as i32 + x + h) as usize];
        assert_eq!(at(50, 50).level, 0, "the later outline on top");
        assert_eq!(at(50, 50).kind, BlockKind::Ground);
        assert_eq!(at(50, 35).kind, BlockKind::Rock);
        assert!(at(50, 35).kind.closed());
        assert_eq!(at(100, 100).kind, BlockKind::Void);
        assert_eq!(
            at(10, 10),
            Block::ground(5),
            "the base where no outline lies"
        );
        assert!(!taken[((10 + h) * base.side as i32 + 10 + h) as usize]);
        // Swapped, the larger covers the smaller.
        let (columns, _) = rasterise(&[high, low], &[], &base.columns, base.side);
        assert_eq!(
            columns[((50 + h) * base.side as i32 + 50 + h) as usize].kind,
            BlockKind::Rock
        );
    }

    /// Settings hold from their point on round the loop; a reroll changes one stretch's
    /// seed alone, and inserting or removing points keeps each stretch's.
    #[test]
    fn settings_hold_from_their_point_on_and_a_reroll_changes_one_stretch() {
        let mut o = circle("o", 40.0, 40.0, 10.0, 6, 2);
        assert_eq!((0..6).map(|i| o.seed(i)).collect::<Vec<_>>(), vec![0; 6]);
        o.reroll(2);
        assert_eq!(
            (0..6).map(|i| o.seed(i)).collect::<Vec<_>>(),
            vec![0, 0, 1, 0, 0, 0]
        );
        o.reroll(2);
        o.reroll(3);
        assert_eq!(
            (0..6).map(|i| o.seed(i)).collect::<Vec<_>>(),
            vec![0, 0, 2, 1, 0, 0]
        );
        // A point inserted into a stretch keeps its seed on both halves.
        o.insert(2, [45.0, 49.0]);
        assert_eq!(o.seed(2), 2);
        assert_eq!(o.seed(3), 2);
        assert_eq!(o.seed(4), 1);
        o.remove(3);
        assert_eq!(
            (0..6).map(|i| o.seed(i)).collect::<Vec<_>>(),
            vec![0, 0, 2, 1, 0, 0]
        );
        // Stored and read back, unknown fields refused.
        let text = serde_json::to_string(&o).unwrap();
        assert_eq!(serde_json::from_str::<Outline>(&text).unwrap(), o);
        let bad = text.replace("\"seed\":", "\"style\":1,\"seed\":");
        assert!(serde_json::from_str::<Outline>(&bad).is_err());
    }

    /// The base layer: an outline laid over painted blocks hides them, an edit beside it
    /// goes into the base, one under it stays hidden, and moving the outline away gives
    /// back what lay under it, the edit included.
    #[test]
    fn moving_an_outline_gives_back_what_lay_under_it() {
        let h = MAP_HALO as i32;
        let mut painted = Blocks::flat(128);
        painted.set(50 + h, 50 + h, Block::ground(6));
        let mut blocks = painted.clone();
        let prior = blocks.clone();
        blocks.outlines = vec![circle("a", 50.0, 50.0, 8.0, 6, 3)];
        blocks.settle_outlines(&prior);
        let at = |b: &Blocks, x: i32, z: i32| b.at(x + h, z + h);
        assert_eq!(at(&blocks, 50, 50).level, 3, "the outline on top");
        // A raise beside it and one under it.
        let prior = blocks.clone();
        blocks.set(70 + h, 70 + h, Block::ground(4));
        blocks.set(52 + h, 50 + h, Block::ground(9));
        blocks.settle_outlines(&prior);
        assert_eq!(at(&blocks, 70, 70).level, 4);
        assert_eq!(
            at(&blocks, 52, 50).level,
            3,
            "an edit under it stays under it"
        );
        // Moved away, the outline leaves the painted block and the base as it was.
        let prior = blocks.clone();
        blocks.outlines[0]
            .points
            .iter_mut()
            .for_each(|p| p[0] += 40.0);
        blocks.settle_outlines(&prior);
        assert_eq!(at(&blocks, 50, 50), Block::ground(6));
        assert_eq!(at(&blocks, 52, 50), Block::ground(1));
        assert_eq!(at(&blocks, 90, 50).level, 3);
        // Gone, the base is the blocks again.
        let prior = blocks.clone();
        blocks.outlines.clear();
        blocks.settle_outlines(&prior);
        let mut expected = painted.columns.clone();
        expected[((70 + h) * blocks.side as i32 + 70 + h) as usize] = Block::ground(4);
        assert_eq!(blocks.columns, expected);
        assert!(blocks.base.is_none());
    }

    #[test]
    fn the_check_refuses_degenerate_outlines() {
        let good = circle("a", 50.0, 50.0, 10.0, 5, 2);
        assert!(check(std::slice::from_ref(&good), 128).is_empty());
        let mut two = good.clone();
        two.id = "b".into();
        two.points.truncate(2);
        let mut flat = good.clone();
        flat.id = "c".into();
        flat.points = vec![[1.0, 1.0], [2.0, 2.0], [3.0, 3.0]];
        let mut off = good.clone();
        off.id = "d".into();
        off.points[0] = [500.0, 10.0];
        off.level = 16;
        let problems = check(&[good.clone(), good, two, flat, off], 128);
        assert_eq!(problems.len(), 5, "{problems:?}");
    }

    /// The seed of the stretch nearest a wall: an outline's own, 0 off every curve.
    #[test]
    fn stretches_find_the_seed_of_the_nearest_curve() {
        let mut o = circle("o", 40.0, 40.0, 10.0, 4, 2);
        o.reroll(0);
        let stretches = Stretches::new(&[o]);
        // Stretch 0 runs from (50, 40) towards (40, 50).
        assert_eq!(stretches.seed_at(47.5, 47.5), 1);
        assert_eq!(stretches.seed_at(32.5, 32.5), 0);
        assert_eq!(stretches.seed_at(90.0, 90.0), 0);
        assert_eq!(Stretches::default().seed_at(47.5, 47.5), 0);
    }
}
