//! The ground the render thread drapes marks and effects over: water and walking heights
//! with the bridge decks ([`SceneWater`]), the buildings' foundation mounds (D44) on top
//! of them ([`FoundationGround`]), and where the largest fight is ([`densest`]). Read on
//! the render thread from the tick's [`super::Body`] list, never by the presenter.

use super::Body;
use canopy_render::{terrain::foundations::Foundation, water::SurfaceField};
use canopy_sim::terrain::Terrain;
use std::collections::BTreeMap;

/// The walking surface number of a deck name (0: the ground; unknown decks walk the
/// ground).
pub fn deck_index(terrain: &Terrain, surface: Option<&str>) -> u32 {
    surface
        .and_then(|name| terrain.deck_id(name))
        .map_or(0, |id| u32::from(id.0) + 1)
}

/// Water and walking heights for what lies on them: the terrain's water and ground,
/// and the simulation's bridge decks.
pub struct SceneWater<'a> {
    pub desc: &'a canopy_render::terrain::TerrainDesc,
    pub terrain: &'a Terrain,
}

impl SurfaceField for SceneWater<'_> {
    fn water(&self, x: f32, z: f32) -> f32 {
        self.desc.water(x, z)
    }

    fn walk(&self, x: f32, z: f32, surface: u32) -> f32 {
        let deck = surface
            .checked_sub(1)
            .and_then(|i| self.terrain.surfaces()?.decks().get(i as usize));
        match deck {
            Some(deck) => self
                .terrain
                .floor(f64::from(x), f64::from(z), Some(&deck.id))
                .map_or_else(|| self.desc.walk(x, z, 0), |h| h as f32),
            None => self.desc.walk(x, z, 0),
        }
    }
}

/// The foundations drawn under the buildings of `bodies` (D44): each footprint on the
/// ground at its building's base height.
pub fn foundations(bodies: &[Body], out: &mut Vec<Foundation>) {
    out.clear();
    out.extend(bodies.iter().filter(|b| b.surface == 0).filter_map(|b| {
        let [w, d] = b.footprint?;
        Some(Foundation {
            center: [b.position.x, b.position.z],
            half: [w / 2.0, d / 2.0],
            base: b.position.y,
        })
    }));
}

/// Walking heights with the foundations' mounds: ground marks of the world UI (rings,
/// rally routes) drape over a mound instead of vanishing under it (D44).
pub struct FoundationGround<'a> {
    pub ground: &'a dyn SurfaceField,
    pub foundations: &'a [Foundation],
    /// Where each foundation's mound may lie ([`FoundationIndex::build`] of `foundations`).
    pub index: &'a FoundationIndex,
}

/// The ground each foundation's mound may cover (`Foundation::bounds`), bucketed in a
/// coarse grid so a height looks only at the foundations near it.
#[derive(Debug, Clone, Default)]
pub struct FoundationIndex {
    /// Per foundation: `[min x, max x, min z, max z]`.
    bounds: Vec<[f32; 4]>,
    /// The grid's corner, its columns and rows of [`FoundationIndex::CELL`] units.
    origin: [f32; 2],
    columns: usize,
    rows: usize,
    /// Per cell, its range in `items` (foundation indices, ascending).
    starts: Vec<u32>,
    items: Vec<u32>,
}

impl FoundationIndex {
    /// Units a side of a grid cell.
    const CELL: f32 = 8.0;

    /// Indexes `foundations` (replacing what was indexed).
    pub fn build(&mut self, foundations: &[Foundation]) {
        self.bounds.clear();
        self.bounds.extend(foundations.iter().map(|f| {
            let (min, max) = f.bounds();
            [min.x, max.x, min.z, max.z]
        }));
        self.starts.clear();
        self.items.clear();
        let (mut x0, mut z0, mut x1, mut z1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for b in &self.bounds {
            x0 = x0.min(b[0]);
            x1 = x1.max(b[1]);
            z0 = z0.min(b[2]);
            z1 = z1.max(b[3]);
        }
        if self.bounds.is_empty() || !(x1 >= x0 && z1 >= z0) {
            (self.columns, self.rows) = (0, 0);
            return;
        }
        self.origin = [x0, z0];
        self.columns = self.cell(x1, 0) as usize + 1;
        self.rows = self.cell(z1, 1) as usize + 1;
        // Counting sort: each foundation into every cell its bounds touch.
        let cells = self.columns * self.rows;
        let mut counts = vec![0u32; cells + 1];
        let origin = self.origin;
        let span = move |b: &[f32; 4]| {
            let cell = |v: f32, axis: usize| ((v - origin[axis]) / Self::CELL).floor() as usize;
            (cell(b[0], 0), cell(b[1], 0), cell(b[2], 1), cell(b[3], 1))
        };
        for b in &self.bounds {
            let (cx0, cx1, cz0, cz1) = span(b);
            for cz in cz0..=cz1 {
                for cx in cx0..=cx1 {
                    counts[cz * self.columns + cx + 1] += 1;
                }
            }
        }
        for c in 0..cells {
            counts[c + 1] += counts[c];
        }
        self.items.resize(counts[cells] as usize, 0);
        let mut next = counts.clone();
        for (i, b) in self.bounds.iter().enumerate() {
            let (cx0, cx1, cz0, cz1) = span(b);
            for cz in cz0..=cz1 {
                for cx in cx0..=cx1 {
                    let c = cz * self.columns + cx;
                    self.items[next[c] as usize] = i as u32;
                    next[c] += 1;
                }
            }
        }
        self.starts = counts;
    }

    /// The grid column (`axis` 0) or row (1) of `v`, unclamped.
    fn cell(&self, v: f32, axis: usize) -> f32 {
        ((v - self.origin[axis]) / Self::CELL).floor()
    }

    /// The foundations whose bounds hold `(x, z)`, in ascending order.
    fn at(&self, x: f32, z: f32) -> impl Iterator<Item = usize> + '_ {
        let (cx, cz) = (self.cell(x, 0), self.cell(z, 1));
        let inside = cx >= 0.0 && cz >= 0.0 && cx < self.columns as f32 && cz < self.rows as f32;
        let range = if inside {
            let c = cz as usize * self.columns + cx as usize;
            self.starts[c] as usize..self.starts[c + 1] as usize
        } else {
            0..0
        };
        self.items[range]
            .iter()
            .map(|&i| i as usize)
            .filter(move |&i| {
                let b = &self.bounds[i];
                (b[0]..=b[1]).contains(&x) && (b[2]..=b[3]).contains(&z)
            })
    }
}

impl SurfaceField for FoundationGround<'_> {
    fn water(&self, x: f32, z: f32) -> f32 {
        self.ground.water(x, z)
    }

    fn walk(&self, x: f32, z: f32, surface: u32) -> f32 {
        let floor = self.ground.walk(x, z, surface);
        if surface != 0 {
            return floor;
        }
        let ground = |x: f32, z: f32| self.ground.walk(x, z, 0);
        self.index
            .at(x, z)
            .filter_map(|i| self.foundations[i].surface(x, z, &ground))
            .fold(floor, f32::max)
    }
}

/// The centre of the densest group of `points` (16-cell buckets and their neighbours).
pub fn densest(points: &[[f32; 2]]) -> Option<[f32; 2]> {
    let bucket = |p: &[f32; 2]| ((p[0] / 16.0).floor() as i32, (p[1] / 16.0).floor() as i32);
    let mut counts: BTreeMap<(i32, i32), u32> = BTreeMap::new();
    for p in points {
        *counts.entry(bucket(p)).or_default() += 1;
    }
    let near = |a: (i32, i32), b: (i32, i32)| (a.0 - b.0).abs() <= 1 && (a.1 - b.1).abs() <= 1;
    let score = |b: (i32, i32)| -> u32 {
        counts
            .iter()
            .filter(|(k, _)| near(**k, b))
            .map(|(_, c)| c)
            .sum()
    };
    let best = counts
        .keys()
        .copied()
        .max_by_key(|&b| (score(b), std::cmp::Reverse(b)))?;
    let group: Vec<&[f32; 2]> = points.iter().filter(|p| near(bucket(p), best)).collect();
    let n = group.len() as f32;
    Some([
        group.iter().map(|p| p[0]).sum::<f32>() / n,
        group.iter().map(|p| p[1]).sum::<f32>() / n,
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The bucketed foundation lookup drapes exactly as looking at every foundation.
    #[test]
    fn the_foundation_index_finds_what_a_full_scan_does() {
        struct Slope;
        impl SurfaceField for Slope {
            fn water(&self, _: f32, _: f32) -> f32 {
                f32::NEG_INFINITY
            }
            fn walk(&self, x: f32, z: f32, _: u32) -> f32 {
                (x * 0.05).sin() * 3.0 + z * 0.02
            }
        }
        let foundations: Vec<Foundation> = (0..40)
            .map(|i| {
                let f = i as f32;
                Foundation {
                    center: [(f * 37.3) % 120.0, (f * 53.9) % 90.0],
                    half: [1.0 + (f * 0.7) % 4.0, 1.5 + (f * 1.3) % 3.0],
                    base: 2.0 + (f * 0.37) % 2.0,
                }
            })
            .collect();
        let mut index = FoundationIndex::default();
        index.build(&foundations);
        let indexed = FoundationGround {
            ground: &Slope,
            foundations: &foundations,
            index: &index,
        };
        let full = |x: f32, z: f32| {
            let ground = |x: f32, z: f32| Slope.walk(x, z, 0);
            foundations
                .iter()
                .filter(|f| {
                    let (min, max) = f.bounds();
                    (min.x..=max.x).contains(&x) && (min.z..=max.z).contains(&z)
                })
                .filter_map(|f| f.surface(x, z, &ground))
                .fold(Slope.walk(x, z, 0), f32::max)
        };
        for i in 0..400 {
            for j in 0..300 {
                let (x, z) = (-20.0 + i as f32 * 0.41, -20.0 + j as f32 * 0.43);
                assert_eq!(indexed.walk(x, z, 0).to_bits(), full(x, z).to_bits());
            }
        }
        index.build(&[]);
        let empty = FoundationGround {
            ground: &Slope,
            foundations: &[],
            index: &index,
        };
        assert_eq!(empty.walk(3.0, 4.0, 0), Slope.walk(3.0, 4.0, 0));
    }

    #[test]
    fn the_largest_fight_wins() {
        let mut points = vec![[5.0, 5.0], [100.0, 100.0], [104.0, 98.0], [110.0, 102.0]];
        assert_eq!(densest(&points), Some([314.0 / 3.0, 100.0]));
        points.clear();
        assert_eq!(densest(&points), None);
    }
}
