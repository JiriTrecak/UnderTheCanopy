//! How much of the sky the terrain hides from its own ground (D135): per vertex, the
//! share of the sky's light (cosine weighted: 0 on open ground, a half at the foot of a
//! long wall, towards 1 in a pit) that the ground round it stands in the way of, and how
//! far above the vertex the ground that hides it rises. From the heights alone, as
//! generated: walls, banks and hills, never scenery; measured a little above the ground
//! ([`CLEAR`]), so only what stands over a unit's head counts, and from the highest ground
//! of a vertex's own cells, so ground sunk under a cliff piece's rim or a plate is measured
//! from the top it lies under. The frame's shade texture ([`crate::shade`]) carries both
//! beside the height they were measured from, and `sky_light`
//! (`lighting.wgsl`) dims the ambient light with them where an atmosphere asks
//! (`light.canyonShade`): the cast shadow of a rock on open ground keeps the sky's light,
//! the floor of a canyon loses it, and what stands as high as the walls has it back.

use rayon::prelude::*;

/// Directions round a vertex the horizon is searched in.
const DIRECTIONS: usize = 16;
/// Distances searched along each, in cells: each about a quarter further than the last.
const STEPS: [f32; 20] = [
    1.0, 1.3, 1.7, 2.2, 2.8, 3.6, 4.6, 5.8, 7.3, 9.2, 11.5, 14.4, 18.0, 22.5, 28.0, 35.0, 44.0,
    55.0, 68.0, 84.0,
];
/// How far away ground can hide the sky, cells: an edit changes the cover this far round
/// it (the farthest step, the widest squares read there and a vertex's own cells).
const REACH: usize = 110;
/// The coarsest squares far ground is read in: `2^(LEVELS - 1)` vertices.
const LEVELS: usize = 5;
/// How far over a vertex its sky is measured, metres: lips, mounds, ramps and the
/// ground's own slope stay below it and hide nothing, so open ground is evenly open.
const CLEAR: f32 = 2.0;

/// One vertex's cover.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Cover {
    /// The share of the sky's light hidden, 0–1.
    pub hidden: f32,
    /// How far above the vertex the hiding ground rises, metres: a surface this far above
    /// [`Cover::ground`] sees the whole sky again.
    pub rise: f32,
    /// The height the cover was measured from: the highest corner of the vertex's cells.
    pub ground: f32,
}

/// Each vertex raised to the highest of its own cells' corners: ground sunk under a cliff
/// piece's rim or a plate (whose top stands at the rim) then counts as that top, and the
/// rim's own drop hides no sky from it.
fn lift(side: usize, heights: &[f32]) -> Vec<f32> {
    let mut lifted = vec![0.0; heights.len()];
    lifted
        .par_chunks_mut(side.max(1))
        .enumerate()
        .for_each(|(z, row)| {
            let (z0, z1) = (z.saturating_sub(1), (z + 1).min(side - 1));
            for (x, out) in row.iter_mut().enumerate() {
                let (x0, x1) = (x.saturating_sub(1), (x + 1).min(side - 1));
                *out = (z0..=z1)
                    .flat_map(|z| heights[z * side + x0..=z * side + x1].iter())
                    .fold(f32::MIN, |top, h| top.max(*h));
            }
        });
    lifted
}

/// A terrain's heights averaged over ever larger squares. Far ground is read coarsely,
/// over about the arc between two directions, so a spire hides the sky by its share of
/// the horizon and never by whether a direction happens to meet it.
struct Pyramid {
    /// Side and heights of each level; level `k` averages squares of `2^k` vertices.
    levels: Vec<(usize, Vec<f32>)>,
}

impl Pyramid {
    fn new(side: usize, heights: &[f32]) -> Self {
        let mut levels = vec![(side, heights.to_vec())];
        while levels.len() < LEVELS {
            let (from, last) = &levels[levels.len() - 1];
            let from = *from;
            if from < 2 {
                break;
            }
            let side = from.div_ceil(2);
            let mut next = Vec::with_capacity(side * side);
            for z in 0..side {
                for x in 0..side {
                    let (x0, z0) = (x * 2, z * 2);
                    let (x1, z1) = ((x0 + 1).min(from - 1), (z0 + 1).min(from - 1));
                    next.push(
                        (last[z0 * from + x0]
                            + last[z0 * from + x1]
                            + last[z1 * from + x0]
                            + last[z1 * from + x1])
                            * 0.25,
                    );
                }
            }
            levels.push((side, next));
        }
        Self { levels }
    }

    /// The height at vertex coordinates (`x`, `z`) read from `level`, the edge's ground
    /// going on beyond the terrain.
    fn sample(&self, level: usize, x: f32, z: f32) -> f32 {
        let level = level.min(self.levels.len() - 1);
        let (side, heights) = &self.levels[level];
        let side = *side;
        let scale = 1.0 / (1u32 << level) as f32;
        let last = (side - 1) as f32;
        let u = ((x + 0.5) * scale - 0.5).clamp(0.0, last);
        let v = ((z + 0.5) * scale - 0.5).clamp(0.0, last);
        let (x0, z0) = (u as usize, v as usize);
        let (x1, z1) = ((x0 + 1).min(side - 1), (z0 + 1).min(side - 1));
        let (fx, fz) = (u - x0 as f32, v - z0 as f32);
        let near = heights[z0 * side + x0] * (1.0 - fx) + heights[z0 * side + x1] * fx;
        let far = heights[z1 * side + x0] * (1.0 - fx) + heights[z1 * side + x1] * fx;
        near * (1.0 - fz) + far * fz
    }
}

/// One step along a direction: its offset in cells, its distance, and the pyramid level
/// whose squares are about as wide as the arc between two directions there.
struct Step {
    dx: f32,
    dz: f32,
    distance: f32,
    level: usize,
}

fn steps() -> Vec<Step> {
    let mut steps = Vec::with_capacity(DIRECTIONS * STEPS.len());
    for d in 0..DIRECTIONS {
        // Half a step off the axes: straight walls along the grid meet no direction end on.
        let angle = (d as f32 + 0.5) * std::f32::consts::TAU / DIRECTIONS as f32;
        let (sin, cos) = angle.sin_cos();
        for distance in STEPS {
            let arc = distance * std::f32::consts::TAU / DIRECTIONS as f32;
            steps.push(Step {
                dx: cos * distance,
                dz: sin * distance,
                distance,
                level: (arc.max(1.0).log2().round() as usize).saturating_sub(1),
            });
        }
    }
    steps
}

/// The cover of vertex (`x`, `z`): along each direction the steepest rise to any ground
/// on the way, seen from [`CLEAR`] over the vertex, is the horizon there, and a horizon
/// `a` over the flat takes `sin² a` of that direction's light from a level surface.
fn cover_at(pyramid: &Pyramid, steps: &[Step], height: f32, x: usize, z: usize) -> Cover {
    let (mut hidden, mut rise) = (0.0, 0.0);
    for direction in steps.chunks_exact(STEPS.len()) {
        let mut overs = [0.0f32; STEPS.len()];
        let mut slope = 0.0f32;
        for (over, step) in overs.iter_mut().zip(direction) {
            *over = pyramid.sample(step.level, x as f32 + step.dx, z as f32 + step.dz) - height;
            slope = slope.max((*over - CLEAR) / step.distance);
        }
        if slope <= 0.0 {
            continue;
        }
        // What makes the horizon: the top of the ground that stands about as steeply
        // over the vertex as the steepest (a wall's foot is as steep as its rim).
        let above = overs
            .iter()
            .zip(direction)
            .filter(|(over, step)| **over - CLEAR >= 0.7 * slope * step.distance)
            .fold(0.0f32, |top, (over, _)| top.max(*over));
        let share = slope * slope / (1.0 + slope * slope);
        hidden += share;
        rise += share * above;
    }
    Cover {
        hidden: hidden / DIRECTIONS as f32,
        rise: if hidden > 0.0 { rise / hidden } else { 0.0 },
        ground: height,
    }
}

/// A terrain's sky cover, kept between uploads of a world: an edit computes again only
/// the ground within reach of what it moved.
#[derive(Default)]
pub struct SkyCover {
    side: usize,
    heights: Vec<f32>,
    cover: Vec<Cover>,
}

impl SkyCover {
    /// The cover of each vertex of `heights` (`side²`, row index z).
    pub fn update(&mut self, side: usize, heights: &[f32]) -> &[Cover] {
        let _span = tracing::info_span!("sky_cover").entered();
        assert_eq!(heights.len(), side * side);
        // The rectangle of vertices to compute: all of them, or what an edit reaches.
        let area = if self.side == side && self.heights.len() == heights.len() {
            let mut moved: Option<(usize, usize, usize, usize)> = None;
            for (i, (a, b)) in self.heights.iter().zip(heights).enumerate() {
                if a != b {
                    let (x, z) = (i % side, i / side);
                    let m = moved.get_or_insert((x, z, x + 1, z + 1));
                    *m = (m.0.min(x), m.1.min(z), m.2.max(x + 1), m.3.max(z + 1));
                }
            }
            moved.map(|(x0, z0, x1, z1)| {
                (
                    x0.saturating_sub(REACH),
                    z0.saturating_sub(REACH),
                    (x1 + REACH).min(side),
                    (z1 + REACH).min(side),
                )
            })
        } else {
            self.cover = vec![Cover::default(); heights.len()];
            (side > 0).then_some((0, 0, side, side))
        };
        if let Some((x0, z0, x1, z1)) = area {
            let lifted = lift(side, heights);
            let pyramid = Pyramid::new(side, &lifted);
            let steps = steps();
            self.cover[z0 * side..z1 * side]
                .par_chunks_mut(side)
                .enumerate()
                .for_each(|(row, covers)| {
                    let z = z0 + row;
                    for x in x0..x1 {
                        covers[x] = cover_at(&pyramid, &steps, lifted[z * side + x], x, z);
                    }
                });
        }
        self.side = side;
        self.heights.clear();
        self.heights.extend_from_slice(heights);
        &self.cover
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A plain at height 0 with a plateau `height` high over x ≥ `edge`.
    fn wall(side: usize, edge: usize, height: f32) -> Vec<f32> {
        (0..side * side)
            .map(|i| if i % side >= edge { height } else { 0.0 })
            .collect()
    }

    #[test]
    fn open_ground_sees_the_whole_sky_and_a_wall_foot_half_of_it() {
        let side = 200;
        let mut sky = SkyCover::default();
        let cover = sky.update(side, &wall(side, 100, 40.0)).to_vec();
        let at = |x: usize| cover[100 * side + x];
        assert!(at(10).hidden < 0.01, "open ground far from the wall");
        assert_eq!(at(150).hidden, 0.0, "the plateau");
        // The vertex under the rim counts as the top; the next one out is the foot.
        assert_eq!(at(99).hidden, 0.0, "{:?}", at(99));
        assert!((at(98).hidden - 0.5).abs() < 0.06, "{:?}", at(98));
        assert!((at(98).rise - 40.0).abs() < 6.0, "{:?}", at(98));
        // Falling with distance: a wall as high as it is far takes a seventh, read
        // coarsely here (far ground in wide squares, at a few distances) a little less.
        assert!(at(95).hidden > at(80).hidden && at(80).hidden > at(60).hidden);
        assert!((0.08..0.17).contains(&at(60).hidden), "{:?}", at(60));
    }

    #[test]
    fn low_banks_and_gentle_hills_hide_no_sky() {
        let side = 120;
        // A bank lower than the clearance, then a hill rising a metre in five.
        let heights: Vec<f32> = (0..side * side)
            .map(|i| match i % side {
                x if x < 40 => 0.0,
                x if x < 60 => 1.5,
                x => 1.5 + (x - 60) as f32 * 0.2,
            })
            .collect();
        let mut sky = SkyCover::default();
        let cover = sky.update(side, &heights);
        // Only the hill's far end, 12 m up 80 m away, shows over the clearance there.
        assert!(cover[60 * side + 38].hidden < 0.01, "the bank's foot");
        assert!(cover[60 * side + 62].hidden < 0.02, "the hill's foot");
    }

    #[test]
    fn an_edit_matches_the_whole_terrain_computed_afresh() {
        let side = 240;
        let mut heights = wall(side, 180, 30.0);
        let mut sky = SkyCover::default();
        sky.update(side, &heights);
        // A pillar goes up in a corner of the plain.
        for z in 30..36 {
            for x in 40..44 {
                heights[z * side + x] = 12.0;
            }
        }
        let edited = sky.update(side, &heights).to_vec();
        let fresh = SkyCover::default().update(side, &heights).to_vec();
        assert!(edited == fresh);
        assert!(edited[33 * side + 38].hidden > 0.1);
    }
}
