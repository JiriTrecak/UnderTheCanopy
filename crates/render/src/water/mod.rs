//! Water (renderer §4.6, D182): Unreal's Single Layer Water over the terrain's wet cells.
//!
//! - **Data**: the terrain's per-vertex bed and water heights and the water's material
//!   ([`UnrealWater`]: the map's chosen water profile, else its biome's).
//! - **Surface**: one vertex per world unit over the cells the old game drew (a cell is
//!   wet when its centre or a corner lies within 0.15 of the water), flat on the water's
//!   level, in 32-cell chunks culled on the CPU.
//! - **Look** (`water.wgsl`): the surface only reflects; under it the scene the opaque
//!   pass left is refracted, dimmed through the water's depth and lit by the sun scattered
//!   in it ([`gpu::WaterGpu::set_behind`]).

pub mod gpu;
pub mod medium;

use crate::terrain::{CHUNK, TerrainDesc};

/// The surface things lie on: water and walking heights (the ground, or a deck).
pub trait SurfaceField {
    /// Water surface at a world position (below the ground where dry).
    fn water(&self, x: f32, z: f32) -> f32;
    /// Height of `surface` at a world position (0: the ground; other values are the
    /// caller's, such as bridge decks).
    fn walk(&self, x: f32, z: f32, surface: u32) -> f32;
}

/// The water of a world, beside its terrain (whose bed and water heights it uses).
#[derive(Debug, Clone, PartialEq)]
pub struct WaterDesc {
    /// Its material.
    pub unreal: UnrealWater,
    /// How the water flows, per terrain cell (`span²`, row index z), 4 bytes each: x and z
    /// (128 still, ±127 the fastest), foam (0–255), unused; empty where nothing flows. A
    /// river's surface slopes and its ripples run with it; where it falls steeply
    /// (a waterfall) or its foam is high the water turns white (D191).
    pub flow: Vec<u8>,
}

/// Unreal's Single Layer Water (D182, `water.wgsl`): a water material's values in metres.
/// The surface only reflects; under it the scene behind is refracted, dimmed through the
/// water's depth and lit by the sun scattered in it.
#[derive(Debug, Clone, PartialEq)]
pub struct UnrealWater {
    /// Per metre, linear.
    pub absorption: [f32; 3],
    pub scattering: [f32; 3],
    /// The scattering's anisotropy (Henyey-Greenstein g).
    pub anisotropy: f32,
    /// The refraction index near and from `refraction_distance` metres on.
    pub refraction_near: f32,
    pub refraction_far: f32,
    pub refraction_distance: f32,
    pub roughness: f32,
    /// The roughness towards grazing.
    pub fresnel_roughness: f32,
    /// Unreal's specular (0.5 the usual: F0 4 %).
    pub specular: f32,
    /// The ripples' normal map (pack entry; red and green its slopes).
    pub ripples: String,
    /// The ripples' tile near and far (metres), where far starts and the distance it comes
    /// in over.
    pub ripple_near: f32,
    pub ripple_far: f32,
    pub ripple_far_start: f32,
    pub ripple_far_length: f32,
    /// The ripples' strength near the eye, the distant normal's strength at Fresnel 0 and 1,
    /// and that Fresnel's power.
    pub ripple_strength: f32,
    pub distant_strength: [f32; 2],
    pub distant_power: f32,
    /// The ripples' scroll (tiles a second / 10).
    pub ripple_speed: f32,
    /// The normals' bend towards the view's forward axis.
    pub bend: f32,
    /// Light the water gives off (D195): linear colour times its intensity, and the metres
    /// of depth it falls to a third over.
    pub glow: [f32; 4],
}

/// Water within this height above the ground still counts as water (old 0.15).
pub const WET_MARGIN: f32 = 0.15;

/// The drawn cells, chunk by chunk: index ranges into one buffer of absolute vertex
/// indices (two triangles per wet cell), and each chunk's height range.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct WaterMesh {
    pub indices: Vec<u32>,
    /// Per chunk (row-major, `chunks²`): first index and count.
    pub ranges: Vec<(u32, u32)>,
    /// Per chunk: lowest and highest water level of its wet cells.
    pub levels: Vec<[f32; 2]>,
    pub chunks: u32,
}

impl WaterMesh {
    /// Cells the old water drew: wet at the centre (bilinear ground and water) or at any
    /// corner, over the terrain's own water heights.
    pub fn build(terrain: &TerrainDesc) -> Self {
        Self::build_on(terrain, &terrain.water)
    }

    /// The cells to draw over the surface `levels` (per vertex; [`medium::NO_WATER`]
    /// where there is none): wet at the centre or at a corner, and with a level at every
    /// corner, so a cell's surface lies flat on the water's plane and never dives to a
    /// dry vertex's height (the glass sheets once seen along banks and walls).
    pub fn build_on(terrain: &TerrainDesc, levels: &[f32]) -> Self {
        let span = terrain.span as usize;
        let w = span + 1;
        let chunks = terrain.span / CHUNK;
        let wet_vertex = |i: usize| terrain.heights[i] <= levels[i] + WET_MARGIN;
        let has_level = |i: usize| levels[i] > medium::NO_WATER * 0.5;
        let mut mesh = Self {
            chunks,
            ..Default::default()
        };
        for cz in 0..chunks as usize {
            for cx in 0..chunks as usize {
                let start = mesh.indices.len() as u32;
                let mut range = [f32::MAX, f32::MIN];
                for z in cz * CHUNK as usize..(cz + 1) * CHUNK as usize {
                    for x in cx * CHUNK as usize..(cx + 1) * CHUNK as usize {
                        let a = z * w + x;
                        let corners = [a, a + 1, a + w, a + w + 1];
                        let centre_ground =
                            corners.iter().map(|&i| terrain.heights[i]).sum::<f32>() / 4.0;
                        if !corners.iter().all(|&i| has_level(i)) {
                            continue;
                        }
                        let centre_water = corners.iter().map(|&i| levels[i]).sum::<f32>() / 4.0;
                        let wet = centre_ground <= centre_water + WET_MARGIN
                            || corners.iter().any(|&i| wet_vertex(i));
                        if !wet {
                            continue;
                        }
                        for &i in &corners {
                            range[0] = range[0].min(levels[i]);
                            range[1] = range[1].max(levels[i]);
                        }
                        let [a, b, c, d] = corners.map(|i| i as u32);
                        mesh.indices.extend_from_slice(&[a, c, b, b, c, d]);
                    }
                }
                mesh.ranges.push((start, mesh.indices.len() as u32 - start));
                mesh.levels.push(range);
            }
        }
        mesh
    }

    /// Wet cells drawn.
    pub fn cells(&self) -> usize {
        self.indices.len() / 6
    }

    /// Index ranges to draw for the chunks `visible` says are in view, merged where
    /// they are contiguous.
    pub fn draw_ranges(&self, mut visible: impl FnMut(usize) -> bool, out: &mut Vec<(u32, u32)>) {
        out.clear();
        for (c, &(start, count)) in self.ranges.iter().enumerate() {
            if count == 0 || !visible(c) {
                continue;
            }
            match out.last_mut() {
                Some(last) if last.0 + last.1 == start => last.1 += count,
                _ => out.push((start, count)),
            }
        }
    }
}

/// Per-vertex surface level: the water's plane reaching in under the banks and walls round
/// it ([`medium::levels`]), else the terrain's own water height.
pub fn vertex_levels(terrain: &TerrainDesc) -> Vec<f32> {
    medium::levels(terrain).unwrap_or_else(|| terrain.water.clone())
}

/// Half-precision bits of `v` (round to nearest even; no denormal output below 2⁻¹⁴).
pub fn f16_bits(v: f32) -> u16 {
    let bits = v.to_bits();
    let sign = ((bits >> 16) & 0x8000) as u16;
    let exponent = ((bits >> 23) & 0xff) as i32 - 127 + 15;
    let mantissa = bits & 0x7f_ffff;
    if exponent <= 0 {
        return sign;
    }
    if exponent >= 31 {
        return sign | 0x7c00;
    }
    let mut half = (exponent as u32) << 10 | (mantissa >> 13);
    let rest = mantissa & 0x1fff;
    if rest > 0x1000 || (rest == 0x1000 && half & 1 == 1) {
        half += 1;
    }
    sign | half as u16
}

impl SurfaceField for TerrainDesc {
    /// Bilinear water surface (old `cellWaterAt`).
    fn water(&self, x: f32, z: f32) -> f32 {
        let fx = (x - self.origin).clamp(0.0, self.span as f32);
        let fz = (z - self.origin).clamp(0.0, self.span as f32);
        let (x0, z0) = (fx.floor(), fz.floor());
        let (tx, tz) = (fx - x0, fz - z0);
        let last = self.span as usize;
        let (x0, z0) = (x0 as usize, z0 as usize);
        let (x1, z1) = ((x0 + 1).min(last), (z0 + 1).min(last));
        let w = self.vertices() as usize;
        let at = |x: usize, z: usize| self.water[z * w + x];
        (at(x0, z0) * (1.0 - tx) + at(x1, z0) * tx) * (1.0 - tz)
            + (at(x0, z1) * (1.0 - tx) + at(x1, z1) * tx) * tz
    }

    /// The ground; the terrain knows no other surfaces.
    fn walk(&self, x: f32, z: f32, _surface: u32) -> f32 {
        self.sample(x, z)
    }
}

#[cfg(test)]
pub(crate) mod tests_support {
    use super::*;
    use crate::terrain::{LayerKind, PAINT_PER_CELL, TerrainLayer};

    /// A dry, flat terrain of `span` cells, vertex 0 at the origin.
    pub fn flat(span: u32) -> TerrainDesc {
        let w = (span + 1) as usize;
        TerrainDesc {
            span,
            origin: 0.0,
            water: vec![-1.0; w * w],
            heights: vec![0.0; w * w],
            layers: vec![TerrainLayer {
                kind: LayerKind::Base { tiling: 1.0 },
                albedo: String::new(),
                normal: String::new(),
                tint: [1.0; 3],
                frame: crate::terrain::IDENTITY_FRAME,
                mask: vec![0; ((span * PAINT_PER_CELL + 1) as usize).pow(2)],
            }],
            shade: None,
            overlay: None,
            abyss: None,
            caps: None,
            rocks: None,
            grass: None,
            lit: None,
            walkable: None,
            picture: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 64-cell terrain: a lake (bed −1, water 0) in the west half, dry land at 1 in
    /// the east half.
    fn terrain() -> TerrainDesc {
        let mut t = tests_support::flat(64);
        let w = 65;
        t.origin = -16.0;
        t.water = vec![0.0; w * w];
        t.heights = vec![1.0; w * w];
        for z in 0..w {
            for x in 0..=20 {
                t.heights[z * w + x] = -1.0;
            }
        }
        t
    }

    #[test]
    fn the_mesh_covers_wet_cells_and_the_shore_row() {
        let t = terrain();
        let mesh = WaterMesh::build(&t);
        assert_eq!(mesh.chunks, 2);
        // Columns 0–19 are wet everywhere; column 20 has wet west corners (the shore
        // row); column 21 and beyond are dry.
        assert_eq!(mesh.cells(), 21 * 64);
        let w = t.vertices();
        assert!(mesh.indices.iter().all(|&i| i % w <= 21));
        // Only the western chunks have water.
        assert_eq!(mesh.ranges[1].1, 0);
        assert_eq!(mesh.ranges[3].1, 0);
        assert_eq!(mesh.levels[0], [0.0, 0.0]);
        // Contiguous visible chunks merge into one draw; hidden ones split it.
        let mut out = Vec::new();
        mesh.draw_ranges(|_| true, &mut out);
        assert_eq!(out, vec![(0, mesh.indices.len() as u32)]);
        mesh.draw_ranges(|c| c != 0, &mut out);
        assert_eq!(out, vec![mesh.ranges[2]]);
    }

    #[test]
    fn half_floats_round_trip() {
        for (v, bits) in [
            (0.0f32, 0u16),
            (1.0, 0x3c00),
            (-2.0, 0xc000),
            (0.5, 0x3800),
            (65504.0, 0x7bff),
        ] {
            assert_eq!(f16_bits(v), bits, "{v}");
        }
        // 1 + 2⁻¹¹ is exactly between two halves and rounds to even.
        assert_eq!(f16_bits(1.0 + 2f32.powi(-11)), 0x3c00);
        assert_eq!(f16_bits(1.0 + 3.0 * 2f32.powi(-11)), 0x3c02);
    }

    #[test]
    fn the_terrain_answers_water_queries() {
        let t = terrain();
        assert_eq!(t.water(0.0, 0.0), 0.0);
        assert_eq!(t.walk(-10.0, 5.0, 0), -1.0);
        assert_eq!(t.walk(40.0, 5.0, 3), 1.0);
    }
}
