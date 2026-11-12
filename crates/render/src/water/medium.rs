//! The water as a medium and the banks around it, computed once per world.
//!
//! - **Medium** ([`WaterMedium`]): per terrain vertex the water's level, its profile
//!   slot and the distance to the nearest bank. `scene_out` (`frame.wgsl`) reads it for every opaque surface: whatever lies
//!   under the level is seen through the water along the view, so a bed, a wall standing
//!   into the water or a wading unit darkens with its real depth behind the surface.
//!   Levels reach three vertices past the wet ones, so walls and banks standing on the
//!   water's edge see the same level as the water in front of them.
//! - **Banks** ([`banks`]): per vertex the vector to the nearest bank (dry ground or the
//!   top of a wall, D125) and that bank's height, which the water's reflections march
//!   against to find the walls standing over them.

use super::{WET_MARGIN, WaterDesc};
use crate::terrain::TerrainDesc;

/// The level of vertices with no water near them: far below anything drawn.
pub const NO_WATER: f32 = -30000.0;

/// How many vertices past the wet ones the level reaches.
const REACH: usize = 3;

/// Per-vertex level and profile slot of a world's water.
#[derive(Debug, Clone, PartialEq)]
pub struct WaterMedium {
    /// `(level, slot)` per vertex, `vertices²`, row index z.
    pub texels: Vec<[f32; 2]>,
    /// The highest water level: surfaces above it are never under water.
    pub top: f32,
    /// [`banks`] of the terrain: the water's body pales towards a bank's foot (D132).
    pub banks: Vec<[f32; 2]>,
}

fn wet(terrain: &TerrainDesc, i: usize) -> bool {
    terrain.heights[i] <= terrain.water[i] + WET_MARGIN
}

impl WaterMedium {
    /// The medium of `terrain`'s water with `water`'s profiles; `None` when nothing is
    /// wet.
    pub fn new(terrain: &TerrainDesc, water: &WaterDesc) -> Option<Self> {
        let _span = tracing::info_span!("water_medium").entered();
        let n = terrain.vertices() as usize;
        let span = terrain.span as usize;
        // A vertex's slot: the profile of a wet cell around it.
        let slot = |x: usize, z: usize| -> f32 {
            let mut found = 0u8;
            for cz in z.saturating_sub(1)..=z.min(span - 1) {
                for cx in x.saturating_sub(1)..=x.min(span - 1) {
                    found = found.max(water.flow[cz * span + cx][3]);
                }
            }
            f32::from(found)
        };
        let mut texels = vec![[NO_WATER, 0.0]; n * n];
        let mut top = f32::MIN;
        for z in 0..n {
            for x in 0..n {
                let i = z * n + x;
                if wet(terrain, i) {
                    texels[i] = [terrain.water[i], slot(x, z)];
                    top = top.max(terrain.water[i]);
                }
            }
        }
        if top == f32::MIN {
            return None;
        }
        // Reach past the wet vertices: each ring takes the highest level next to it.
        for _ in 0..REACH {
            let before = texels.clone();
            for z in 0..n {
                for x in 0..n {
                    let i = z * n + x;
                    if before[i][0] > NO_WATER {
                        continue;
                    }
                    let mut best = before[i];
                    for nz in z.saturating_sub(1)..=(z + 1).min(n - 1) {
                        for nx in x.saturating_sub(1)..=(x + 1).min(n - 1) {
                            let t = before[nz * n + nx];
                            if t[0] > best[0] {
                                best = t;
                            }
                        }
                    }
                    texels[i] = best;
                }
            }
        }
        Some(Self {
            texels,
            top,
            banks: banks(terrain),
        })
    }

    /// The texels as RGBA16F bits: level, slot, the distance to the nearest bank and its
    /// height (how much the wind is kept off the water there, D171).
    pub fn bits(&self) -> Vec<u16> {
        self.texels
            .iter()
            .zip(&self.banks)
            .flat_map(|(t, b)| {
                [
                    super::f16_bits(t[0]),
                    super::f16_bits(t[1]),
                    super::f16_bits(b[0]),
                    super::f16_bits(b[1]),
                ]
            })
            .collect()
    }
}

/// Farthest a bank is looked for (metres).
pub const BANK_REACH: f32 = 64.0;

/// Per vertex the distance to the nearest bank (metres, at most [`BANK_REACH`]) and that
/// bank's height (a distance, not a vector: vectors to opposite banks would average to
/// nothing midway between them): dry ground (its edge lies about half a vertex before the dry
/// vertex) or the flat top of a wall (D125), whose front edge stands on the water's last
/// vertices. Wall tops count at their own height, so a wall's foot sunk behind it never
/// reads as a low shore.
pub fn banks(terrain: &TerrainDesc) -> Vec<[f32; 2]> {
    let _span = tracing::info_span!("water_banks").entered();
    let n = terrain.vertices() as usize;
    let origin = terrain.origin;
    // Seeds: the bank's height and how far its edge lies before it.
    let mut seed: Vec<Option<(f32, f32)>> = vec![None; n * n];
    for (i, s) in seed.iter_mut().enumerate() {
        if terrain.water[i] - terrain.heights[i] <= 0.05 {
            let (x, z) = (i % n, i / n);
            // The highest ground around a dry vertex: a wall's foot sinks behind it.
            let mut high = terrain.heights[i];
            for nz in z.saturating_sub(1)..=(z + 1).min(n - 1) {
                for nx in x.saturating_sub(1)..=(x + 1).min(n - 1) {
                    high = high.max(terrain.heights[nz * n + nx]);
                }
            }
            *s = Some((high, 0.5));
        }
    }
    if let Some(caps) = &terrain.caps {
        for tri in caps.indices.chunks_exact(3) {
            let p = [tri[0], tri[1], tri[2]].map(|k| caps.vertices[k as usize].position);
            let height = p[0][1].max(p[1][1]).max(p[2][1]);
            let (lo_x, hi_x) = (
                p.iter().map(|v| v[0]).fold(f32::MAX, f32::min),
                p.iter().map(|v| v[0]).fold(f32::MIN, f32::max),
            );
            let (lo_z, hi_z) = (
                p.iter().map(|v| v[2]).fold(f32::MAX, f32::min),
                p.iter().map(|v| v[2]).fold(f32::MIN, f32::max),
            );
            let index = |w: f32| (w - origin).clamp(0.0, (n - 1) as f32);
            let (x0, x1) = (index(lo_x - 0.05).ceil(), index(hi_x + 0.05).floor());
            let (z0, z1) = (index(lo_z - 0.05).ceil(), index(hi_z + 0.05).floor());
            let area = (p[1][0] - p[0][0]) * (p[2][2] - p[0][2])
                - (p[2][0] - p[0][0]) * (p[1][2] - p[0][2]);
            if area.abs() < 1e-6 {
                continue;
            }
            for z in z0 as usize..=z1 as usize {
                for x in x0 as usize..=x1 as usize {
                    let (wx, wz) = (origin + x as f32, origin + z as f32);
                    // Barycentric coordinates; a little outside still counts (the
                    // wall's front edge runs through vertices).
                    let edge = |a: [f32; 3], b: [f32; 3]| {
                        ((b[0] - a[0]) * (wz - a[2]) - (wx - a[0]) * (b[2] - a[2])) / area
                    };
                    let (u, v, w) = (edge(p[1], p[2]), edge(p[2], p[0]), edge(p[0], p[1]));
                    if u >= -0.02 && v >= -0.02 && w >= -0.02 {
                        let i = z * n + x;
                        let h = seed[i].map_or(height, |s| s.0.max(height));
                        seed[i] = Some((h, 0.0));
                    }
                }
            }
        }
    }
    // Nearest seed by two raster passes over the 8-neighbourhood (vector propagation).
    let mut nearest: Vec<u32> = (0..n * n)
        .map(|i| {
            if seed[i].is_some() {
                i as u32
            } else {
                u32::MAX
            }
        })
        .collect();
    let dist2 = |i: usize, s: u32| -> f32 {
        if s == u32::MAX {
            return f32::MAX;
        }
        let s = s as usize;
        let dx = (i % n) as f32 - (s % n) as f32;
        let dz = (i / n) as f32 - (s / n) as f32;
        dx * dx + dz * dz
    };
    let forward: [(i32, i32); 4] = [(-1, 0), (-1, -1), (0, -1), (1, -1)];
    let backward: [(i32, i32); 4] = [(1, 0), (1, 1), (0, 1), (-1, 1)];
    for _ in 0..2 {
        for pass in [&forward, &backward] {
            let down = std::ptr::eq(pass, &forward);
            for k in 0..n * n {
                let i = if down { k } else { n * n - 1 - k };
                let (x, z) = ((i % n) as i32, (i / n) as i32);
                let mut best = nearest[i];
                let mut best_d = dist2(i, best);
                for &(dx, dz) in pass {
                    let (nx, nz) = (x + dx, z + dz);
                    if nx < 0 || nz < 0 || nx >= n as i32 || nz >= n as i32 {
                        continue;
                    }
                    let candidate = nearest[nz as usize * n + nx as usize];
                    let d = dist2(i, candidate);
                    if d < best_d {
                        best = candidate;
                        best_d = d;
                    }
                }
                nearest[i] = best;
            }
        }
    }
    let mut field = (0..n * n)
        .map(|i| {
            let s = nearest[i];
            if s == u32::MAX {
                return [BANK_REACH, NO_WATER];
            }
            let (height, before) = seed[s as usize].unwrap_or((NO_WATER, 0.0));
            let d = dist2(i, s).sqrt();
            [(d - before).clamp(0.0, BANK_REACH), height]
        })
        .collect::<Vec<_>>();
    // The banks' heights come vertex by vertex; averaged over their neighbours they
    // change smoothly along a diagonal wall instead of in cell steps.
    for _ in 0..2 {
        let before = field.clone();
        for (i, out) in field.iter_mut().enumerate() {
            let (x, z) = (i % n, i / n);
            let (mut sum, mut count) = (0.0, 0.0);
            for nz in z.saturating_sub(1)..=(z + 1).min(n - 1) {
                for nx in x.saturating_sub(1)..=(x + 1).min(n - 1) {
                    let h = before[nz * n + nx][1];
                    if h > NO_WATER * 0.5 {
                        sum += h;
                        count += 1.0;
                    }
                }
            }
            if count > 0.0 {
                out[1] = sum / count;
            }
        }
    }
    field
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terrain::{CapVertex, WallCaps};

    /// A 32-cell terrain: water (level 0, bed −3) west of x = 10, a wall's top at 6 over
    /// the cell x 10…11 (its front edge at x = 10), plateau at 6 beyond.
    fn canyon() -> TerrainDesc {
        let span = 32u32;
        let n = (span + 1) as usize;
        let mut heights = vec![-3.0; n * n];
        let mut water = vec![0.0; n * n];
        for z in 0..n {
            for x in 0..n {
                if x >= 11 {
                    heights[z * n + x] = 6.0;
                }
                if x == 11 {
                    // The wall's foot sinks behind it, dry.
                    heights[z * n + x] = -3.0;
                    water[z * n + x] = -3.2;
                }
            }
        }
        let caps = WallCaps {
            vertices: vec![
                CapVertex {
                    position: [10.0, 6.0, 0.0],
                    sample: [0.0; 2],
                },
                CapVertex {
                    position: [11.0, 6.0, 0.0],
                    sample: [0.0; 2],
                },
                CapVertex {
                    position: [10.0, 6.0, 32.0],
                    sample: [0.0; 2],
                },
                CapVertex {
                    position: [11.0, 6.0, 32.0],
                    sample: [0.0; 2],
                },
            ],
            indices: vec![0, 2, 1, 1, 2, 3],
        };
        let mut t = crate::water::tests_support::flat(span);
        t.heights = heights;
        t.water = water;
        t.caps = Some(caps);
        t
    }

    #[test]
    fn banks_find_the_wall_top_at_the_water_edge() {
        let t = canyon();
        let n = t.vertices() as usize;
        let b = banks(&t);
        // Four vertices out from the wall: the bank is 4 m east, as high as the wall.
        assert_eq!(b[16 * n + 6], [4.0, 6.0]);
        // On the wall's front edge itself.
        assert_eq!(b[16 * n + 10], [0.0, 6.0]);
    }

    #[test]
    fn the_level_reaches_past_the_water_to_the_walls() {
        let t = canyon();
        let n = t.vertices() as usize;
        let water = WaterDesc::still(crate::water::tests_support::profile(), t.span);
        let m = WaterMedium::new(&t, &water).unwrap();
        assert_eq!(m.top, 0.0);
        assert_eq!(m.texels[16 * n + 5][0], 0.0);
        // The dry foot behind the wall and one more vertex take the water's level.
        assert_eq!(m.texels[16 * n + 11][0], 0.0);
        assert_eq!(m.texels[16 * n + 12][0], 0.0);
        assert_eq!(m.texels[16 * n + 14][0], NO_WATER);
        // And the banks ride along: level, slot, distance to the bank and its height.
        let bits = m.bits();
        let at = (16 * n + 6) * 4;
        assert_eq!(
            bits[at..at + 3],
            [0.0, 0.0, 4.0].map(crate::water::f16_bits)
        );
    }
}
