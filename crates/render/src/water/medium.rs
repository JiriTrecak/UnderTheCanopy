//! The water's level beyond its edge, computed once per world: per terrain vertex the
//! water's level, reaching three vertices past the wet ones, so the surface lies flat on
//! the water's plane in under the banks and walls standing on its edge.

use super::WET_MARGIN;
use crate::terrain::TerrainDesc;

/// The level of vertices with no water near them: far below anything drawn.
pub const NO_WATER: f32 = -30000.0;

/// How many vertices past the wet ones the level reaches.
const REACH: usize = 3;

fn wet(terrain: &TerrainDesc, i: usize) -> bool {
    terrain.heights[i] <= terrain.water[i] + WET_MARGIN
}

/// The water's level per vertex (`vertices²`, row index z; [`NO_WATER`] far from it);
/// `None` when nothing is wet.
pub fn levels(terrain: &TerrainDesc) -> Option<Vec<f32>> {
    let _span = tracing::info_span!("water_levels").entered();
    let n = terrain.vertices() as usize;
    let mut levels = vec![NO_WATER; n * n];
    let mut any = false;
    for (i, level) in levels.iter_mut().enumerate() {
        if wet(terrain, i) {
            *level = terrain.water[i];
            any = true;
        }
    }
    if !any {
        return None;
    }
    // Reach past the wet vertices: each ring takes the highest level next to it.
    for _ in 0..REACH {
        let before = levels.clone();
        for z in 0..n {
            for x in 0..n {
                let i = z * n + x;
                if before[i] > NO_WATER {
                    continue;
                }
                let mut best = before[i];
                for nz in z.saturating_sub(1)..=(z + 1).min(n - 1) {
                    for nx in x.saturating_sub(1)..=(x + 1).min(n - 1) {
                        best = best.max(before[nz * n + nx]);
                    }
                }
                levels[i] = best;
            }
        }
    }
    Some(levels)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 32-cell terrain: water (level 0, bed −3) west of x = 10, a wall's dry foot at
    /// x = 11 sunk behind it, plateau at 6 beyond.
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
        let mut t = crate::water::tests_support::flat(span);
        t.heights = heights;
        t.water = water;
        t
    }

    #[test]
    fn the_level_reaches_past_the_water_to_the_walls() {
        let t = canyon();
        let n = t.vertices() as usize;
        let levels = levels(&t).unwrap();
        assert_eq!(levels[16 * n + 5], 0.0);
        // The dry foot behind the wall and one more vertex take the water's level.
        assert_eq!(levels[16 * n + 11], 0.0);
        assert_eq!(levels[16 * n + 12], 0.0);
        assert_eq!(levels[16 * n + 14], NO_WATER);
        // A dry world has none.
        assert!(super::levels(&crate::water::tests_support::flat(32)).is_none());
    }
}
