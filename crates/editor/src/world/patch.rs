//! The Patch tool (D169): a procedural patch of forest floor as one map object.
//!
//! A patch is an outline (a blob painted with a round brush: the union of strokes, Shift
//! cutting, its outline smoothed), a recipe (`landscape/patches/`), a seed and a density
//! (`canopy_content::map::Patch`, in the map's `patches.json`). What it makes is ordinary
//! content: scenery in `scenery.json` and ground details (D133) in `details.json`, each
//! tagged with the patch's id, so the game needs nothing of its own for it.
//!
//! **The gradient.** Every piece knows how far it stands in from the patch's edge, in
//! metres, jittered by gentle noise so the recipe's bands wander instead of making
//! rings: the edge band is light and small, further in the bands fill up and grow, and
//! the core holds the big pieces; a small patch never reaches its core. Bigger bands
//! are laid first, so the small pieces fill round them. Pieces obey the Scatter brush's
//! rules (D164, [`super::scatter::Ground`]): one kind of ground and level under each
//! footprint, never across the play/frame edge, out of starts, buildings and other
//! scenery's blockers, apart by their footprints.
//!
//! **Its ground** is the recipe's ground bands: soft stains and moss from the map's
//! biome's detail sets, thinning and shrinking towards the edge. They are details tagged
//! with the patch, so they go with it whatever was painted since.
//!
//! **One object.** Changing the outline, recipe, density or seed makes the patch again
//! in place, deterministically: chances come from the seed and each candidate's place on
//! a world grid, so the same inputs make the same pieces, and painting more onto an
//! outline leaves the pieces far from the change where they were. Deleting it takes
//! everything it made, in one undo step. A piece moved or turned by hand (Select,
//! Alt-click picks one piece) leaves its patch and stays as plain scenery.

use super::geom::Chance;
use super::scatter::{Ground, field, rounded};
use super::strip::{note, section, segment};
use crate::document::Command;
use crate::map::Session;
use crate::map::tools::Picked;
use crate::map::view::Docs;
use crate::tabs::Edit;
use canopy_content::Content;
use canopy_content::map::MAP_HALO;
use canopy_content::map::paint::PAINT_PER_CELL;
use canopy_content::map::{Detail, MAX_DETAILS, Patch, UtcMap};
use canopy_content::patch::{PatchRecipe, Window};
use canopy_render::environment::{BiomeConfig, DetailSet};
use egui::{Color32, Pos2, Stroke as Line, Ui};
use glam::Vec3;
use serde_json::{Value, json};
use std::f32::consts::{PI, TAU};

/// The widest brush, metres.
pub const WIDEST: f32 = 48.0;
/// The finest the outline is traced at, metres.
const RESOLUTION: f32 = 0.5;
/// The most samples one trace takes; a larger patch is traced coarser.
const MOST_SAMPLES: f32 = 2_000_000.0;
/// How far the outline is smoothed, in samples (a box blur run twice).
const SMOOTH: usize = 2;
/// How far a simplified outline may stray from the traced one, metres.
const SIMPLIFY: f32 = 0.2;
/// Rings smaller than this go, square metres.
const SMALLEST: f32 = 6.0;
/// How large wandering features are, metres.
const WANDER_SCALE: f32 = 13.0;
/// A live preview of the pieces is drawn while a patch takes less than this to make.
const LIVE: f32 = 60.0;
/// The share of a piece's footprint other bands' pieces keep their middles out of.
const CORE: f32 = 0.35;

/// An outline: rings of world points (x, z), filled even-odd.
pub type Rings = Vec<Vec<[f32; 2]>>;

/// `v` to the centimetre, as the files keep it.
fn centimetres(v: f32) -> f64 {
    (f64::from(v) * 100.0).round() / 100.0
}

/// The rings of a patch.
pub fn rings_of(patch: &Patch) -> Rings {
    patch
        .outline
        .iter()
        .map(|ring| ring.iter().map(|p| [p[0] as f32, p[1] as f32]).collect())
        .collect()
}

/// The outline as stored: points to the centimetre.
pub fn outline_of(rings: &Rings) -> Vec<Vec<[f64; 2]>> {
    rings
        .iter()
        .map(|ring| {
            ring.iter()
                .map(|p| [centimetres(p[0]), centimetres(p[1])])
                .collect()
        })
        .collect()
}

/// Its box: min x, min z, max x, max z.
pub fn bounds(rings: &Rings) -> Option<[f32; 4]> {
    let mut points = rings.iter().flatten();
    let first = points.next()?;
    Some(
        points.fold([first[0], first[1], first[0], first[1]], |b, p| {
            [
                b[0].min(p[0]),
                b[1].min(p[1]),
                b[2].max(p[0]),
                b[3].max(p[1]),
            ]
        }),
    )
}

/// Whether (`x`, `z`) is inside (even-odd).
pub fn inside(rings: &Rings, x: f32, z: f32) -> bool {
    let mut odd = false;
    for ring in rings {
        let n = ring.len();
        for i in 0..n {
            let (a, b) = (ring[i], ring[(i + 1) % n]);
            if (a[1] > z) != (b[1] > z) {
                let t = (z - a[1]) / (b[1] - a[1]);
                if x < a[0] + (b[0] - a[0]) * t {
                    odd = !odd;
                }
            }
        }
    }
    odd
}

/// How far (`x`, `z`) is from the outline's nearest edge.
pub fn edge_distance(rings: &Rings, x: f32, z: f32) -> f32 {
    let mut best = f32::INFINITY;
    for ring in rings {
        let n = ring.len();
        for i in 0..n {
            best = best.min(to_segment(ring[i], ring[(i + 1) % n], x, z));
        }
    }
    best
}

fn to_segment(a: [f32; 2], b: [f32; 2], x: f32, z: f32) -> f32 {
    let (dx, dz) = (b[0] - a[0], b[1] - a[1]);
    let length = dx * dx + dz * dz;
    let t = if length > 1e-9 {
        (((x - a[0]) * dx + (z - a[1]) * dz) / length).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (x - a[0] - dx * t).hypot(z - a[1] - dz * t)
}

/// How much ground it covers, square metres (its rings' areas, holes taken away).
pub fn area(rings: &Rings) -> f32 {
    // A ring inside an odd number of others is a hole.
    rings
        .iter()
        .enumerate()
        .map(|(k, ring)| {
            let Some(p) = ring.first() else {
                return 0.0;
            };
            let depth = rings
                .iter()
                .enumerate()
                .filter(|(o, other)| *o != k && inside(&vec![(*other).clone()], p[0], p[1]))
                .count();
            let a = shoelace(ring).abs();
            if depth % 2 == 0 { a } else { -a }
        })
        .sum::<f32>()
        .max(0.0)
}

fn shoelace(ring: &[[f32; 2]]) -> f32 {
    let n = ring.len();
    (0..n)
        .map(|i| {
            let (a, b) = (ring[i], ring[(i + 1) % n]);
            a[0] * b[1] - b[0] * a[1]
        })
        .sum::<f32>()
        * 0.5
}

/// The rings moved by (`dx`, `dz`).
pub fn moved(rings: &Rings, dx: f32, dz: f32) -> Rings {
    rings
        .iter()
        .map(|r| r.iter().map(|p| [p[0] + dx, p[1] + dz]).collect())
        .collect()
}

/// The point deepest inside, where the patch's handle stands.
pub fn pole(rings: &Rings) -> Option<[f32; 2]> {
    let b = bounds(rings)?;
    let mut best: Option<(f32, [f32; 2])> = None;
    let n = 24;
    for j in 0..n {
        for i in 0..n {
            let x = b[0] + (b[2] - b[0]) * (i as f32 + 0.5) / n as f32;
            let z = b[1] + (b[3] - b[1]) * (j as f32 + 0.5) / n as f32;
            if inside(rings, x, z) {
                let d = edge_distance(rings, x, z);
                if best.is_none_or(|(e, _)| d > e) {
                    best = Some((d, [x, z]));
                }
            }
        }
    }
    best.map(|(_, p)| p)
        .or_else(|| rings.first()?.first().copied())
}

/// The outline after a brush of `radius` metres went along `path` (world x, z): added
/// to it, or with `cut` taken out of it; the rings the stroke reaches traced again with a
/// smoothed edge, the others kept exactly as they were.
pub fn brushed(rings: &Rings, path: &[[f32; 2]], radius: f32, cut: bool) -> Rings {
    let _span = tracing::info_span!("patch_brush", points = path.len()).entered();
    let radius = radius.max(0.25);
    // The rings the stroke's box reaches, and every ring their boxes meet (a hole goes
    // with the ring round it).
    let reach = (SMOOTH * 2 + 2) as f32 * RESOLUTION;
    let grow = |b: [f32; 4], by: f32| [b[0] - by, b[1] - by, b[2] + by, b[3] + by];
    let meet =
        |a: [f32; 4], b: [f32; 4]| a[0] <= b[2] && b[0] <= a[2] && a[1] <= b[3] && b[1] <= a[3];
    let stroke_box = path
        .iter()
        .fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |b, p| {
            [
                b[0].min(p[0]),
                b[1].min(p[1]),
                b[2].max(p[0]),
                b[3].max(p[1]),
            ]
        });
    let boxes: Vec<[f32; 4]> = rings
        .iter()
        .map(|r| bounds(&vec![r.clone()]).map_or([0.0; 4], |b| grow(b, reach)))
        .collect();
    let mut touched: Vec<bool> = boxes
        .iter()
        .map(|b| meet(*b, grow(stroke_box, radius + reach)))
        .collect();
    loop {
        let before = touched.clone();
        for i in 0..rings.len() {
            if !touched[i] && (0..rings.len()).any(|j| before[j] && meet(boxes[i], boxes[j])) {
                touched[i] = true;
            }
        }
        if touched == before {
            break;
        }
    }
    let kept: Rings = rings
        .iter()
        .zip(&touched)
        .filter(|(_, t)| !**t)
        .map(|(r, _)| r.clone())
        .collect();
    let rings: Rings = rings
        .iter()
        .zip(&touched)
        .filter(|(_, t)| **t)
        .map(|(r, _)| r.clone())
        .collect();
    let mut traced = retrace(&rings, path, radius, cut);
    traced.extend(kept);
    traced
}

/// `rings` with the stroke added or cut, traced again.
fn retrace(rings: &Rings, path: &[[f32; 2]], radius: f32, cut: bool) -> Rings {
    let mut b = bounds(rings).unwrap_or([f32::MAX, f32::MAX, f32::MIN, f32::MIN]);
    if !cut {
        for p in path {
            b = [
                b[0].min(p[0] - radius),
                b[1].min(p[1] - radius),
                b[2].max(p[0] + radius),
                b[3].max(p[1] + radius),
            ];
        }
    }
    if b[0] > b[2] {
        return Vec::new();
    }
    let (w, h) = (b[2] - b[0], b[3] - b[1]);
    let res = RESOLUTION.max((w * h / MOST_SAMPLES).sqrt());
    let margin = (SMOOTH * 2 + 3) as f32 * res;
    let (x0, z0) = (b[0] - margin, b[1] - margin);
    let nx = ((w + 2.0 * margin) / res).ceil() as usize + 1;
    let nz = ((h + 2.0 * margin) / res).ceil() as usize + 1;
    let mut field = fill(rings, x0, z0, res, nx, nz);
    // The brush: every sample within its radius of the path.
    let value = if cut { 0.0 } else { 1.0 };
    let segments: Vec<([f32; 2], [f32; 2])> = match path {
        [] => Vec::new(),
        [only] => vec![(*only, *only)],
        _ => path.windows(2).map(|w| (w[0], w[1])).collect(),
    };
    for (a, c) in segments {
        let lo = |v: f32, o: f32| (((v - radius - o) / res).floor().max(0.0)) as usize;
        let (i0, i1) = (
            lo(a[0].min(c[0]), x0),
            lo(a[0].max(c[0]) + 2.0 * radius, x0),
        );
        let (j0, j1) = (
            lo(a[1].min(c[1]), z0),
            lo(a[1].max(c[1]) + 2.0 * radius, z0),
        );
        for j in j0..=j1.min(nz - 1) {
            for i in i0..=i1.min(nx - 1) {
                let (x, z) = (x0 + i as f32 * res, z0 + j as f32 * res);
                if to_segment(a, c, x, z) <= radius {
                    field[j * nx + i] = value;
                }
            }
        }
    }
    blur(&mut field, nx, nz, SMOOTH);
    blur(&mut field, nx, nz, SMOOTH);
    trace(&field, nx, nz, x0, z0, res)
        .into_iter()
        .map(|ring| simplify(&ring, SIMPLIFY))
        .filter(|ring| ring.len() >= 3 && shoelace(ring).abs() >= SMALLEST)
        .collect()
}

/// The outline sampled on a grid: 1 inside, 0 outside (scanlines, even-odd).
fn fill(rings: &Rings, x0: f32, z0: f32, res: f32, nx: usize, nz: usize) -> Vec<f32> {
    let mut field = vec![0.0f32; nx * nz];
    let mut crossings = Vec::new();
    for j in 0..nz {
        let z = z0 + j as f32 * res;
        crossings.clear();
        for ring in rings {
            let n = ring.len();
            for i in 0..n {
                let (a, b) = (ring[i], ring[(i + 1) % n]);
                if (a[1] > z) != (b[1] > z) {
                    crossings.push(a[0] + (b[0] - a[0]) * (z - a[1]) / (b[1] - a[1]));
                }
            }
        }
        crossings.sort_by(f32::total_cmp);
        for pair in crossings.chunks_exact(2) {
            let i0 = ((pair[0] - x0) / res).ceil().max(0.0) as usize;
            let i1 = ((pair[1] - x0) / res).floor();
            if i1 < 0.0 {
                continue;
            }
            for i in i0..=(i1 as usize).min(nx - 1) {
                field[j * nx + i] = 1.0;
            }
        }
    }
    field
}

/// A box blur of radius `r` samples, along x then z.
fn blur(field: &mut [f32], nx: usize, nz: usize, r: usize) {
    let mut row = vec![0.0f32; nx.max(nz)];
    let width = (2 * r + 1) as f32;
    for j in 0..nz {
        for (i, out) in row.iter_mut().enumerate().take(nx) {
            let (a, b) = (i.saturating_sub(r), (i + r).min(nx - 1));
            *out = field[j * nx + a..=j * nx + b].iter().sum::<f32>() / width;
        }
        field[j * nx..(j + 1) * nx].copy_from_slice(&row[..nx]);
    }
    for i in 0..nx {
        for (j, out) in row.iter_mut().enumerate().take(nz) {
            let (a, b) = (j.saturating_sub(r), (j + r).min(nz - 1));
            *out = (a..=b).map(|k| field[k * nx + i]).sum::<f32>() / width;
        }
        for (j, value) in row.iter().enumerate().take(nz) {
            field[j * nx + i] = *value;
        }
    }
}

/// The rings where `field` crosses one half (marching squares), each closed.
fn trace(field: &[f32], nx: usize, nz: usize, x0: f32, z0: f32, res: f32) -> Rings {
    const T: f32 = 0.5;
    let at = |i: usize, j: usize| field[j * nx + i];
    // Edge ids: a horizontal edge from sample (i, j) to (i + 1, j) is 2(j·nx + i), a
    // vertical one to (i, j + 1) is 2(j·nx + i) + 1.
    let horizontal = |i: usize, j: usize| 2 * (j * nx + i);
    let vertical = |i: usize, j: usize| 2 * (j * nx + i) + 1;
    let point = |edge: usize| -> [f32; 2] {
        let cell = edge / 2;
        let (i, j) = (cell % nx, cell / nx);
        let (a, b, di, dj) = if edge.is_multiple_of(2) {
            (at(i, j), at(i + 1, j), 1.0, 0.0)
        } else {
            (at(i, j), at(i, j + 1), 0.0, 1.0)
        };
        let t = if (b - a).abs() > 1e-6 {
            ((T - a) / (b - a)).clamp(0.0, 1.0)
        } else {
            0.5
        };
        [
            x0 + (i as f32 + di * t) * res,
            z0 + (j as f32 + dj * t) * res,
        ]
    };
    let mut segments: Vec<[usize; 2]> = Vec::new();
    for j in 0..nz - 1 {
        for i in 0..nx - 1 {
            let (a, b, c, d) = (at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1));
            let case = usize::from(a > T)
                | usize::from(b > T) << 1
                | usize::from(c > T) << 2
                | usize::from(d > T) << 3;
            let (top, right, bottom, left) = (
                horizontal(i, j),
                vertical(i + 1, j),
                horizontal(i, j + 1),
                vertical(i, j),
            );
            let centre = (a + b + c + d) * 0.25 > T;
            let pairs: &[[usize; 2]] = match case {
                1 | 14 => &[[left, top]],
                2 | 13 => &[[top, right]],
                3 | 12 => &[[left, right]],
                4 | 11 => &[[right, bottom]],
                6 | 9 => &[[top, bottom]],
                7 | 8 => &[[left, bottom]],
                5 if centre => &[[top, right], [bottom, left]],
                5 => &[[left, top], [right, bottom]],
                10 if centre => &[[left, top], [right, bottom]],
                10 => &[[top, right], [bottom, left]],
                _ => &[],
            };
            segments.extend_from_slice(pairs);
        }
    }
    // Every crossing is shared by the two segments either side of it.
    let mut by_edge: std::collections::HashMap<usize, [usize; 2]> = Default::default();
    for (k, s) in segments.iter().enumerate() {
        for e in s {
            by_edge
                .entry(*e)
                .and_modify(|v| v[1] = k)
                .or_insert([k, usize::MAX]);
        }
    }
    let mut used = vec![false; segments.len()];
    let mut out = Vec::new();
    for start in 0..segments.len() {
        if used[start] {
            continue;
        }
        let mut ring = Vec::new();
        let mut k = start;
        let mut from = segments[k][0];
        loop {
            used[k] = true;
            ring.push(point(from));
            let to = if segments[k][0] == from {
                segments[k][1]
            } else {
                segments[k][0]
            };
            let [p, q] = by_edge[&to];
            let next = if p == k { q } else { p };
            from = to;
            if next == usize::MAX || used[next] {
                break;
            }
            k = next;
        }
        if ring.len() >= 3 {
            out.push(ring);
        }
    }
    out
}

/// A closed ring with the points that stray less than `tolerance` from it taken away
/// (Ramer–Douglas–Peucker, from its two farthest-apart points).
fn simplify(ring: &[[f32; 2]], tolerance: f32) -> Vec<[f32; 2]> {
    if ring.len() < 8 {
        return ring.to_vec();
    }
    let far = (1..ring.len())
        .max_by(|&a, &b| {
            let d = |k: usize| (ring[k][0] - ring[0][0]).hypot(ring[k][1] - ring[0][1]);
            d(a).total_cmp(&d(b))
        })
        .unwrap_or(ring.len() / 2);
    let mut keep = vec![false; ring.len() + 1];
    keep[0] = true;
    keep[far] = true;
    keep[ring.len()] = true;
    let at = |k: usize| ring[k % ring.len()];
    let mut stack = vec![(0, far), (far, ring.len())];
    while let Some((a, b)) = stack.pop() {
        let mut best = (0.0, 0);
        for k in a + 1..b {
            let p = at(k);
            let d = to_segment(at(a), at(b), p[0], p[1]);
            if d > best.0 {
                best = (d, k);
            }
        }
        if best.0 > tolerance {
            keep[best.1] = true;
            stack.push((a, best.1));
            stack.push((best.1, b));
        }
    }
    (0..ring.len())
        .filter(|k| keep[*k])
        .map(|k| ring[k])
        .collect()
}

// ---------------------------------------------------------------------------------------
// What a patch makes.

/// A piece a patch lays: its scenery, middle, turn (radians) and scale.
#[derive(Debug, Clone, PartialEq)]
pub struct Piece {
    pub scenery: String,
    pub x: f32,
    pub z: f32,
    pub yaw: f32,
    pub scale: f32,
    /// Its footprint, metres.
    pub radius: f32,
}

/// What a patch makes.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Made {
    pub pieces: Vec<Piece>,
    pub details: Vec<Detail>,
    /// The paint samples its soil paints (world x, z times [`PAINT_PER_CELL`]) and how
    /// much (0–255).
    pub soil: Vec<([i32; 2], u8)>,
    /// What it could not make, said once each.
    pub notes: Vec<String>,
}

/// Metres past a soil's depth over which it comes in whole.
const SOIL_RAMP: f32 = 1.5;

/// A hash of the integers, as a share 0–1.
fn hash(a: i64, b: i64, c: u64) -> f32 {
    let mut h = (a as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ (b as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F)
        ^ c.wrapping_mul(0x1656_67B1_9E37_79F9);
    h ^= h >> 33;
    h = h.wrapping_mul(0xFF51_AFD7_ED55_8CCD);
    h ^= h >> 33;
    (h >> 40) as f32 / (1u64 << 24) as f32
}

/// Smooth value noise, 0–1, features about one unit across.
fn noise(x: f32, z: f32, seed: u64) -> f32 {
    let (fx, fz) = (x.floor(), z.floor());
    let (tx, tz) = (x - fx, z - fz);
    let (ix, iz) = (fx as i64, fz as i64);
    let s = |t: f32| t * t * (3.0 - 2.0 * t);
    let (sx, sz) = (s(tx), s(tz));
    let a = hash(ix, iz, seed) + (hash(ix + 1, iz, seed) - hash(ix, iz, seed)) * sx;
    let b = hash(ix, iz + 1, seed) + (hash(ix + 1, iz + 1, seed) - hash(ix, iz + 1, seed)) * sx;
    a + (b - a) * sz
}

fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// A band's own seed among a patch's.
fn band_seed(seed: u64, k: u64) -> u64 {
    seed ^ (k + 1).wrapping_mul(0xA24B_AED4_963E_E407)
}

/// A world grid cell's stream.
fn cell_stream(i: i64, j: i64) -> u64 {
    (i as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (j as u64).wrapping_mul(0xD6E8_FEB8_6659_FD93)
}

/// How far in from the edge a point is, and that depth wandered by noise.
struct Depth<'a> {
    rings: &'a Rings,
    wander: f32,
    fade: f32,
    seed: u64,
}

impl Depth<'_> {
    /// (true depth, wandered depth, the edge's thinning) at (`x`, `z`); none outside.
    fn at(&self, x: f32, z: f32) -> Option<(f32, f32, f32)> {
        if !inside(self.rings, x, z) {
            return None;
        }
        let d = edge_distance(self.rings, x, z);
        let n = noise(x / WANDER_SCALE, z / WANDER_SCALE, self.seed) * 2.0 - 1.0;
        let fade = if self.fade > 0.0 {
            smoothstep(0.0, self.fade, d)
        } else {
            1.0
        };
        Some((d, (d + n * self.wander).max(0.0), fade))
    }
}

/// A kind of piece a band lays, with its footprint at scale 1.
struct Kind {
    scenery: String,
    weight: f32,
    radius: f32,
}

/// What `patch` makes of `recipe` on `ground`: its pieces, band by band in the recipe's order, and its
/// ground details from the biome's `sets`. The same inputs make the same.
pub fn make(
    ground: &Ground,
    content: &Content,
    sets: &[DetailSet],
    recipe: &PatchRecipe,
    patch: &Patch,
) -> Made {
    lay(ground, sets, recipe, patch, |band| {
        let Some((pieces, scale)) = band.resolved(&content.scatter) else {
            return Err(format!(
                "no scatter set {}",
                band.set.as_deref().unwrap_or("")
            ));
        };
        let kinds = pieces
            .iter()
            .filter_map(|p| {
                let s = content
                    .scenery
                    .iter()
                    .find(|s| s.id.as_str() == p.scenery)?;
                Some(Kind {
                    scenery: p.scenery.clone(),
                    weight: p.weight() as f32,
                    radius: p
                        .radius
                        .unwrap_or_else(|| canopy_content::scatter::reach(s))
                        as f32,
                })
            })
            .collect();
        Ok((kinds, [scale[0] as f32, scale[1] as f32]))
    })
}

/// [`make`] with each band's pieces and scale from `resolve`.
fn lay(
    ground: &Ground,
    sets: &[DetailSet],
    recipe: &PatchRecipe,
    patch: &Patch,
    resolve: impl Fn(&canopy_content::patch::Band) -> Result<(Vec<Kind>, [f32; 2]), String>,
) -> Made {
    let _span = tracing::info_span!("patch_make", patch = patch.id.as_str()).entered();
    let mut made = Made::default();
    let rings = rings_of(patch);
    let Some(b) = bounds(&rings) else {
        return made;
    };
    let depth = Depth {
        rings: &rings,
        wander: recipe.wander() as f32,
        fade: recipe.fade() as f32,
        seed: patch.seed ^ 0x57A4_D3E1,
    };
    let density = patch.density.clamp(0.1, 3.0) as f32;
    // Each band's pieces with their footprints; what is missing is said once.
    let mut bands = Vec::new();
    for (k, band) in recipe.bands.iter().enumerate() {
        let (kinds, scale) = match resolve(band) {
            Ok(resolved) => resolved,
            Err(why) => {
                made.notes.push(why);
                continue;
            }
        };
        if kinds.is_empty() {
            continue;
        }
        let widest = kinds.iter().map(|k| k.radius).fold(0.0, f32::max) * scale[1];
        bands.push((k, band, kinds, scale, widest));
    }
    // In the recipe's order (the big first, so the small fill in round them). A band's
    // pieces keep apart by their footprints; across bands, as over the scenery already
    // there, a piece keeps its middle off the others' cores (a third of their
    // footprints), so the small gather round the big and lie under their edges, as on a
    // forest floor.
    let widest = ground
        .footprints()
        .iter()
        .map(|f| f.3)
        .chain(bands.iter().map(|b| b.4))
        .fold(4.0, f32::max);
    let mut cores = field(widest * CORE);
    for (_, x, z, r) in ground.footprints() {
        cores.add(*x, *z, *r * CORE, 0);
    }
    for (k, band, kinds, scale, band_widest) in &bands {
        let mut own = field(*band_widest);
        let total: f32 = kinds.iter().map(|k| k.weight).sum();
        let middle = (scale[0] + scale[1]) * 0.5;
        let mean = kinds
            .iter()
            .map(|k| k.weight * PI * (k.radius * middle).powi(2))
            .sum::<f32>()
            / total;
        let cover = (band.cover as f32 * density).max(1e-3);
        let spacing = (mean / cover).sqrt().max(0.2);
        let seed = band_seed(patch.seed, *k as u64);
        let clump = band.clump.unwrap_or(0.0) as f32;
        let grow = band.grow.unwrap_or(0.0) as f32;
        let groups = band.groups.map(|g| g as f32);
        let reach = band.to.map_or(40.0, |to| (to - band.from) as f32).max(1.0);
        let (i0, i1) = (
            (b[0] / spacing).floor() as i64,
            (b[2] / spacing).ceil() as i64,
        );
        let (j0, j1) = (
            (b[1] / spacing).floor() as i64,
            (b[3] / spacing).ceil() as i64,
        );
        for j in j0..=j1 {
            for i in i0..=i1 {
                let mut chance = Chance::new(seed, cell_stream(i, j));
                // Every candidate takes its chances whether it stays or not.
                let (jx, jz, keep, which, size, turn) = (
                    chance.unit(),
                    chance.unit(),
                    chance.unit(),
                    chance.unit(),
                    chance.unit(),
                    chance.unit(),
                );
                let (px, pz) = ((i as f32 + jx) * spacing, (j as f32 + jz) * spacing);
                let Some((_, wandered, fade)) = depth.at(px, pz) else {
                    continue;
                };
                let mut whole = band.weight(f64::from(wandered)) as f32 * fade;
                if clump > 0.0 {
                    let gather = smoothstep(0.3, 0.7, noise(px * 0.06, pz * 0.06, seed ^ 71));
                    whole *= 1.0 - clump + clump * gather;
                }
                if keep >= whole {
                    continue;
                }
                // Neighbours within a group share its piece.
                let pick = match groups {
                    Some(g) => {
                        let jitter =
                            |s: u64| (noise(px / g * 1.7, pz / g * 1.7, seed ^ s) - 0.5) * 0.8;
                        hash(
                            (px / g + jitter(83)).floor() as i64,
                            (pz / g + jitter(89)).floor() as i64,
                            seed,
                        )
                    }
                    None => which,
                };
                let mut left = pick * total;
                let kind = kinds
                    .iter()
                    .find(|k| {
                        left -= k.weight;
                        left < 0.0
                    })
                    .unwrap_or(&kinds[kinds.len() - 1]);
                let random = scale[0] + (scale[1] - scale[0]) * size;
                let scale = if grow > 0.0 {
                    let t = ((wandered - band.from as f32) / reach).clamp(0.0, 1.0);
                    let deep = (scale[0] + (scale[1] - scale[0]) * t) * (0.88 + 0.24 * size);
                    random + (deep - random) * grow
                } else {
                    random
                };
                let r = kind.radius * scale;
                if !own.free(px, pz, r, 0)
                    || !cores.free(px, pz, 0.0, 0)
                    || !ground.takes(px, pz, r)
                {
                    continue;
                }
                own.add(px, pz, r, 0);
                cores.add(px, pz, r * CORE, 0);
                made.pieces.push(Piece {
                    scenery: kind.scenery.clone(),
                    x: rounded(px),
                    z: rounded(pz),
                    yaw: rounded(turn * TAU - PI),
                    scale: rounded(scale),
                    radius: r,
                });
            }
        }
    }
    // Its soil (D188): the paint samples deep enough in, on open or forest-floor ground,
    // coming in over a metre and a half past its depth.
    if let Some(soil) = &recipe.soil {
        let from = soil.from as f32;
        let per = PAINT_PER_CELL as i32;
        let step = 1.0 / per as f32;
        for j in (b[1].floor() as i32) * per..=(b[3].ceil() as i32) * per {
            for i in (b[0].floor() as i32) * per..=(b[2].ceil() as i32) * per {
                let (x, z) = (i as f32 * step, j as f32 * step);
                let Some((_, w, _)) = depth.at(x, z) else {
                    continue;
                };
                let weight = smoothstep(from, from + SOIL_RAMP, w);
                if weight > 0.0 && ground.lies_flat(x, z, 0.0) {
                    made.soil.push(([i, j], (weight * 255.0).round() as u8));
                }
            }
        }
    }
    // Its ground: soft details, smaller and fewer towards the edge.
    for (k, band) in recipe.ground.iter().enumerate() {
        let Some(set) = sets.iter().find(|s| s.id == band.set) else {
            made.notes
                .push(format!("the biome has no detail set {}", band.set));
            continue;
        };
        let pieces: Vec<&canopy_render::environment::DetailPiece> = set
            .pieces
            .iter()
            .filter(|p| p.group == band.group)
            .collect();
        if pieces.is_empty() {
            made.notes
                .push(format!("{} has no group {}", set.id, band.group));
            continue;
        }
        let [s0, s1] = band.size.unwrap_or([0.0, 1.0]).map(|v| v as f32);
        let mean = pieces
            .iter()
            .map(|p| p.size[0] + (p.size[1] - p.size[0]) * (s0 + s1) * 0.5)
            .sum::<f32>()
            / pieces.len() as f32;
        let cover = (band.cover as f32 * density).max(1e-3);
        let spacing = ((PI * (mean * 0.5).powi(2)) / cover).sqrt().max(0.2);
        let seed = band_seed(patch.seed, 1000 + k as u64);
        let (i0, i1) = (
            (b[0] / spacing).floor() as i64,
            (b[2] / spacing).ceil() as i64,
        );
        let (j0, j1) = (
            (b[1] / spacing).floor() as i64,
            (b[3] / spacing).ceil() as i64,
        );
        for j in j0..=j1 {
            for i in i0..=i1 {
                let mut chance = Chance::new(seed, cell_stream(i, j));
                let (jx, jz, keep, which, size, turn) = (
                    chance.unit(),
                    chance.unit(),
                    chance.unit(),
                    chance.unit(),
                    chance.unit(),
                    chance.unit(),
                );
                let (px, pz) = ((i as f32 + jx) * spacing, (j as f32 + jz) * spacing);
                let Some((d, wandered, fade)) = depth.at(px, pz) else {
                    continue;
                };
                let whole = band.weight(f64::from(wandered)) as f32 * fade;
                if keep >= whole {
                    continue;
                }
                let piece = pieces[((which * pieces.len() as f32) as usize).min(pieces.len() - 1)];
                let share = s0 + (s1 - s0) * size;
                let full = piece.size[0] + (piece.size[1] - piece.size[0]) * share;
                // Smaller where it thins, and never reaching far past the edge.
                let width = (full * (0.55 + 0.45 * whole)).min(2.0 * (d + 2.0));
                if width < 0.2 || !ground.lies_flat(px, pz, width * 0.25) {
                    continue;
                }
                if made.details.len() >= MAX_DETAILS {
                    break;
                }
                made.details.push(Detail {
                    set: set.id.clone(),
                    piece: piece.name.clone(),
                    x: centimetres(px),
                    z: centimetres(pz),
                    yaw: centimetres(turn * TAU - PI),
                    size: centimetres(width),
                    patch: Some(patch.id.clone()),
                });
            }
        }
    }
    made
}

// ---------------------------------------------------------------------------------------
// Steps.

/// What a step did, for the panel and MCP.
#[derive(Debug, Clone, Default)]
pub struct Report {
    pub pieces: usize,
    pub details: usize,
    /// How long making took, milliseconds.
    pub ms: f32,
    pub notes: Vec<String>,
}

impl Report {
    pub fn said(&self) -> String {
        let mut out = format!(
            "{} pieces, {} ground details, {:.0} ms.",
            self.pieces, self.details, self.ms
        );
        for n in &self.notes {
            out.push_str(&format!(" Without: {n}."));
        }
        out
    }
}

/// A new patch's id on `map`: the next free `patch-<n>`.
pub fn next_id(map: &UtcMap) -> String {
    let n = map
        .authoring
        .patches
        .iter()
        .filter_map(|p| p.id.strip_prefix("patch-")?.parse::<u64>().ok())
        .max()
        .map_or(1, |n| n + 1);
    format!("patch-{n}")
}

/// The step that makes the map's patches `after`: the patches in `remade` made again
/// (or for the first time), the ones gone from it taken away with everything they made,
/// their soil included. `biome` is the map's biome (its detail sets and soils).
pub fn step(
    session: &Session,
    content: &Content,
    docs: &Docs,
    biome: Option<&BiomeConfig>,
    mut after: Vec<Patch>,
    remade: &[String],
    label: &str,
) -> Result<(Edit, Report), String> {
    let map = session.map.as_ref().ok_or("The map does not load")?;
    let sets: &[DetailSet] = biome.map_or(&[], |b| &b.details);
    let soils: Vec<&str> = biome.map_or_else(Vec::new, |b| {
        b.terrain
            .ordered()
            .iter()
            .map(|l| l.albedo.as_str())
            .collect()
    });
    let gone: Vec<&str> = map
        .authoring
        .patches
        .iter()
        .filter(|p| !after.iter().any(|a| a.id == p.id))
        .map(|p| p.id.as_str())
        .collect();
    let touched = |patch: Option<&str>| {
        patch.is_some_and(|p| gone.contains(&p) || remade.iter().any(|r| r == p))
    };
    let ground = Ground::of_where(map, content, |o| !touched(o.patch.as_deref()))?;
    let mut objects: Vec<Value> = docs.scenery["objects"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|o| !touched(o["patch"].as_str()))
        .cloned()
        .collect();
    let mut details: Vec<Detail> = map
        .authoring
        .details
        .iter()
        .filter(|d| !touched(d.patch.as_deref()))
        .cloned()
        .collect();
    let mut report = Report::default();
    let started = std::time::Instant::now();
    // The soil's layer for a recipe on this biome (none: it paints none).
    let layer = |recipe: &str| -> Option<u8> {
        let texture = &content.patches.get(recipe)?.soil.as_ref()?.texture;
        soils
            .iter()
            .position(|t| t == texture)
            .filter(|&i| i > 0)
            .and_then(|i| u8::try_from(i).ok())
    };
    let terrain = &map.authoring.terrain;
    let painted = terrain
        .weights
        .as_ref()
        .and_then(|g| canopy_content::map::paint::Paint::decode(g, terrain.size).ok())
        .unwrap_or_else(|| canopy_content::map::paint::Paint::empty(terrain.size, 0));
    let side = painted.side;
    let mut paint = Soils {
        side,
        layers: painted.layers,
        owned: map
            .authoring
            .patches
            .iter()
            .map(|p| (p.id.clone(), (layer(&p.recipe), unruns(&p.painted, side))))
            .collect(),
    };
    let unpainted = paint.layers.clone();
    for p in map.authoring.patches.iter().rev() {
        if touched(Some(&p.id)) {
            paint.take(&p.id);
        }
    }
    for patch in after.iter_mut().filter(|p| remade.contains(&p.id)) {
        let recipe = content
            .patches
            .get(&patch.recipe)
            .ok_or_else(|| format!("No patch recipe {}", patch.recipe))?;
        let made = make(&ground, content, sets, recipe, patch);
        match (layer(&patch.recipe), &recipe.soil) {
            (Some(value), _) => paint.lay(&patch.id, value, &made.soil),
            (None, Some(soil)) => report
                .notes
                .push(format!("the biome has no soil {}", soil.texture)),
            (None, None) => {}
        }
        report.pieces += made.pieces.len();
        report.details += made.details.len();
        for n in made.notes {
            if !report.notes.contains(&n) {
                report.notes.push(n);
            }
        }
        for (n, piece) in made.pieces.iter().enumerate() {
            let mut object = json!({
                "id": format!("{}.{}", patch.id, n + 1),
                "asset": piece.scenery,
                "x": centimetres(piece.x),
                "z": centimetres(piece.z),
                "yaw": centimetres(piece.yaw),
            });
            if piece.scale != 1.0 {
                object["scale"] = json!(centimetres(piece.scale));
            }
            object["patch"] = json!(patch.id);
            objects.push(object);
        }
        details.extend(made.details);
    }
    report.ms = started.elapsed().as_secs_f32() * 1000.0;
    // Every patch's paint as it now is (one taken away hands its cells' old values to a
    // patch that painted over it).
    for patch in &mut after {
        patch.painted = paint
            .owned
            .get(&patch.id)
            .map_or_else(Vec::new, |(_, cells)| runs(cells, side));
    }
    if details.len() > MAX_DETAILS {
        return Err(format!("A map holds at most {MAX_DETAILS} details"));
    }
    let mut commands = vec![Command::Set {
        document: session.path("scenery.json"),
        pointer: "/objects".into(),
        value: Value::Array(objects),
        at: None,
    }];
    let details_file = session.path(canopy_content::map::package::DETAILS_FILE);
    let details_value = serde_json::to_value(&details).map_err(|e| e.to_string())?;
    if details != map.authoring.details {
        commands.push(if docs.details {
            Command::Set {
                document: details_file,
                pointer: "/details".into(),
                value: details_value,
                at: None,
            }
        } else {
            Command::Create {
                document: details_file,
                value: json!({ "details": details_value }),
            }
        });
    }
    if paint.layers != unpainted {
        let grid = canopy_content::map::paint::Paint {
            side,
            layers: paint.layers,
        }
        .encode();
        commands.push(Command::Grid {
            document: session.path("terrain/paint.grid"),
            element: crate::document::Sample::U8,
            width: side as u32,
            height: (grid.0.len() / side) as u32,
            bytes: grid.0,
        });
    }
    let patches_file = session.path(canopy_content::map::package::PATCHES_FILE);
    commands.push(match (docs.patches, after.is_empty()) {
        (true, true) => Command::Delete {
            document: patches_file,
        },
        (true, false) => Command::Set {
            document: patches_file,
            pointer: "/patches".into(),
            value: serde_json::to_value(&after).map_err(|e| e.to_string())?,
            at: None,
        },
        (false, _) => Command::Create {
            document: patches_file,
            value: json!({ "patches": after }),
        },
    });
    if !docs.patches && after.is_empty() {
        commands.pop();
    }
    Ok((crate::map::view::step(session, label, commands), report))
}

/// The painted ground as patches paint it (D188): each patch's soil samples with the
/// weight its layer held there before.
struct Soils {
    side: usize,
    /// The painted layers' weights (slice `k`: biome layer `k + 1`).
    layers: Vec<Vec<u8>>,
    /// By patch: its soil's layer and its samples (index → the weight before).
    owned: std::collections::BTreeMap<String, (Option<u8>, std::collections::BTreeMap<usize, u8>)>,
}

impl Soils {
    /// Takes patch `id`'s soil away: each sample back to what its layer held, unless
    /// another patch painted the same soil over it since (that patch then holds this one's
    /// old weight).
    fn take(&mut self, id: &str) {
        let Some((Some(layer), samples)) = self.owned.remove(id) else {
            return;
        };
        for (sample, before) in samples {
            let later = self
                .owned
                .values_mut()
                .find(|(other, theirs)| *other == Some(layer) && theirs.contains_key(&sample));
            match later {
                Some((_, theirs)) => {
                    theirs.insert(sample, before);
                }
                None => {
                    if let Some(slice) = self.layers.get_mut(usize::from(layer) - 1) {
                        slice[sample] = before;
                    }
                }
            }
        }
    }

    /// Paints `samples` (paint samples from the world's origin, and weights) with `layer`
    /// for patch `id`, keeping what they held.
    fn lay(&mut self, id: &str, layer: u8, samples: &[([i32; 2], u8)]) {
        let halo = (MAP_HALO * PAINT_PER_CELL) as i32;
        let side = self.side;
        while self.layers.len() < usize::from(layer) {
            self.layers.push(vec![0; side * side]);
        }
        let slice = &mut self.layers[usize::from(layer) - 1];
        let mut owned = std::collections::BTreeMap::new();
        for &([i, j], weight) in samples {
            let (gi, gj) = (i + halo, j + halo);
            if gi < 0 || gj < 0 || gi as usize >= side || gj as usize >= side {
                continue;
            }
            let k = gj as usize * side + gi as usize;
            owned.insert(k, slice[k]);
            slice[k] = slice[k].max(weight);
        }
        self.owned.insert(id.to_string(), (Some(layer), owned));
    }
}

/// Samples as runs of `[j, i, length, before]` (paint samples from the world's origin).
fn runs(samples: &std::collections::BTreeMap<usize, u8>, side: usize) -> Vec<[i32; 4]> {
    let halo = (MAP_HALO * PAINT_PER_CELL) as i32;
    let mut out: Vec<[i32; 4]> = Vec::new();
    let mut last: Option<(usize, u8)> = None;
    for (&k, &before) in samples {
        match (out.last_mut(), last) {
            (Some(run), Some((at, value))) if k == at + 1 && before == value && k % side != 0 => {
                run[2] += 1;
            }
            _ => out.push([
                (k / side) as i32 - halo,
                (k % side) as i32 - halo,
                1,
                i32::from(before),
            ]),
        }
        last = Some((k, before));
    }
    out
}

/// [`runs`] back to samples.
fn unruns(runs: &[[i32; 4]], side: usize) -> std::collections::BTreeMap<usize, u8> {
    let halo = (MAP_HALO * PAINT_PER_CELL) as i32;
    let mut out = std::collections::BTreeMap::new();
    for &[j, i, length, before] in runs {
        for k in 0..length.max(0) {
            let (gi, gj) = (i + k + halo, j + halo);
            if gi >= 0 && gj >= 0 && (gi as usize) < side && (gj as usize) < side {
                out.insert(gj as usize * side + gi as usize, before.clamp(0, 255) as u8);
            }
        }
    }
    out
}

/// The command that takes object `i` (`object`, of `document`'s objects) out of its
/// patch when a hand moves or turns it; none when it is in none.
pub fn detach(document: &str, i: usize, object: &Value) -> Option<Command> {
    object.get("patch")?;
    Some(Command::Remove {
        document: document.to_string(),
        pointer: format!("/objects/{i}/patch"),
    })
}

// ---------------------------------------------------------------------------------------
// The tool.

/// The Patch tool as the panel sets it.
#[derive(Debug, Clone)]
pub struct Tool {
    /// The recipe new patches are made of (and the picker shows).
    pub recipe: String,
    /// New patches' density.
    pub density: f32,
    /// The brush's radius, metres.
    pub radius: f32,
    /// The seed the next new patch takes.
    pub seed: u64,
    /// The patch it holds: strokes paint onto it, its handle moves it, Delete deletes it.
    pub selected: Option<String>,
    /// The recipes the panel offers (id, name), and the content they were read from.
    pub recipes: Vec<(String, String)>,
    pub recipes_source: usize,
    /// What the last step said.
    pub note: Option<String>,
    /// The drag under way moves the selected patch (it began on its handle).
    pub moving: bool,
    /// The tool was the Patch tool last frame: picking it turns to the dressed world.
    pub entered: bool,
    /// The map's biome as its look reads it (its soils and detail sets), whatever the
    /// view shows.
    pub biome: Option<std::sync::Arc<BiomeConfig>>,
    /// The stroke under way as the view last showed it.
    preview: Option<(PreviewKey, Shown)>,
    /// How long the last patch took to make, milliseconds: a slow one is shown as its
    /// outline only until the stroke ends.
    took: f32,
}

impl Default for Tool {
    fn default() -> Self {
        Self {
            recipe: String::new(),
            density: 1.0,
            radius: 8.0,
            seed: 1,
            selected: None,
            recipes: Vec::new(),
            recipes_source: 0,
            note: None,
            moving: false,
            entered: false,
            biome: None,
            preview: None,
            took: 0.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
struct PreviewKey {
    points: usize,
    last: [i32; 2],
    cut: bool,
    moving: bool,
    selected: Option<String>,
}

/// What the view shows of a stroke under way: the outline it makes, its pieces (x, z,
/// footprint) when they are quick to make.
#[derive(Debug, Clone, Default)]
pub struct Shown {
    pub rings: Rings,
    pub pieces: Vec<[f32; 3]>,
}

/// The recipes of `content` as the panel offers them.
pub fn recipes(content: &Content) -> Vec<(String, String)> {
    content
        .patches
        .values()
        .map(|r| (r.id.clone(), r.name.clone()))
        .collect()
}

/// The patch held, from the map.
fn held(session: &Session) -> Option<&Patch> {
    held_on(session.map.as_ref()?, &session.blocks.patch)
}

/// The patch `tool` holds on `map`.
fn held_on<'a>(map: &'a UtcMap, tool: &Tool) -> Option<&'a Patch> {
    let id = tool.selected.as_ref()?;
    map.authoring.patches.iter().find(|p| &p.id == id)
}

/// The recipe new patches take: the chosen one, or the first.
fn chosen_recipe(tool: &Tool) -> Option<String> {
    tool.recipes
        .iter()
        .find(|(id, _)| *id == tool.recipe)
        .or(tool.recipes.first())
        .map(|(id, _)| id.clone())
}

/// How far the handle reaches round the pole, metres.
fn handle_radius(rings: &Rings) -> f32 {
    bounds(rings).map_or(2.0, |b| {
        ((b[2] - b[0]).max(b[3] - b[1]) * 0.04).clamp(1.5, 5.0)
    })
}

/// Whether a drag from `at` takes hold of the held patch's handle (and so moves it).
pub fn on_handle(session: &Session, at: [f32; 2]) -> bool {
    held(session).is_some_and(|p| {
        let rings = rings_of(p);
        pole(&rings)
            .is_some_and(|q| (q[0] - at[0]).hypot(q[1] - at[1]) <= handle_radius(&rings) * 1.3)
    })
}

/// The patch at (`x`, `z`): the last whose outline holds it, else the one whose piece
/// stands nearest within a metre and a half.
pub fn under(map: &UtcMap, x: f32, z: f32) -> Option<String> {
    if let Some(p) = map
        .authoring
        .patches
        .iter()
        .rev()
        .find(|p| inside(&rings_of(p), x, z))
    {
        return Some(p.id.clone());
    }
    map.authoring
        .objects
        .iter()
        .filter(|o| o.patch.is_some())
        .map(|o| ((o.x as f32 - x).hypot(o.z as f32 - z), o))
        .filter(|(d, _)| *d <= 1.5)
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .and_then(|(_, o)| o.patch.clone())
}

/// The outline a stroke along `path` makes: the held patch's moved (a drag from its
/// handle), or painted onto (`cut`: cut from), or a new one.
fn stroked(map: &UtcMap, tool: &Tool, path: &[[f32; 2]], cut: bool) -> Option<Rings> {
    let before = held_on(map, tool).map(rings_of);
    if tool.moving {
        let (a, b) = (path.first()?, path.last()?);
        let (dx, dz) = ((b[0] - a[0]).round(), (b[1] - a[1]).round());
        return Some(moved(&before?, dx, dz));
    }
    match before {
        Some(rings) => Some(brushed(&rings, path, tool.radius, cut)),
        None if cut => None,
        None => Some(brushed(&Vec::new(), path, tool.radius, false)),
    }
}

/// The patch a stroke makes, on the session's map: the held one changed, or a new one.
fn stroke_patch(map: &UtcMap, tool: &Tool, rings: &Rings) -> Option<Patch> {
    Some(match held_on(map, tool) {
        Some(p) => Patch {
            outline: outline_of(rings),
            ..p.clone()
        },
        None => Patch {
            id: next_id(map),
            recipe: chosen_recipe(tool)?,
            seed: tool.seed,
            density: f64::from(tool.density),
            outline: outline_of(rings),
            painted: Vec::new(),
        },
    })
}

/// What the view shows of the stroke along `path` on `map`: worked out again only when
/// it grows.
pub fn show(
    map: &UtcMap,
    tool: &mut Tool,
    content: Option<&Content>,
    path: &[[f32; 2]],
    cut: bool,
) -> Shown {
    let key = PreviewKey {
        points: path.len(),
        last: path
            .last()
            .map_or([0, 0], |p| [(p[0] * 2.0) as i32, (p[1] * 2.0) as i32]),
        cut,
        moving: tool.moving,
        selected: tool.selected.clone(),
    };
    if let Some((k, shown)) = &tool.preview
        && *k == key
    {
        return shown.clone();
    }
    let rings = stroked(map, tool, path, cut).unwrap_or_default();
    let quick = tool.took < LIVE;
    let made = (|| {
        if !quick || rings.is_empty() {
            return None;
        }
        let content = content?;
        let patch = stroke_patch(map, tool, &rings)?;
        let recipe = content.patches.get(&patch.recipe)?;
        let ground = Ground::of_where(map, content, |o| {
            o.patch.as_deref() != Some(patch.id.as_str())
        })
        .ok()?;
        let started = std::time::Instant::now();
        let made = make(&ground, content, &[], recipe, &patch);
        Some((made, started.elapsed().as_secs_f32() * 1000.0))
    })();
    let mut pieces = Vec::new();
    if let Some((made, took)) = made {
        tool.took = took;
        pieces = made.pieces.iter().map(|p| [p.x, p.z, p.radius]).collect();
    }
    let shown = Shown { rings, pieces };
    tool.preview = Some((key, shown.clone()));
    shown
}

/// The session's map's biome: as its look reads it, else the scene's.
fn biome_of(session: &Session) -> Option<BiomeConfig> {
    match &session.blocks.patch.biome {
        Some(biome) => Some(BiomeConfig::clone(biome)),
        None => session.scene.as_ref().map(|s| s.light.biome.clone()),
    }
}

/// Ends the stroke along `path`: a click picks the patch under it (or none), a drag
/// paints, cuts or moves; a step when it changed the map.
pub fn finish(
    session: &mut Session,
    content: &Content,
    docs: &Docs,
    path: &[[f32; 2]],
    cut: bool,
) -> Option<Edit> {
    session.blocks.patch.preview = None;
    let moving = std::mem::take(&mut session.blocks.patch.moving);
    if path.len() < 2 && !moving {
        let at = path.first()?;
        let picked = under(session.map.as_ref()?, at[0], at[1]);
        select(session, picked);
        return None;
    }
    session.blocks.patch.moving = moving;
    let rings = stroked(session.map.as_ref()?, &session.blocks.patch, path, cut);
    session.blocks.patch.moving = false;
    let rings = rings?;
    let mut after = session.map.as_ref()?.authoring.patches.clone();
    let before = held(session).cloned();
    let (label, id) = match (before.as_ref(), rings.is_empty()) {
        (Some(p), true) => {
            after.retain(|q| q.id != p.id);
            ("Delete patch", p.id.clone())
        }
        (Some(p), false) => {
            let changed = stroke_patch(session.map.as_ref()?, &session.blocks.patch, &rings)?;
            if changed == *p {
                return None;
            }
            let label = if moving {
                "Move patch"
            } else if cut {
                "Cut patch"
            } else {
                "Paint patch"
            };
            let id = p.id.clone();
            if let Some(slot) = after.iter_mut().find(|q| q.id == id) {
                *slot = changed;
            }
            (label, id)
        }
        (None, true) => return None,
        (None, false) => {
            let patch = stroke_patch(session.map.as_ref()?, &session.blocks.patch, &rings)?;
            let id = patch.id.clone();
            after.push(patch);
            session.blocks.patch.seed = session.blocks.patch.seed.wrapping_add(1);
            ("New patch", id)
        }
    };
    let biome = biome_of(session);
    let deleted = !after.iter().any(|p| p.id == id);
    match step(
        session,
        content,
        docs,
        biome.as_ref(),
        after,
        std::slice::from_ref(&id),
        label,
    ) {
        Ok((edit, report)) => {
            session.blocks.patch.took = report.ms;
            session.blocks.patch.note = Some(report.said());
            session.blocks.patch.selected = (!deleted).then_some(id);
            Some(edit)
        }
        Err(why) => {
            session.blocks.patch.note = Some(why);
            None
        }
    }
}

/// Holds `id` (none: lets go), the panel's density following it.
pub fn select(session: &mut Session, id: Option<String>) {
    let tool = &mut session.blocks.patch;
    tool.selected = id;
    tool.note = None;
    if let Some(p) = held(session) {
        let (density, recipe) = (p.density as f32, p.recipe.clone());
        let tool = &mut session.blocks.patch;
        tool.density = density;
        tool.recipe = recipe;
    }
}

/// The step that deletes the held patch and everything it made.
pub fn delete(session: &mut Session, content: &Content, docs: &Docs) -> Option<Edit> {
    let id = held(session)?.id.clone();
    let mut after = session.map.as_ref()?.authoring.patches.clone();
    after.retain(|p| p.id != id);
    let biome = biome_of(session);
    let (edit, _) = step(
        session,
        content,
        docs,
        biome.as_ref(),
        after,
        &[],
        "Delete patch",
    )
    .ok()?;
    session.blocks.patch.selected = None;
    session.blocks.patch.note = None;
    Some(edit)
}

/// The step that makes the held patch again with `change` applied (recipe, density,
/// seed).
fn change(
    session: &mut Session,
    content: &Content,
    docs: &Docs,
    label: &str,
    change: impl FnOnce(&mut Patch),
) -> Option<Edit> {
    let mut patch = held(session)?.clone();
    change(&mut patch);
    let id = patch.id.clone();
    let mut after = session.map.as_ref()?.authoring.patches.clone();
    if let Some(slot) = after.iter_mut().find(|p| p.id == id) {
        if *slot == patch {
            return None;
        }
        *slot = patch;
    }
    let biome = biome_of(session);
    match step(session, content, docs, biome.as_ref(), after, &[id], label) {
        Ok((edit, report)) => {
            session.blocks.patch.took = report.ms;
            session.blocks.patch.note = Some(report.said());
            Some(edit)
        }
        Err(why) => {
            session.blocks.patch.note = Some(why);
            None
        }
    }
}

/// What Select picked, unless it is a patch's piece: then the Patch tool takes the
/// patch, whole (Alt keeps the piece alone, as plain scenery to nudge).
pub fn claim(
    session: &mut Session,
    picked: Option<(Picked, String)>,
    alone: bool,
) -> Option<(Picked, String)> {
    let (Some((Picked::Object, id)), false) = (&picked, alone) else {
        return picked;
    };
    let patch = session
        .map
        .as_ref()?
        .authoring
        .objects
        .iter()
        .find(|o| &o.id == id)
        .and_then(|o| o.patch.clone());
    let Some(patch) = patch else {
        return picked;
    };
    super::toolbar::enter_sub(&mut session.blocks, super::toolbar::Sub::Patch);
    select(session, Some(patch));
    None
}

/// Draws the map's patches while the tool is the Patch tool: each outline, the held one
/// bright with its handle; a stroke under way as it will be.
pub fn draw(
    painter: &egui::Painter,
    session: &Session,
    project: &dyn Fn(Vec3) -> Option<Pos2>,
    ground: &dyn Fn(f32, f32) -> f32,
    shown: Option<&Shown>,
) {
    let Some(map) = session.map.as_ref() else {
        return;
    };
    let held_id = session.blocks.patch.selected.as_deref();
    let outline = |rings: &Rings, color: Color32, width: f32| {
        for ring in rings {
            // Each edge followed over the ground a metre at a time.
            let mut points = Vec::new();
            for k in 0..ring.len() {
                let (a, b) = (ring[k], ring[(k + 1) % ring.len()]);
                let steps = ((b[0] - a[0]).hypot(b[1] - a[1]).ceil() as usize).clamp(1, 64);
                for s in 0..steps {
                    let t = s as f32 / steps as f32;
                    let (x, z) = (a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t);
                    points.extend(project(Vec3::new(x, ground(x, z) + 0.15, z)));
                }
            }
            points.extend(points.first().copied());
            if points.len() > 2 {
                painter.add(egui::Shape::line(points, Line::new(width, color)));
            }
        }
    };
    let ring = |x: f32, z: f32, r: f32, color: Color32, width: f32| {
        let points: Vec<Pos2> = (0..=24)
            .filter_map(|k| {
                let a = k as f32 / 24.0 * TAU;
                let (px, pz) = (x + a.cos() * r, z + a.sin() * r);
                project(Vec3::new(px, ground(px, pz) + 0.12, pz))
            })
            .collect();
        if points.len() > 2 {
            painter.add(egui::Shape::line(points, Line::new(width, color)));
        }
    };
    let gold = Color32::from_rgb(255, 214, 120);
    for p in &map.authoring.patches {
        let rings = rings_of(p);
        if Some(p.id.as_str()) == held_id {
            if shown.is_none() {
                outline(&rings, gold, 2.0);
                if let Some(q) = pole(&rings) {
                    let r = handle_radius(&rings);
                    ring(q[0], q[1], r, gold, 2.0);
                    ring(q[0], q[1], r * 0.35, gold, 2.0);
                }
            }
        } else {
            outline(&rings, Color32::from_white_alpha(90), 1.2);
        }
    }
    if let Some(shown) = shown {
        outline(&shown.rings, gold, 2.0);
        let green = Color32::from_rgb(140, 220, 120);
        for [x, z, r] in &shown.pieces {
            ring(*x, *z, r.max(0.3), green, 1.0);
        }
    }
}

/// The Patch tool's panel: the brush, the recipes as a gallery of their previews, and the
/// held patch's density and seed (each change makes it again), its counts, Reroll and
/// Delete.
pub fn panel(
    ui: &mut Ui,
    session: &mut Session,
    content: Option<&Content>,
    docs: Option<&Docs>,
    edits: &mut Vec<Edit>,
) {
    super::strip::heading(ui, "Foliage", "Patch");
    if session.blocks.patch.recipes.is_empty() {
        note(ui, "No patch recipes: add one in landscape/patches.");
        return;
    }
    section(ui, "Brush   [ ]");
    super::PATCH.slider(ui, &mut session.blocks);
    let tool = &mut session.blocks.patch;
    let density = ui
        .add(
            egui::Slider::new(&mut tool.density, 0.1..=3.0)
                .step_by(0.05)
                .suffix("×")
                .text("Density"),
        )
        .on_hover_text("How full the patch is, against its recipe's own");
    section(ui, "Recipe");
    let current = chosen_recipe(tool).unwrap_or_default();
    let recipes = tool.recipes.clone();
    let palette = &mut session.blocks.palette;
    let picked = super::gallery::grid(ui, "patch-recipes", &recipes, |ui, (id, name), w| {
        super::gallery::tile(ui, w, name, None, None, *id == current, true, |ui, r| {
            let key = crate::previews::patch(id);
            if !super::gallery::image(ui, r, palette.preview(ui.ctx(), &key)) {
                super::gallery::sign(ui, r, crate::icons::Icon::Patch);
            }
        })
        .clicked()
    })
    .map(|i| recipes[i].0.clone())
    .filter(|id| *id != current);
    let density_done = density.drag_stopped() || (density.changed() && !density.dragged());
    let held = held(session).cloned();
    let mut reroll = false;
    let mut remove = false;
    let mut let_go = false;
    if let Some(p) = &held {
        section(ui, &format!("Patch {}", p.id));
        let map = session.map.as_ref();
        let pieces = map.map_or(0, |m| {
            m.authoring
                .objects
                .iter()
                .filter(|o| o.patch.as_deref() == Some(p.id.as_str()))
                .count()
        });
        let details = map.map_or(0, |m| {
            m.authoring
                .details
                .iter()
                .filter(|d| d.patch.as_deref() == Some(p.id.as_str()))
                .count()
        });
        note(
            ui,
            &format!(
                "{:.0} m² · {pieces} pieces · {details} ground details · seed {}",
                area(&rings_of(p)),
                p.seed
            ),
        );
        ui.horizontal_wrapped(|ui| {
            reroll = segment(ui, false, "Reroll");
            remove = segment(ui, false, "Delete");
            let_go = segment(ui, false, "New patch");
        });
    }
    if let Some(said) = &session.blocks.patch.note {
        note(ui, said);
    }
    note(
        ui,
        if held.is_some() {
            "Drag paints onto it · Shift cuts · drag its handle to move it · Delete removes it."
        } else {
            "Drag to paint a patch · click one to pick it."
        },
    );
    if !matches!(
        session.blocks.view,
        super::View::Generated | super::View::Split
    ) {
        note(ui, "Its pieces show in the Generated view.");
    }
    note(ui, "Shift U");
    if let Some(id) = &picked {
        session.blocks.patch.recipe = id.clone();
    }
    if let_go {
        select(session, None);
    }
    let (Some(content), Some(docs), Some(_)) = (content, docs, held) else {
        return;
    };
    let density = session.blocks.patch.density;
    let edit = if remove {
        delete(session, content, docs)
    } else if reroll {
        change(session, content, docs, "Reroll patch", |p| {
            p.seed = p.seed.wrapping_add(1)
        })
    } else if let Some(recipe) = picked {
        change(session, content, docs, "Patch recipe", |p| {
            p.recipe = recipe
        })
    } else if density_done {
        change(session, content, docs, "Patch density", |p| {
            p.density = centimetres(density)
        })
    } else {
        None
    };
    edits.extend(edit);
}

/// The Patch tool in the view: a drag paints, cuts or moves the held patch (or makes a
/// new one), a click picks one; every patch's outline drawn, Delete and Escape on the
/// held one.
pub(super) struct Hooks;

impl super::Tool for Hooks {
    fn hover(
        &self,
        session: &mut Session,
        f: &super::frame::Frame,
        _pass: &mut super::frame::Pass,
        _op: &mut super::BlockOp,
        _c: (i32, i32),
        p: Vec3,
    ) {
        if let Some(map) = session.map.as_ref() {
            f.ring(map, p, f.radius, Color32::from_white_alpha(200));
        }
    }

    /// The brush where it is (not while the patch moves), and the outline the stroke
    /// makes with its pieces where they are quick to make.
    fn drag(
        &self,
        session: &mut Session,
        f: &super::frame::Frame,
        pass: &mut super::frame::Pass,
        op: &super::BlockOp,
        _drag: &super::Drag,
        p: Vec3,
    ) {
        let Some(map) = session.map.as_ref() else {
            return;
        };
        if !session.blocks.patch.moving {
            f.ring(map, p, f.radius, Color32::from_white_alpha(200));
        }
        pass.patch = Some(show(
            map,
            &mut session.blocks.patch,
            f.content,
            &op.path,
            f.shift,
        ));
    }

    /// A drag from the held patch's handle moves it.
    fn begin(
        &self,
        session: &mut Session,
        _f: &super::frame::Frame,
        _origin: Option<Pos2>,
        p: Vec3,
    ) -> Option<f32> {
        session.blocks.patch.moving = on_handle(session, [p.x, p.z]);
        None
    }

    fn finish(
        &self,
        session: &mut Session,
        f: &super::frame::Frame,
        pass: &mut super::frame::Pass,
        op: super::BlockOp,
        _grabbed: bool,
    ) {
        if let (Some(content), Some(docs)) = (f.content, f.docs) {
            pass.edits
                .extend(finish(session, content, docs, &op.path, f.shift));
        }
    }

    fn overlay(
        &self,
        session: &mut Session,
        f: &super::frame::Frame,
        pass: &mut super::frame::Pass,
    ) {
        let Some(map) = session.map.as_ref() else {
            return;
        };
        let ground = |x: f32, z: f32| crate::map::tools::ground_at(map, x, z);
        draw(
            &f.painter,
            session,
            &|q| f.project(q),
            &ground,
            pass.patch.as_ref(),
        );
        if !f.keys() {
            return;
        }
        if f.input.key_pressed(egui::Key::Escape) {
            select(session, None);
        } else if (f.input.key_pressed(egui::Key::Delete)
            || f.input.key_pressed(egui::Key::Backspace))
            && let (Some(content), Some(docs)) = (f.content, f.docs)
        {
            pass.edits.extend(delete(session, content, docs));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn circle(x: f32, z: f32, r: f32) -> Rings {
        brushed(&Vec::new(), &[[x, z]], r, false)
    }

    /// A flat open map of 256 cells.
    fn ground() -> Ground {
        let blocks = canopy_content::map::blocks::Blocks::flat(256);
        Ground::bare(256, blocks)
    }

    /// The test's recipe: small pieces in the outer 8 m, big ones from 20 m in.
    fn recipe() -> PatchRecipe {
        serde_json::from_value(json!({
            "id": "patch.test", "name": "Test", "wander": 2, "fade": 1,
            "bands": [
                {"to": 8, "blend": 2, "cover": 0.4, "pieces": [{"scenery": "scenery.small"}]},
                {"from": 20, "blend": 2, "cover": 0.3, "pieces": [{"scenery": "scenery.big"}]}
            ]
        }))
        .unwrap()
    }

    fn laid(rings: &Rings, seed: u64) -> Made {
        let patch = Patch {
            id: "patch-1".into(),
            recipe: "patch.test".into(),
            seed,
            density: 1.0,
            outline: outline_of(rings),
            painted: Vec::new(),
        };
        lay(&ground(), &[], &recipe(), &patch, |band| {
            let id = band.pieces[0].scenery.clone();
            let radius = if id == "scenery.big" { 4.0 } else { 0.8 };
            Ok((
                vec![Kind {
                    scenery: id,
                    weight: 1.0,
                    radius,
                }],
                [0.8, 1.2],
            ))
        })
    }

    #[test]
    fn small_pieces_line_the_edge_and_big_ones_fill_the_core() {
        let rings = circle(128.0, 128.0, 50.0);
        let made = laid(&rings, 3);
        let depth = |p: &Piece| edge_distance(&rings, p.x, p.z);
        let small: Vec<&Piece> = made
            .pieces
            .iter()
            .filter(|p| p.scenery == "scenery.small")
            .collect();
        let big: Vec<&Piece> = made
            .pieces
            .iter()
            .filter(|p| p.scenery == "scenery.big")
            .collect();
        assert!(
            small.len() > 40 && big.len() > 10,
            "{} small, {} big",
            small.len(),
            big.len()
        );
        // Bands end within their blend and the wander either side.
        assert!(
            small.iter().all(|p| depth(p) < 8.0 + 1.0 + 2.0),
            "small deep in"
        );
        assert!(
            big.iter().all(|p| depth(p) > 20.0 - 1.0 - 2.0),
            "big at the edge"
        );
        for p in &made.pieces {
            assert!(inside(&rings, p.x, p.z));
        }
        // A small patch never reaches its core.
        let little = laid(&circle(128.0, 128.0, 14.0), 3);
        assert!(!little.pieces.is_empty());
        assert!(little.pieces.iter().all(|p| p.scenery == "scenery.small"));
    }

    #[test]
    fn the_same_patch_makes_the_same_and_painting_far_away_keeps_the_rest() {
        let rings = circle(80.0, 80.0, 30.0);
        let made = laid(&rings, 5);
        assert_eq!(laid(&rings, 5), made);
        assert_ne!(laid(&rings, 6), made);
        // Another blob of the same outline far off: the first blob's pieces stay put.
        let more = brushed(&rings, &[[190.0, 190.0]], 20.0, false);
        assert_eq!(more.len(), 2);
        let grown = laid(&more, 5);
        let near: Vec<&Piece> = grown
            .pieces
            .iter()
            .filter(|p| (p.x - 80.0).hypot(p.z - 80.0) < 40.0)
            .collect();
        assert_eq!(near.len(), made.pieces.len());
        assert!(made.pieces.iter().all(|p| near.contains(&p)));
    }

    #[test]
    fn soil_goes_with_its_patch_whoever_painted_over_it() {
        let side = 81;
        let mut paint = Soils {
            side,
            layers: Vec::new(),
            owned: Default::default(),
        };
        let halo = (MAP_HALO * PAINT_PER_CELL) as usize;
        let at = |i: usize| halo * side + halo + i;
        paint.lay("a", 5, &[([0, 0], 255), ([1, 0], 200), ([2, 0], 100)]);
        paint.lay("b", 5, &[([2, 0], 255), ([3, 0], 50)]);
        assert_eq!(paint.layers.len(), 5);
        assert_eq!(paint.layers[4][at(2)], 255);
        let kept = paint.owned["b"].1.clone();
        assert_eq!(runs(&kept, side), [[0, 2, 1, 100], [0, 3, 1, 0]]);
        assert_eq!(unruns(&runs(&kept, side), side), kept);
        paint.take("a");
        assert_eq!(paint.layers[4][at(0)], 0);
        assert_eq!(paint.layers[4][at(1)], 0);
        assert_eq!(paint.layers[4][at(2)], 255, "b still paints it");
        paint.take("b");
        assert_eq!(paint.layers[4][at(2)], 0);
        assert_eq!(paint.layers[4][at(3)], 0);
    }

    #[test]
    fn a_dab_traces_a_smooth_round_outline() {
        let rings = circle(50.0, 40.0, 10.0);
        assert_eq!(rings.len(), 1);
        let a = area(&rings);
        assert!((a - PI * 100.0).abs() < PI * 100.0 * 0.06, "{a}");
        assert!(inside(&rings, 50.0, 40.0));
        assert!(!inside(&rings, 61.0, 40.0));
        assert!((edge_distance(&rings, 50.0, 40.0) - 10.0).abs() < 0.6);
        // Simplified, not a sample every half metre.
        assert!(rings[0].len() < 60, "{} points", rings[0].len());
    }

    #[test]
    fn strokes_add_and_cut_and_cutting_everything_leaves_nothing() {
        let a = circle(50.0, 50.0, 10.0);
        let joined = brushed(&a, &[[50.0, 50.0], [80.0, 50.0]], 6.0, false);
        assert_eq!(joined.len(), 1);
        assert!(inside(&joined, 78.0, 50.0));
        let holed = brushed(&a, &[[50.0, 50.0]], 3.0, true);
        assert_eq!(holed.len(), 2);
        assert!(!inside(&holed, 50.0, 50.0));
        assert!(inside(&holed, 50.0, 57.0));
        let area_holed = area(&holed);
        assert!(
            (area_holed - PI * (100.0 - 9.0)).abs() < 25.0,
            "{area_holed}"
        );
        assert!(brushed(&a, &[[50.0, 50.0]], 14.0, true).is_empty());
        // Apart, two blobs are two rings of one outline.
        let two = brushed(&a, &[[100.0, 50.0]], 5.0, false);
        assert_eq!(two.len(), 2);
    }

    #[test]
    fn the_band_window_and_wander_keep_their_ends() {
        let rings = circle(0.0, 0.0, 30.0);
        let depth = Depth {
            rings: &rings,
            wander: 3.0,
            fade: 2.0,
            seed: 5,
        };
        let (d, wandered, fade) = depth.at(0.0, 0.0).unwrap();
        assert!((d - 30.0).abs() < 1.0);
        assert!((wandered - d).abs() <= 3.0);
        assert_eq!(fade, 1.0);
        assert!(depth.at(40.0, 0.0).is_none());
        // Near the edge everything thins out.
        let (d, _, edge) = depth.at(28.8, 0.0).unwrap();
        assert!(d < 1.5, "{d}");
        assert!((edge - smoothstep(0.0, 2.0, d)).abs() < 1e-6 && edge < 0.9);
    }
}
