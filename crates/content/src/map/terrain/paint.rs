//! The painted ground (D188): smooth weights of the biome's ground layers, as Unreal's
//! landscape layers are painted, in place of a layer index per cell.
//!
//! `terrain/paint.grid` holds `u8` weights (0–255) [`PAINT_PER_CELL`] times per cell along
//! each side, sample (`i`, `j`) at world (`-MAP_HALO + i / 2`, `-MAP_HALO + j / 2`): cell
//! corners, the middles of their edges and the cells' middles, halo included. Its rows are
//! slices of `side` rows each, one per ground layer after the base: slice `k` is the biome's
//! layer `k + 1` (its `terrain` layers in order: soil, grass, dirt, waterbed, stones, rock,
//! then the extras). The base takes what the layers leave (255 less their sum); where the
//! layers sum past 255 they share the sample by their weights and the base shows nowhere.
//! Absent means the base everywhere. Render only: the simulation never reads it.

use super::MAP_HALO;
use super::grid::Grid;

/// Samples per cell along each side.
pub const PAINT_PER_CELL: u32 = 2;

/// Samples per side of a map of `size` cells.
pub fn side(size: u32) -> usize {
    ((size + 2 * MAP_HALO) * PAINT_PER_CELL + 1) as usize
}

/// The painted layers' weights (slice `k`: the biome's layer `k + 1`), `side²` each.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Paint {
    pub side: usize,
    pub layers: Vec<Vec<u8>>,
}

impl Paint {
    /// Nothing painted on a map of `size` cells, with room for `layers` layers.
    pub fn empty(size: u32, layers: usize) -> Self {
        let side = side(size);
        Self {
            side,
            layers: vec![vec![0; side * side]; layers],
        }
    }

    /// The weights a grid holds for a map of `size` cells.
    pub fn decode(grid: &Grid, size: u32) -> Result<Self, String> {
        let side = side(size);
        let slice = side * side;
        if !grid.0.len().is_multiple_of(slice) {
            return Err(format!(
                "{} samples are not whole {side}×{side} layers",
                grid.0.len()
            ));
        }
        Ok(Self {
            side,
            layers: grid.0.chunks_exact(slice).map(<[u8]>::to_vec).collect(),
        })
    }

    pub fn encode(&self) -> Grid {
        // Trailing layers nobody paints are left out.
        let used = self
            .layers
            .iter()
            .rposition(|l| l.iter().any(|&v| v != 0))
            .map_or(0, |k| k + 1);
        Grid(self.layers[..used].concat())
    }

    /// The grid's height in samples (the slices stacked).
    pub fn rows(grid: &Grid, size: u32) -> u32 {
        let side = side(size);
        (grid.0.len() / side) as u32
    }

    /// The weight of biome layer `layer` (1-based: 0 is the base) at sample `i`, 0–255.
    pub fn weight(&self, layer: usize, i: usize) -> u8 {
        match layer {
            0 => 255u32.saturating_sub(self.layers.iter().map(|l| u32::from(l[i])).sum()) as u8,
            n => self.layers.get(n - 1).map_or(0, |l| l[i]),
        }
    }

    /// Makes room for biome layer `layer` (1-based).
    pub fn ensure(&mut self, layer: usize) {
        while self.layers.len() < layer {
            self.layers.push(vec![0; self.side * self.side]);
        }
    }

    /// The world position (x, z) of sample (`i`, `j`).
    pub fn at(i: usize, j: usize) -> [f32; 2] {
        let step = 1.0 / PAINT_PER_CELL as f32;
        let halo = MAP_HALO as f32;
        [i as f32 * step - halo, j as f32 * step - halo]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weights_survive_their_grid_and_the_base_takes_the_rest() {
        let mut paint = Paint::empty(32, 0);
        paint.ensure(3);
        paint.layers[0][5] = 100;
        paint.layers[2][5] = 55;
        let grid = paint.encode();
        let back = Paint::decode(&grid, 32).unwrap();
        assert_eq!(back.layers.len(), 3);
        assert_eq!(back.weight(1, 5), 100);
        assert_eq!(back.weight(3, 5), 55);
        assert_eq!(back.weight(0, 5), 100);
        assert_eq!(back.weight(0, 6), 255);
        assert!(Paint::decode(&Grid(vec![0; 7]), 32).is_err());
    }
}
