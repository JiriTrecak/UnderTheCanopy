//! Hills: closed curves raising or sinking the sculpted shape (D122) inside them.

use crate::map::MAP_HALO;
use crate::map::blocks::Blocks;
use crate::map::outline;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// A hill: a closed curve raising (or, below zero, sinking) the shape inside it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Hill {
    pub id: String,
    /// Control points in world metres (x, z), a closed loop.
    pub points: Vec<[f32; 2]>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sharp: Vec<usize>,
    /// How far it raises the ground inside, metres (±6, D122's range).
    pub height: f32,
    /// How far in from its curve it reaches its height, metres.
    pub falloff: f32,
}

impl Eq for Hill {}

/// The highest (and, below zero, deepest) hill, metres.
pub const HILL_RANGE: f32 = 6.0;
/// How far a hill eases out to nothing before a locked corner (water, ice, a ramp, a
/// void), metres.
pub const LOCK_FADE: f64 = 3.0;

fn smoothstep(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

impl Blocks {
    /// What the hills add to the shape at every corner (`corners()²`, centimetres), eased
    /// out before locked corners; `None` without hills.
    pub fn hill_offsets(&self) -> Option<Vec<i32>> {
        if self.curves.hills.is_empty() {
            return None;
        }
        let _span = tracing::info_span!("blocks_hills").entered();
        let n = self.corners() as i64;
        let halo = f64::from(MAP_HALO);
        let mut sum = vec![0.0f64; (n * n) as usize];
        let mut reach: Option<(i64, i64, i64, i64)> = None;
        for hill in &self.curves.hills {
            let curve = outline::sample(&hill.points, &hill.sharp, true);
            let m = curve.len();
            if m < 3 {
                continue;
            }
            let falloff = f64::from(hill.falloff).max(0.01);
            let (mut bx0, mut bz0, mut bx1, mut bz1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
            for s in &curve {
                bx0 = bx0.min(s.p[0]);
                bz0 = bz0.min(s.p[1]);
                bx1 = bx1.max(s.p[0]);
                bz1 = bz1.max(s.p[1]);
            }
            let i0 = ((bx0 + halo).floor() as i64).clamp(0, n - 1);
            let i1 = ((bx1 + halo).ceil() as i64).clamp(0, n - 1);
            let j0 = ((bz0 + halo).floor() as i64).clamp(0, n - 1);
            let j1 = ((bz1 + halo).ceil() as i64).clamp(0, n - 1);
            reach = Some(match reach {
                Some((a, b, c, d)) => (a.min(i0), b.min(j0), c.max(i1), d.max(j1)),
                None => (i0, j0, i1, j1),
            });
            let w = (i1 - i0 + 1) as usize;
            let h = (j1 - j0 + 1) as usize;
            // Inside: by rows, the curve's crossings.
            let mut inside = vec![false; w * h];
            for row in 0..h {
                let z = (j0 + row as i64) as f64 - halo;
                let mut xs: Vec<f64> = Vec::new();
                for k in 0..m {
                    let (a, b) = (curve[k].p, curve[(k + 1) % m].p);
                    if (a[1] > z) != (b[1] > z) {
                        xs.push(a[0] + (z - a[1]) * (b[0] - a[0]) / (b[1] - a[1]));
                    }
                }
                xs.sort_by(f64::total_cmp);
                for pair in xs.chunks_exact(2) {
                    for col in 0..w {
                        let x = (i0 + col as i64) as f64 - halo;
                        if x > pair[0] && x <= pair[1] {
                            inside[row * w + col] = true;
                        }
                    }
                }
            }
            // How far in from the curve, up to the falloff.
            let mut dist = vec![falloff; w * h];
            for k in 0..m {
                let (a, b) = (curve[k].p, curve[(k + 1) % m].p);
                let (ex, ez) = (b[0] - a[0], b[1] - a[1]);
                let len2 = ex * ex + ez * ez;
                let lo = |v: f64, base: i64, last: i64| {
                    ((v + halo - falloff).floor() as i64).clamp(base, last) - base
                };
                let hi = |v: f64, base: i64, last: i64| {
                    ((v + halo + falloff).ceil() as i64).clamp(base, last) - base
                };
                for row in lo(a[1].min(b[1]), j0, j1)..=hi(a[1].max(b[1]), j0, j1) {
                    for col in lo(a[0].min(b[0]), i0, i1)..=hi(a[0].max(b[0]), i0, i1) {
                        let idx = row as usize * w + col as usize;
                        if !inside[idx] {
                            continue;
                        }
                        let (px, pz) = (
                            (i0 + col) as f64 - halo - a[0],
                            (j0 + row) as f64 - halo - a[1],
                        );
                        let u = if len2 > 0.0 {
                            ((px * ex + pz * ez) / len2).clamp(0.0, 1.0)
                        } else {
                            0.0
                        };
                        let (qx, qz) = (px - ex * u, pz - ez * u);
                        let d = (qx * qx + qz * qz).sqrt();
                        if d < dist[idx] {
                            dist[idx] = d;
                        }
                    }
                }
            }
            let height = f64::from(hill.height.clamp(-HILL_RANGE, HILL_RANGE)) * 100.0;
            for row in 0..h {
                for col in 0..w {
                    let idx = row * w + col;
                    if inside[idx] {
                        let k = ((j0 + row as i64) * n + i0 + col as i64) as usize;
                        sum[k] += height * smoothstep(dist[idx] / falloff);
                    }
                }
            }
        }
        // Eased out before locked corners and placed ramps' ground.
        if let Some((i0, j0, i1, j1)) = reach {
            let fade = LOCK_FADE.ceil() as i64;
            let ramps = self.ramp_ground();
            let locked = |i: i64, j: i64| {
                self.corner_locked(i as i32, j as i32)
                    || ramps
                        .as_ref()
                        .is_some_and(|g| g.at(i as i32, j as i32).is_some())
            };
            let (a0, b0) = ((i0 - fade).max(0), (j0 - fade).max(0));
            let (a1, b1) = ((i1 + fade).min(n - 1), (j1 + fade).min(n - 1));
            let mut near = BTreeMap::<(i64, i64), f64>::new();
            for j in b0..=b1 {
                for i in a0..=a1 {
                    if !locked(i, j) {
                        continue;
                    }
                    for dj in -fade..=fade {
                        for di in -fade..=fade {
                            let (x, z) = (i + di, j + dj);
                            if x < i0 || z < j0 || x > i1 || z > j1 {
                                continue;
                            }
                            let d = ((di * di + dj * dj) as f64).sqrt();
                            let e = near.entry((z, x)).or_insert(f64::INFINITY);
                            if d < *e {
                                *e = d;
                            }
                        }
                    }
                }
            }
            for (&(z, x), &d) in &near {
                sum[(z * n + x) as usize] *= smoothstep(d / LOCK_FADE);
            }
        }
        Some(sum.iter().map(|&v| v.round() as i32).collect())
    }

    /// After the curves changed from `prior`'s: the shape keeps what the brushes made and
    /// takes the hills' offsets now in place of those before (an outline or lake that
    /// changed which corners are locked eases them anew).
    pub fn settle_hills(&mut self, prior: &Blocks) {
        let before = prior.hill_offsets();
        let after = self.hill_offsets();
        if before == after {
            return;
        }
        let n = self.corners();
        let mut shape: Vec<i32> = match &self.shape {
            Some(s) if s.len() == n * n => s.iter().map(|&v| i32::from(v)).collect(),
            _ => vec![0; n * n],
        };
        for (k, v) in shape.iter_mut().enumerate() {
            let old = before
                .as_ref()
                .map_or(0, |b| b.get(k).copied().unwrap_or(0));
            let new = after.as_ref().map_or(0, |a| a.get(k).copied().unwrap_or(0));
            *v += new - old;
        }
        self.shape = if shape.iter().all(|&v| v == 0) {
            None
        } else {
            Some(
                shape
                    .into_iter()
                    .map(|v| v.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16)
                    .collect(),
            )
        };
    }
}
