//! The geometry and chances the map tools share: distances to a stroke, whether a point
//! lies in a lasso, SplitMix64 chances and the field that keeps laid pieces apart. What
//! the brushes lay is made with these, so a change here changes what existing strokes
//! and patches lay again.

use glam::Vec2;
use std::collections::HashMap;

/// Chances that come the same on every machine (SplitMix64), one stream for each point
/// of a stroke or cell of a patch.
pub(crate) struct Chance(u64);

impl Chance {
    pub(crate) fn new(seed: u64, stream: u64) -> Self {
        let mut chance = Chance(seed ^ stream.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        chance.next();
        chance
    }

    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// From 0 up to, not including, 1.
    pub(crate) fn unit(&mut self) -> f32 {
        (self.next() >> 40) as f32 / (1u64 << 24) as f32
    }
}

/// A piece lying in a [`Field`]: its place, its reach and its group.
pub(crate) type Lying = (f32, f32, f32, usize);

/// Where laid pieces lie, by group, for keeping new ones off those of their group: two
/// pieces of one group keep `spacing` times their reaches apart.
pub(crate) struct Field {
    cell: f32,
    spacing: f32,
    cells: HashMap<(i32, i32), Vec<Lying>>,
}

impl Field {
    /// A field of cells `cell` across (twice the widest spacing to come at least).
    pub(crate) fn new(cell: f32, spacing: f32) -> Self {
        Self {
            cell,
            spacing,
            cells: HashMap::new(),
        }
    }

    fn key(&self, x: f32, z: f32) -> (i32, i32) {
        (
            (x / self.cell).floor() as i32,
            (z / self.cell).floor() as i32,
        )
    }

    pub(crate) fn add(&mut self, x: f32, z: f32, r: f32, group: usize) {
        self.cells
            .entry(self.key(x, z))
            .or_default()
            .push((x, z, r, group));
    }

    /// Whether a piece of `group` reaching `r` may lie at (`x`, `z`).
    pub(crate) fn free(&self, x: f32, z: f32, r: f32, group: usize) -> bool {
        let (cx, cz) = self.key(x, z);
        for dz in -1..=1 {
            for dx in -1..=1 {
                for &(ox, oz, or, other) in
                    self.cells.get(&(cx + dx, cz + dz)).into_iter().flatten()
                {
                    let near = self.spacing * (r + or);
                    if other == group && (ox - x).powi(2) + (oz - z).powi(2) < near * near {
                        return false;
                    }
                }
            }
        }
        true
    }
}

/// How far (`x`, `z`) is from the line through `path` (what the Detail and Scatter
/// brushes lay and erase by).
pub(crate) fn distance(path: &[[f32; 2]], x: f32, z: f32) -> f32 {
    let to = |a: [f32; 2], b: [f32; 2]| {
        let (dx, dz) = (b[0] - a[0], b[1] - a[1]);
        let length = dx * dx + dz * dz;
        let t = if length > 1e-6 {
            (((x - a[0]) * dx + (z - a[1]) * dz) / length).clamp(0.0, 1.0)
        } else {
            0.0
        };
        (x - a[0] - dx * t).hypot(z - a[1] - dz * t)
    };
    match path {
        [] => f32::INFINITY,
        [only] => to(*only, *only),
        _ => path
            .windows(2)
            .map(|w| to(w[0], w[1]))
            .fold(f32::INFINITY, f32::min),
    }
}

/// The distance from `p` to the polyline `path` (what the block and Shape brushes cover).
pub(crate) fn to_path(p: Vec2, path: &[[f32; 2]]) -> f32 {
    match path {
        [] => f32::MAX,
        [only] => p.distance(Vec2::from_array(*only)),
        _ => path
            .windows(2)
            .map(|w| {
                let (a, b) = (Vec2::from_array(w[0]), Vec2::from_array(w[1]));
                let ab = b - a;
                let t = ((p - a).dot(ab) / ab.length_squared().max(1e-6)).clamp(0.0, 1.0);
                p.distance(a + ab * t)
            })
            .fold(f32::MAX, f32::min),
    }
}
