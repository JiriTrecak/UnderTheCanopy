//! Rivers: open curves whose surface, width and depth vary along the course, carved into
//! the cells as water, with their waterfalls, fords and flow.

use super::*;
use crate::map::MAP_HALO;
use crate::map::blocks::{BASE_HEIGHT, LEVEL_HEIGHT, SHALLOW_DEPTH};
use crate::map::outline::{self, Sample, V};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// A river: an open curve with a surface height, a width and a depth at each control
/// point (a shorter list repeats its last value), interpolated along the curve.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct River {
    pub id: String,
    /// Control points in world metres (x, z), from one end to the other.
    pub points: Vec<[f32; 2]>,
    /// The points that are corners.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sharp: Vec<usize>,
    /// The water's surface at each control point, metres.
    pub surface: Vec<f32>,
    /// Its width at each control point, metres.
    pub width: Vec<f32>,
    /// How deep its bed lies under the surface at each control point, metres.
    pub depth: Vec<f32>,
}

impl Eq for River {}

/// A river is a waterfall where its surface drops more than this (metres) within
/// [`FALL_RUN`] along its course; there, every stretch steeper than `FALL_DROP / FALL_RUN`
/// falls. A straight stretch between two control points falls when they lie closer than
/// twice its drop.
pub const FALL_DROP: f64 = 1.0;
/// See [`FALL_DROP`], metres along the course.
pub const FALL_RUN: f64 = 2.0;
/// How far a ford's surface (a river stretch no deeper than wading depth) lies under the
/// ground of its level, metres: its banks meet the water without a step.
pub const FORD_BELOW: f64 = 0.15;
/// Over how much more depth than wading depth a ford's surface eases back to the river's
/// own, metres.
pub const FORD_EASE: f64 = 0.5;
/// How far below a waterfall its foam spreads, metres.
pub const FOAM_REACH: f64 = 4.0;
/// The narrowest and widest river, metres.
pub const RIVER_WIDTH: (f32, f32) = (1.0, 64.0);

/// A point of a river's course, with what holds there.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Reach {
    pub p: V,
    pub surface: f64,
    pub half: f64,
    pub depth: f64,
    /// Downstream, a unit vector.
    pub dir: V,
    /// How steeply the surface falls, metres per metre.
    pub slope: f64,
    /// Part of a waterfall.
    pub falls: bool,
    /// A ford: shallow, its surface just under its level's ground ([`FORD_BELOW`]).
    pub ford: bool,
    /// Metres downstream of the nearest waterfall above it (infinite with none).
    pub below_falls: f64,
}

/// A list's `i`-th value, or its last.
fn value(list: &[f32], i: usize, fallback: f32) -> f64 {
    f64::from(list.get(i).or(list.last()).copied().unwrap_or(fallback))
}

impl River {
    /// Its course, sampled at most [`outline::SAMPLE_STEP`] apart, from its first point to
    /// its last.
    pub fn course(&self) -> Vec<Reach> {
        let curve: Vec<Sample> = outline::sample(&self.points, &self.sharp, false);
        let n = curve.len();
        let at = |list: &[f32], s: &Sample, fallback: f32| {
            let (a, b) = (
                value(list, s.segment, fallback),
                value(list, s.segment + 1, fallback),
            );
            a + (b - a) * s.t
        };
        let mut out: Vec<Reach> = curve
            .iter()
            .map(|s| Reach {
                p: s.p,
                surface: at(&self.surface, s, 0.0),
                half: at(&self.width, s, 4.0).max(0.0) / 2.0,
                depth: at(&self.depth, s, 1.0).max(0.0),
                dir: [0.0; 2],
                slope: 0.0,
                falls: false,
                ford: false,
                below_falls: f64::INFINITY,
            })
            .collect();
        if n < 2 {
            return out;
        }
        // It runs downhill: along the curve when its first end lies at least as high.
        let down = if out[0].surface >= out[n - 1].surface {
            1.0
        } else {
            -1.0
        };
        for k in 0..n {
            let (a, b) = if k + 1 < n { (k, k + 1) } else { (k - 1, k) };
            let (dx, dz) = (out[b].p[0] - out[a].p[0], out[b].p[1] - out[a].p[1]);
            let l = (dx * dx + dz * dz).sqrt();
            if l > 1e-9 {
                out[k].dir = [down * dx / l, down * dz / l];
                out[k].slope = (out[a].surface - out[b].surface).abs() / l;
            }
        }
        // Waterfalls: within every run of FALL_RUN along the course whose surface drops
        // more than FALL_DROP, the stretches steeper than one in two fall.
        let mut along = vec![0.0f64; n];
        for k in 1..n {
            let (dx, dz) = (out[k].p[0] - out[k - 1].p[0], out[k].p[1] - out[k - 1].p[1]);
            along[k] = along[k - 1] + (dx * dx + dz * dz).sqrt();
        }
        let mut window = vec![false; n];
        let mut j = 0;
        for k in 0..n {
            j = j.max(k);
            while j + 1 < n && along[j + 1] - along[k] <= FALL_RUN {
                j += 1;
            }
            if (out[k].surface - out[j].surface).abs() > FALL_DROP {
                for w in &mut window[k..=j] {
                    *w = true;
                }
            }
        }
        for k in 0..n - 1 {
            let l = along[k + 1] - along[k];
            let drop = (out[k].surface - out[k + 1].surface).abs();
            if window[k] && window[k + 1] && drop > 0.001 && drop > FALL_DROP / FALL_RUN * l {
                out[k].falls = true;
                out[k + 1].falls = true;
            }
        }
        // Fords: shallow stretches lie just under their level's ground, the surface easing
        // back to the river's own over FORD_EASE more depth (no step where it deepens).
        let shallow = f64::from(SHALLOW_DEPTH) + 1e-4;
        for r in out.iter_mut().filter(|r| !r.falls) {
            let w = (1.0 - (r.depth - f64::from(SHALLOW_DEPTH)) / FORD_EASE).clamp(0.0, 1.0);
            if w > 0.0 {
                let level = level_for(r.surface as f32);
                let ground = f64::from(BASE_HEIGHT + f32::from(level) * LEVEL_HEIGHT);
                r.surface += (ground - FORD_BELOW - r.surface) * w;
                r.ford = r.depth <= shallow;
            }
        }
        // Downstream from each waterfall, how far.
        let order: Vec<usize> = if down > 0.0 {
            (0..n).collect()
        } else {
            (0..n).rev().collect()
        };
        let mut run = f64::INFINITY;
        let mut last: Option<V> = None;
        for k in order {
            if let Some(q) = last {
                let (dx, dz) = (out[k].p[0] - q[0], out[k].p[1] - q[1]);
                run += (dx * dx + dz * dz).sqrt();
            }
            if out[k].falls {
                run = 0.0;
            }
            out[k].below_falls = run;
            last = Some(out[k].p);
        }
        out
    }
}

/// A stretch of a river between two control points that drops at least [`FALL_DROP`] and
/// yet does not fall: too gentle for a waterfall, too steep to read as a river.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Steep {
    /// The control points it runs between.
    pub from: usize,
    pub to: usize,
    /// How far its surface drops, and along how much of the course, metres.
    pub drop: f64,
    pub run: f64,
}

impl River {
    /// Its stretches that drop at least [`FALL_DROP`] without falling anywhere.
    pub fn steep_stretches(&self) -> Vec<Steep> {
        let curve: Vec<Sample> = outline::sample(&self.points, &self.sharp, false);
        let course = self.course();
        let mut out = Vec::new();
        for i in 0..self.points.len().saturating_sub(1) {
            let ks: Vec<usize> = (0..curve.len())
                .filter(|&k| curve[k].segment == i)
                .collect();
            let (Some(&first), Some(&last)) = (ks.first(), ks.last()) else {
                continue;
            };
            let end = (last + 1).min(curve.len() - 1);
            let run: f64 = (first..end)
                .map(|k| {
                    let (a, b) = (curve[k].p, curve[k + 1].p);
                    ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt()
                })
                .sum();
            let drop = (value(&self.surface, i, 0.0) - value(&self.surface, i + 1, 0.0)).abs();
            let falls = (first..=end).any(|k| course.get(k).is_some_and(|r| r.falls));
            if drop >= FALL_DROP && !falls {
                out.push(Steep {
                    from: i,
                    to: i + 1,
                    drop,
                    run,
                });
            }
        }
        out
    }
}

/// The water a river makes of a cell or at a vertex.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Wet {
    /// Which river (its index).
    pub river: usize,
    /// How far from the river's middle, metres.
    pub off: f64,
    pub surface: f32,
    pub bed: f32,
    pub depth: f32,
    pub dir: [f32; 2],
    pub slope: f32,
    pub falls: bool,
    /// 0–1: white water.
    pub foam: f32,
}

/// What the map's rivers make: per cell its river's water (cells whose middle lies within
/// the river's width) and per vertex the surface and bed (vertices within a metre past
/// it), keyed by index (`z × side + x`, halo included); the later river wins where two
/// meet, the nearer middle within one.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Carved {
    pub cells: BTreeMap<u32, Wet>,
    pub vertices: BTreeMap<u32, Wet>,
}

/// Lays `wet` where the course from `a` to `b` passes within `reach(half)` of points of a
/// lattice `n` per side (offset `o` from its world origin at −[`MAP_HALO`]).
fn carve_into(
    map: &mut BTreeMap<u32, Wet>,
    course: &[Reach],
    river: usize,
    n: i64,
    o: f64,
    reach: impl Fn(f64) -> f64,
) {
    let halo = f64::from(MAP_HALO);
    for k in 0..course.len().saturating_sub(1) {
        let (a, b) = (course[k], course[k + 1]);
        let r = reach(a.half.max(b.half));
        let (ax, az) = (a.p[0] + halo - o, a.p[1] + halo - o);
        let (bx, bz) = (b.p[0] + halo - o, b.p[1] + halo - o);
        let x0 = ((ax.min(bx) - r).floor() as i64).clamp(0, n - 1);
        let x1 = ((ax.max(bx) + r).ceil() as i64).clamp(0, n - 1);
        let z0 = ((az.min(bz) - r).floor() as i64).clamp(0, n - 1);
        let z1 = ((az.max(bz) + r).ceil() as i64).clamp(0, n - 1);
        let (ex, ez) = (bx - ax, bz - az);
        let len2 = ex * ex + ez * ez;
        for z in z0..=z1 {
            for x in x0..=x1 {
                let (px, pz) = (x as f64, z as f64);
                let u = if len2 > 0.0 {
                    (((px - ax) * ex + (pz - az) * ez) / len2).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let (qx, qz) = (ax + ex * u - px, az + ez * u - pz);
                let d = (qx * qx + qz * qz).sqrt();
                let half = a.half + (b.half - a.half) * u;
                if d > reach(half) {
                    continue;
                }
                let key = (z * n + x) as u32;
                if map
                    .get(&key)
                    .is_some_and(|w| w.river == river && w.off <= d)
                {
                    continue;
                }
                let lerp = |p: f64, q: f64| p + (q - p) * u;
                let surface = lerp(a.surface, b.surface);
                let depth = lerp(a.depth, b.depth);
                let falls = a.falls || b.falls;
                let below = lerp(a.below_falls, b.below_falls);
                let foam = if falls {
                    0.8
                } else if below < FOAM_REACH {
                    1.0 - below / FOAM_REACH
                } else {
                    0.0
                };
                let dir = if u < 0.5 { a.dir } else { b.dir };
                map.insert(
                    key,
                    Wet {
                        river,
                        off: d,
                        surface: surface as f32,
                        bed: (surface - depth) as f32,
                        depth: depth as f32,
                        dir: [dir[0] as f32, dir[1] as f32],
                        slope: lerp(a.slope, b.slope) as f32,
                        falls,
                        foam: foam as f32,
                    },
                );
            }
        }
    }
}

/// What `rivers` make on a map of `side` cells a side (halo included). The last result
/// is kept per thread: an editor's stroke lays the same rivers again at every step (and
/// twice, for the blocks before and after it), and carving costs milliseconds.
pub fn carve(rivers: &[River], side: u32) -> Carved {
    thread_local! {
        static LAST: std::cell::RefCell<Option<(Vec<River>, u32, Carved)>> =
            const { std::cell::RefCell::new(None) };
    }
    let kept = LAST.with_borrow(|last| {
        last.as_ref()
            .filter(|(r, s, _)| *s == side && r.as_slice() == rivers)
            .map(|(_, _, carved)| carved.clone())
    });
    if let Some(carved) = kept {
        return carved;
    }
    let out = carve_anew(rivers, side);
    LAST.set(Some((rivers.to_vec(), side, out.clone())));
    out
}

fn carve_anew(rivers: &[River], side: u32) -> Carved {
    let _span = tracing::info_span!("rivers_carve").entered();
    let mut out = Carved::default();
    let n = i64::from(side);
    for (i, river) in rivers.iter().enumerate() {
        let course = river.course();
        // Cells by their middles (half a cell in), vertices by their corners.
        carve_into(&mut out.cells, &course, i, n, 0.5, |half| half);
        carve_into(&mut out.vertices, &course, i, n + 1, 0.0, |half| half + 1.0);
    }
    out
}

/// `water-flow.grid` with `carved`'s rivers flowing in it and every other cell still.
pub fn flow_grid(carved: &Carved, side: u32, before: &[u8]) -> Vec<u8> {
    let cells = (side * side) as usize;
    let mut out = [128u8, 128, 0, 0].repeat(cells);
    if before.len() == out.len() {
        for i in 0..cells {
            out[i * 4 + 3] = before[i * 4 + 3];
        }
    }
    for (&i, w) in &carved.cells {
        let i = i as usize;
        if i >= cells {
            continue;
        }
        let speed = if w.falls {
            1.0
        } else {
            (0.3 + w.slope * 4.0).clamp(0.3, 1.0)
        };
        let byte = |v: f32| (128.0 + v * speed * 127.0).round().clamp(1.0, 255.0) as u8;
        out[i * 4] = byte(w.dir[0]);
        out[i * 4 + 1] = byte(w.dir[1]);
        out[i * 4 + 2] = (w.foam.clamp(0.0, 1.0) * 255.0).round() as u8;
    }
    out
}
