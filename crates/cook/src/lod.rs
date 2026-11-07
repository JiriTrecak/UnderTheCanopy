//! How far a hand-made level of detail strays from its full mesh: the symmetric
//! deviation between two triangle soups, sampled at their corners and centres (the
//! measure the renderer switches cooked levels by, so hand-made ones switch alike).

use crate::math::Vec3;

/// The largest distance from a sample of either surface to the other surface. Samples
/// are each triangle's corners and centre. 0 when either is empty.
pub fn deviation(a: &[[Vec3; 3]], b: &[[Vec3; 3]]) -> f64 {
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    one_way(a, &Grid::new(b)).max(one_way(b, &Grid::new(a)))
}

fn one_way(samples: &[[Vec3; 3]], surface: &Grid) -> f64 {
    let mut worst = 0.0f64;
    for t in samples {
        let centre = std::array::from_fn(|k| (t[0][k] + t[1][k] + t[2][k]) / 3.0);
        for p in [t[0], t[1], t[2], centre] {
            worst = worst.max(surface.distance(p, worst));
        }
    }
    worst
}

/// Triangles bucketed into a uniform grid of cubes over their bounds.
struct Grid<'a> {
    triangles: &'a [[Vec3; 3]],
    min: Vec3,
    cell: f64,
    dims: [usize; 3],
    cells: Vec<Vec<u32>>,
}

impl<'a> Grid<'a> {
    fn new(triangles: &'a [[Vec3; 3]]) -> Self {
        let (mut min, mut max) = ([f64::MAX; 3], [f64::MIN; 3]);
        for p in triangles.iter().flatten() {
            for k in 0..3 {
                min[k] = min[k].min(p[k]);
                max[k] = max[k].max(p[k]);
            }
        }
        let extent: Vec3 = std::array::from_fn(|k| (max[k] - min[k]).max(1e-9));
        // About two triangles a cell when spread over a surface.
        let cells_wanted = (triangles.len() as f64 * 0.5).clamp(1.0, 64.0 * 64.0 * 64.0);
        let area = extent[0] * extent[1] + extent[1] * extent[2] + extent[0] * extent[2];
        let cell = (area / cells_wanted)
            .sqrt()
            .max(extent.iter().copied().fold(0.0, f64::max) / 64.0);
        let dims = extent.map(|e| ((e / cell).ceil() as usize).clamp(1, 64));
        let mut cells = vec![Vec::new(); dims[0] * dims[1] * dims[2]];
        let grid = Self {
            triangles,
            min,
            cell,
            dims,
            cells: Vec::new(),
        };
        for (i, t) in triangles.iter().enumerate() {
            let lo = grid.coords(std::array::from_fn(|k| t[0][k].min(t[1][k]).min(t[2][k])));
            let hi = grid.coords(std::array::from_fn(|k| t[0][k].max(t[1][k]).max(t[2][k])));
            for z in lo[2]..=hi[2] {
                for y in lo[1]..=hi[1] {
                    for x in lo[0]..=hi[0] {
                        cells[grid.index([x, y, z])].push(i as u32);
                    }
                }
            }
        }
        Self { cells, ..grid }
    }

    fn coords(&self, p: Vec3) -> [usize; 3] {
        std::array::from_fn(|k| {
            (((p[k] - self.min[k]) / self.cell).floor().max(0.0) as usize).min(self.dims[k] - 1)
        })
    }

    fn index(&self, [x, y, z]: [usize; 3]) -> usize {
        (z * self.dims[1] + y) * self.dims[0] + x
    }

    /// The distance from `p` to the nearest triangle, searching rings of cells outward
    /// until no nearer triangle can remain. A distance at most `enough` may stop early
    /// with any value up to `enough` (the caller keeps a maximum).
    fn distance(&self, p: Vec3, enough: f64) -> f64 {
        let centre = self.coords(p);
        let mut best = f64::MAX;
        let reach = *self.dims.iter().max().unwrap_or(&1);
        for ring in 0..=reach {
            let r = ring as isize;
            for dz in -r..=r {
                for dy in -r..=r {
                    for dx in -r..=r {
                        if dx.abs().max(dy.abs()).max(dz.abs()) != r {
                            continue;
                        }
                        let c = [
                            centre[0] as isize + dx,
                            centre[1] as isize + dy,
                            centre[2] as isize + dz,
                        ];
                        if (0..3).any(|k| c[k] < 0 || c[k] >= self.dims[k] as isize) {
                            continue;
                        }
                        let cell = self.index(c.map(|v| v as usize));
                        for &t in &self.cells[cell] {
                            best = best.min(point_triangle(p, &self.triangles[t as usize]));
                        }
                    }
                }
            }
            // Cells of the next ring are at least `ring` cells away from p's cell, so at
            // least `ring · cell` from p; p itself may lie outside the grid, which only
            // makes them farther.
            if best <= ring as f64 * self.cell || best <= enough {
                break;
            }
        }
        best
    }
}

fn sub(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: Vec3, b: Vec3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Distance from `p` to triangle `t` (closest point by Voronoi regions, Ericson 5.1.5).
fn point_triangle(p: Vec3, t: &[Vec3; 3]) -> f64 {
    let [a, b, c] = *t;
    let (ab, ac, ap) = (sub(b, a), sub(c, a), sub(p, a));
    let (d1, d2) = (dot(ab, ap), dot(ac, ap));
    let at = |q: Vec3| dot(sub(p, q), sub(p, q)).sqrt();
    let along = |o: Vec3, d: Vec3, s: f64| [o[0] + d[0] * s, o[1] + d[1] * s, o[2] + d[2] * s];
    if d1 <= 0.0 && d2 <= 0.0 {
        return at(a);
    }
    let bp = sub(p, b);
    let (d3, d4) = (dot(ab, bp), dot(ac, bp));
    if d3 >= 0.0 && d4 <= d3 {
        return at(b);
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        return at(along(a, ab, d1 / (d1 - d3)));
    }
    let cp = sub(p, c);
    let (d5, d6) = (dot(ab, cp), dot(ac, cp));
    if d6 >= 0.0 && d5 <= d6 {
        return at(c);
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        return at(along(a, ac, d2 / (d2 - d6)));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        return at(along(b, sub(c, b), (d4 - d3) / ((d4 - d3) + (d5 - d6))));
    }
    let denom = va + vb + vc;
    if denom.abs() < 1e-300 {
        // Degenerate: the nearest corner.
        return at(a).min(at(b)).min(at(c));
    }
    let (v, w) = (vb / denom, vc / denom);
    at([
        a[0] + ab[0] * v + ac[0] * w,
        a[1] + ab[1] * v + ac[1] * w,
        a[2] + ab[2] * v + ac[2] * w,
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A square of `n`×`n` cells at height `h(x, z)`, as triangles.
    fn sheet(n: usize, h: impl Fn(f64, f64) -> f64) -> Vec<[Vec3; 3]> {
        let p = |i: usize, j: usize| {
            let (x, z) = (i as f64 / n as f64, j as f64 / n as f64);
            [x, h(x, z), z]
        };
        let mut out = Vec::new();
        for i in 0..n {
            for j in 0..n {
                out.push([p(i, j), p(i + 1, j), p(i + 1, j + 1)]);
                out.push([p(i, j), p(i + 1, j + 1), p(i, j + 1)]);
            }
        }
        out
    }

    #[test]
    fn a_flat_level_of_a_bumpy_sheet_deviates_by_its_bumps() {
        let bump = 0.05;
        let full = sheet(32, |x, z| {
            bump * (x * std::f64::consts::TAU * 4.0).sin() * (z * std::f64::consts::TAU * 4.0).sin()
        });
        let flat = sheet(1, |_, _| 0.0);
        let error = deviation(&full, &flat);
        assert!(
            (error - bump).abs() < bump * 0.1,
            "deviation {error} for bumps of {bump}"
        );
        assert!(deviation(&full, &full) < 1e-12);
    }

    #[test]
    fn a_missing_piece_counts_from_the_full_side() {
        // The coarse level drops a far-off piece: only the full mesh's samples see it.
        let mut full = sheet(4, |_, _| 0.0);
        full.push([[0.0, 2.0, 0.0], [1.0, 2.0, 0.0], [0.0, 2.0, 1.0]]);
        let coarse = sheet(1, |_, _| 0.0);
        assert!((deviation(&full, &coarse) - 2.0).abs() < 1e-9);
        assert!((deviation(&coarse, &full) - 2.0).abs() < 1e-9);
    }

    #[test]
    fn point_triangle_distance_covers_every_region() {
        let t = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
        assert!((point_triangle([0.2, 0.2, 3.0], &t) - 3.0).abs() < 1e-12);
        assert!((point_triangle([-1.0, -1.0, 0.0], &t) - 2f64.sqrt()).abs() < 1e-12);
        assert!((point_triangle([0.5, -2.0, 0.0], &t) - 2.0).abs() < 1e-12);
        assert!((point_triangle([1.0, 1.0, 0.0], &t) - 0.5f64.sqrt()).abs() < 1e-12);
        assert!((point_triangle([3.0, 0.0, 0.0], &t) - 2.0).abs() < 1e-12);
    }
}
