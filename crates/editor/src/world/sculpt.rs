//! The block editor's Shape mode (D122): brushes that sculpt the tops of the blocks, one
//! offset at every cell corner ([`canopy_content::map::shape`], D190). A stroke works once over all
//! the ground it sweeps (each corner by the most its brush reached it), so a stroke raises
//! by its amount however long it lingers, and a mirrored stroke changes a corner both
//! halves reach only once.

use super::Symmetry;
use canopy_content::map::MAP_HALO;
use canopy_content::map::blocks::{Blocks, LEVEL_HEIGHT};
use canopy_content::map::shape::{MAX_SHAPE_SLOPE_CM, SHAPE_RANGE_CM, SHAPE_STEP};
use glam::Vec2;

/// What a Shape stroke does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Brush {
    /// Up by its amount (Shift: down).
    #[default]
    Raise,
    Lower,
    /// Towards the mean of each corner's neighbours.
    Smooth,
    /// Towards one height: the surface where the stroke began, or a given one.
    Flatten,
    /// Back to the level.
    Reset,
    /// Seeded bumps up and down.
    Roughen,
}

impl Brush {
    pub const ALL: [Brush; 6] = [
        Brush::Raise,
        Brush::Lower,
        Brush::Smooth,
        Brush::Flatten,
        Brush::Reset,
        Brush::Roughen,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Brush::Raise => "Raise",
            Brush::Lower => "Lower",
            Brush::Smooth => "Smooth",
            Brush::Flatten => "Flatten",
            Brush::Reset => "Level",
            Brush::Roughen => "Roughen",
        }
    }

    /// Whether the brush moves by an amount (centimetres) rather than towards a target.
    pub fn amounts(self) -> bool {
        matches!(self, Brush::Raise | Brush::Lower | Brush::Roughen)
    }

    pub fn named(name: &str) -> Option<Self> {
        match name {
            "raise" => Some(Brush::Raise),
            "lower" => Some(Brush::Lower),
            "smooth" => Some(Brush::Smooth),
            "flatten" => Some(Brush::Flatten),
            "reset" | "level" => Some(Brush::Reset),
            "roughen" => Some(Brush::Roughen),
            _ => None,
        }
    }
}

/// One stroke's brush.
#[derive(Debug, Clone, PartialEq)]
pub struct Sculpt {
    pub brush: Brush,
    /// Raise, Lower and Roughen: centimetres at the brush's heart.
    pub amount: f32,
    /// Smooth, Flatten and Level: how far towards the target (0–1).
    pub strength: f32,
    /// The outer share of the radius over which the brush fades (0: a hard edge, 1: it
    /// fades from its centre).
    pub falloff: f32,
    /// Flatten: the height (metres) to flatten to; `None` takes the surface where the
    /// stroke began.
    pub height: Option<f32>,
    /// Roughen's bumps.
    pub seed: u64,
    /// Ground paint's flecks (0: none, 1: few): the share of the brush the noise takes
    /// away ([`speckle`]).
    pub noise: f32,
}

impl Default for Sculpt {
    fn default() -> Self {
        Self {
            brush: Brush::Raise,
            amount: 100.0,
            strength: 0.6,
            falloff: 0.6,
            height: None,
            seed: 1,
            noise: 0.0,
        }
    }
}

/// How much of a speckled brush's weight is left at world `p` (0–1): blotches of about a
/// metre and finer grain, the share `noise` taken away (none at 0). Deterministic, so a
/// brush's preview flecks where its stroke does.
pub fn speckle(p: Vec2, noise: f32) -> f32 {
    if noise <= 0.0 {
        return 1.0;
    }
    let cell = |i: i32, j: i32| (bump(i, j, 0x5EC7) + 1.0) * 0.5;
    let q = p / 0.9;
    let (i, j) = (q.x.floor() as i32, q.y.floor() as i32);
    let (u, v) = (q.x - i as f32, q.y - j as f32);
    let (u, v) = (u * u * (3.0 - 2.0 * u), v * v * (3.0 - 2.0 * v));
    let blotch = (cell(i, j) * (1.0 - u) + cell(i + 1, j) * u) * (1.0 - v)
        + (cell(i, j + 1) * (1.0 - u) + cell(i + 1, j + 1) * u) * v;
    let grain = (bump(
        (p.x * 4.0).floor() as i32,
        (p.y * 4.0).floor() as i32,
        0x6A1,
    ) + 1.0)
        * 0.5;
    let n = blotch * 0.65 + grain * 0.35;
    let from = noise.clamp(0.0, 1.0) * 0.8;
    let t = ((n - from) / 0.12).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The brush's weight `d` cells from its stroke, `reach` cells its radius.
pub fn weight(d: f32, reach: f32, falloff: f32) -> f32 {
    let inner = reach * (1.0 - falloff.clamp(0.0, 1.0));
    if d >= reach {
        0.0
    } else if d <= inner {
        1.0
    } else {
        let t = ((reach - d) / (reach - inner).max(1e-3)).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    }
}

/// The world position (x, z) of corner (`i`, `j`).
pub fn corner_at(i: i32, j: i32) -> Vec2 {
    let b = SHAPE_STEP as f32;
    Vec2::new(
        i as f32 * b - MAP_HALO as f32,
        j as f32 * b - MAP_HALO as f32,
    )
}

/// The surface height (metres) the blocks' shape gives at world (`x`, `z`): the column's
/// level and the shape corners' offsets round it, bilinear (ramps, water and voids at
/// their level).
pub fn surface_at(blocks: &Blocks, x: f32, z: f32) -> f32 {
    let (cx, cz) = blocks.column_at(x, z);
    let level = f32::from(blocks.at(cx, cz).level) * LEVEL_HEIGHT;
    let b = SHAPE_STEP as f32;
    let (fx, fz) = ((x + MAP_HALO as f32) / b, (z + MAP_HALO as f32) / b);
    let (i, j) = (fx.floor() as i32, fz.floor() as i32);
    let (u, v) = (fx - i as f32, fz - j as f32);
    let at = |i: i32, j: i32| f32::from(blocks.corner(i, j));
    let cm = (at(i, j) * (1.0 - u) + at(i + 1, j) * u) * (1.0 - v)
        + (at(i, j + 1) * (1.0 - u) + at(i + 1, j + 1) * u) * v;
    level + cm / 100.0
}

/// The distance from `p` to the polyline `path`.
fn to_path(p: Vec2, path: &[[f32; 2]]) -> f32 {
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

/// A small deterministic hash of a corner, in −1–1.
fn bump(i: i32, j: i32, seed: u64) -> f32 {
    let mut h = (i as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ (j as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F)
        ^ seed.wrapping_mul(0x1656_67B1_9E37_79F9);
    h ^= h >> 31;
    h = h.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h ^= h >> 29;
    (h >> 40) as f32 / (1u64 << 24) as f32 * 2.0 - 1.0
}

/// Sculpts `blocks` along `paths` (world cells; the stroke and its mirror's) with a brush
/// `radius` metres across; `symmetry` keeps Roughen's bumps symmetric. Locked corners stay
/// at their level, every corner within its range and the slope between neighbouring
/// corners at most [`MAX_SHAPE_SLOPE_CM`]. Returns whether anything changed.
pub fn stroke(
    blocks: &mut Blocks,
    paths: &[&[[f32; 2]]],
    radius: f32,
    sculpt: &Sculpt,
    symmetry: Symmetry,
) -> bool {
    let _span = tracing::info_span!("block_sculpt").entered();
    let Some((cm, _)) = sculpted(blocks, paths, radius, sculpt, symmetry) else {
        return false;
    };
    let before = blocks.shape.clone();
    blocks.shape = Some(cm.iter().map(|v| v.round() as i16).collect());
    blocks.shape != before
}

/// A corner a stroke would move: where it is (world), its height before and after
/// (metres), and the brush's weight there.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Moved {
    pub at: Vec2,
    pub before: f32,
    pub after: f32,
    pub weight: f32,
    /// Its place in the corner grid.
    pub corner: (i32, i32),
}

/// What a stroke of `sculpt` along `paths` would make of the corners it reaches, without
/// changing `blocks`: exactly what [`stroke`] would write (the brush's preview).
pub fn preview(
    blocks: &Blocks,
    paths: &[&[[f32; 2]]],
    radius: f32,
    sculpt: &Sculpt,
    symmetry: Symmetry,
) -> Vec<Moved> {
    let _span = tracing::info_span!("block_sculpt_preview").entered();
    let Some((cm, touched)) = sculpted(blocks, paths, radius, sculpt, symmetry) else {
        return Vec::new();
    };
    let n = blocks.corners() as i32;
    touched
        .into_iter()
        .map(|(k, weight)| {
            let (i, j) = ((k as i32) % n, (k as i32) / n);
            let top = blocks.corner_top_cm(i, j) as f32;
            let old = f32::from(blocks.corner(i, j));
            Moved {
                at: corner_at(i, j),
                before: (top + old) / 100.0,
                after: (top + cm[k].round()) / 100.0,
                weight,
                corner: (i, j),
            }
        })
        .collect()
}

/// The corners' offsets (cm) after a stroke, and the corners it reached with the
/// brush's weight there; none when it reaches none.
#[allow(clippy::type_complexity)]
fn sculpted(
    blocks: &Blocks,
    paths: &[&[[f32; 2]]],
    radius: f32,
    sculpt: &Sculpt,
    symmetry: Symmetry,
) -> Option<(Vec<f32>, Vec<(usize, f32)>)> {
    let n = blocks.corners() as i32;
    let mut cm: Vec<f32> = blocks
        .shape
        .as_ref()
        .map(|s| s.iter().map(|&v| f32::from(v)).collect())
        .unwrap_or_else(|| vec![0.0; (n * n) as usize]);
    let reach = radius.max(1.0);
    let b = SHAPE_STEP as f32;
    let halo = MAP_HALO as f32;
    // The corners the brush reaches, in index order, with its weight there.
    let (mut lo, mut hi) = (Vec2::splat(f32::MAX), Vec2::splat(f32::MIN));
    for p in paths.iter().flat_map(|p| p.iter()) {
        lo = lo.min(Vec2::from_array(*p));
        hi = hi.max(Vec2::from_array(*p));
    }
    if lo.x > hi.x {
        return None;
    }
    let index = |x: f32| ((x + halo) / b).floor() as i32;
    let (i0, j0) = (
        (index(lo.x - reach) - 1).max(0),
        (index(lo.y - reach) - 1).max(0),
    );
    let (i1, j1) = (
        (index(hi.x + reach) + 2).min(n - 1),
        (index(hi.y + reach) + 2).min(n - 1),
    );
    let mut touched: Vec<(usize, f32)> = Vec::new();
    for j in j0..=j1 {
        for i in i0..=i1 {
            if blocks.corner_locked(i, j) {
                continue;
            }
            let p = corner_at(i, j);
            let d = paths
                .iter()
                .map(|path| to_path(p, path))
                .fold(f32::MAX, f32::min);
            let w = weight(d, reach, sculpt.falloff);
            if w > 0.0 {
                touched.push(((j * n + i) as usize, w));
            }
        }
    }
    if touched.is_empty() {
        return None;
    }
    let twin = |i: i32, j: i32| match symmetry {
        Symmetry::None => (i, j),
        Symmetry::Point => (n - 1 - i, n - 1 - j),
        Symmetry::MirrorX => (n - 1 - i, j),
        Symmetry::MirrorZ => (i, n - 1 - j),
    };
    // Flatten's height: given, or the surface where the stroke began.
    let target = match sculpt.brush {
        Brush::Flatten => sculpt.height.or_else(|| {
            paths
                .first()
                .and_then(|p| p.first())
                .map(|p| surface_at(blocks, p[0], p[1]))
        }),
        _ => None,
    };
    let old = cm.clone();
    let amount = sculpt.amount;
    let strength = sculpt.strength.clamp(0.0, 1.0);
    for &(k, w) in &touched {
        let (i, j) = ((k as i32) % n, (k as i32) / n);
        let v = old[k];
        cm[k] = match sculpt.brush {
            Brush::Raise => v + amount * w,
            Brush::Lower => v - amount * w,
            Brush::Roughen => {
                let key = std::cmp::min((i, j), twin(i, j));
                v + amount * w * bump(key.0, key.1, sculpt.seed)
            }
            Brush::Smooth => {
                let (mut sum, mut count) = (0.0, 0.0);
                for (di, dj) in [
                    (-1, 0),
                    (1, 0),
                    (0, -1),
                    (0, 1),
                    (-1, -1),
                    (1, -1),
                    (-1, 1),
                    (1, 1),
                ] {
                    let (a, c) = (i + di, j + dj);
                    if a >= 0 && c >= 0 && a < n && c < n {
                        sum += old[(c * n + a) as usize];
                        count += 1.0;
                    }
                }
                let mean = if count > 0.0 { sum / count } else { v };
                v + (mean - v) * strength * w
            }
            Brush::Flatten => match target {
                Some(t) => {
                    let goal = t * 100.0 - blocks.corner_top_cm(i, j) as f32;
                    v + (goal - v) * strength * w
                }
                None => v,
            },
            Brush::Reset => v * (1.0 - strength * w),
        };
    }
    // Within range and under the highest ground, then no steeper than the cap towards
    // any neighbour: the touched corners brought under every neighbour's upper cone, then
    // over every neighbour's lower cone, each to its fixed point (so the order of the
    // corners never matters and mirrored strokes stay mirrored).
    let top = (canopy_content::map::HEIGHT_MAX * 100.0) as f32;
    let range = SHAPE_RANGE_CM as f32;
    for &(k, _) in &touched {
        let (i, j) = ((k as i32) % n, (k as i32) / n);
        cm[k] = cm[k]
            .clamp(-range, range)
            .min(top - blocks.corner_top_cm(i, j) as f32);
    }
    let cap = MAX_SHAPE_SLOPE_CM as f32;
    let neighbours = |k: usize| {
        let (i, j) = ((k as i32) % n, (k as i32) / n);
        [(-1, 0), (1, 0), (0, -1), (0, 1)]
            .into_iter()
            .map(move |(di, dj)| (i + di, j + dj))
            .filter(move |&(a, c)| a >= 0 && c >= 0 && a < n && c < n)
            .map(move |(a, c)| (c * n + a) as usize)
    };
    for lower in [false, true] {
        // A run can be the brush's whole reach long; the fixed point comes far sooner.
        for _ in 0..(4 * n) {
            let mut changed = false;
            for &(k, _) in &touched {
                for u in neighbours(k) {
                    let bound = if lower { cm[u] - cap } else { cm[u] + cap };
                    if (lower && cm[k] < bound) || (!lower && cm[k] > bound) {
                        cm[k] = bound;
                        changed = true;
                    }
                }
            }
            if !changed {
                break;
            }
        }
    }
    Some((cm, touched))
}

#[cfg(test)]
mod tests {
    use super::*;
    use canopy_content::map::blocks::{Block, BlockKind};

    #[test]
    fn a_raised_stroke_is_highest_on_its_line_and_fades_out() {
        let mut blocks = Blocks::flat(128);
        let line: &[[f32; 2]] = &[[20.0, 60.0], [100.0, 60.0]];
        let sculpt = Sculpt {
            amount: 200.0,
            falloff: 1.0,
            ..Sculpt::default()
        };
        assert!(stroke(&mut blocks, &[line], 12.0, &sculpt, Symmetry::None));
        // Corner (76, 76) is world (60, 60): on the line.
        assert_eq!(blocks.corner(76, 76), 200);
        assert!(blocks.corner(76, 84) > 0 && blocks.corner(76, 84) < 200);
        assert_eq!(blocks.corner(76, 92), 0);
        // Lowering it again by as much takes it back.
        let lower = Sculpt {
            brush: Brush::Lower,
            ..sculpt.clone()
        };
        stroke(&mut blocks, &[line], 12.0, &lower, Symmetry::None);
        assert!(blocks.shape.as_ref().unwrap().iter().all(|&v| v == 0));
    }

    #[test]
    fn brushes_keep_slopes_ranges_and_locked_corners() {
        let mut blocks = Blocks::flat(128);
        for (x, z) in [(60, 60), (61, 60), (60, 61), (61, 61)] {
            blocks.set(
                x,
                z,
                Block {
                    kind: BlockKind::Deep,
                    ..Block::default()
                },
            );
        }
        let at: &[[f32; 2]] = &[[44.0, 44.0]];
        let sculpt = Sculpt {
            amount: 2000.0,
            falloff: 0.0,
            ..Sculpt::default()
        };
        stroke(&mut blocks, &[at], 8.0, &sculpt, Symmetry::None);
        let n = blocks.corners() as i32;
        for j in 0..n {
            for i in 0..n {
                let v = i32::from(blocks.corner(i, j));
                assert!(v.abs() <= SHAPE_RANGE_CM);
                if blocks.corner_locked(i, j) {
                    assert_eq!(v, 0, "locked {i}, {j}");
                }
                if i + 1 < n {
                    assert!((v - i32::from(blocks.corner(i + 1, j))).abs() <= MAX_SHAPE_SLOPE_CM);
                }
            }
        }
        // Flatten to the level's height takes the hill down to its level.
        let flatten = Sculpt {
            brush: Brush::Flatten,
            strength: 1.0,
            falloff: 0.0,
            height: Some(LEVEL_HEIGHT),
            ..Sculpt::default()
        };
        stroke(&mut blocks, &[at], 24.0, &flatten, Symmetry::None);
        assert!(blocks.shape.as_ref().unwrap().iter().all(|&v| v == 0));
    }

    /// The brush's preview is exactly what its stroke then makes.
    #[test]
    fn the_preview_is_what_the_stroke_makes() {
        let mut blocks = Blocks::flat(128);
        let at: &[[f32; 2]] = &[[40.0, 52.0]];
        for brush in Brush::ALL {
            let sculpt = Sculpt {
                brush,
                amount: 180.0,
                falloff: 0.5,
                height: Some(LEVEL_HEIGHT + 0.8),
                ..Sculpt::default()
            };
            let shown = preview(&blocks, &[at], 9.0, &sculpt, Symmetry::None);
            stroke(&mut blocks, &[at], 9.0, &sculpt, Symmetry::None);
            assert!(!shown.is_empty());
            for m in shown {
                let (i, j) = m.corner;
                let now =
                    (blocks.corner_top_cm(i, j) as f32 + f32::from(blocks.corner(i, j))) / 100.0;
                assert!((now - m.after).abs() < 1e-3, "{brush:?} at {i}, {j}");
            }
        }
    }

    /// A speckled brush leaves some of its reach and takes some away; none leaves all.
    #[test]
    fn speckle_takes_a_share_away() {
        let samples: Vec<f32> = (0..400)
            .map(|k| {
                speckle(
                    Vec2::new((k % 20) as f32 * 0.37, (k / 20) as f32 * 0.41),
                    0.65,
                )
            })
            .collect();
        assert!(samples.iter().any(|&w| w < 0.05) && samples.iter().any(|&w| w > 0.95));
        assert_eq!(speckle(Vec2::new(3.0, 4.0), 0.0), 1.0);
    }

    #[test]
    fn a_mirrored_roughen_stays_symmetric() {
        let mut blocks = Blocks::flat(128);
        let a: &[[f32; 2]] = &[[30.0, 30.0], [50.0, 40.0]];
        let b: Vec<[f32; 2]> = a.iter().map(|p| [128.0 - p[0], 128.0 - p[1]]).collect();
        let sculpt = Sculpt {
            brush: Brush::Roughen,
            amount: 150.0,
            ..Sculpt::default()
        };
        stroke(&mut blocks, &[a, &b], 12.0, &sculpt, Symmetry::Point);
        let n = blocks.corners() as i32;
        let mut any = false;
        for j in 0..n {
            for i in 0..n {
                assert_eq!(blocks.corner(i, j), blocks.corner(n - 1 - i, n - 1 - j));
                any |= blocks.corner(i, j) != 0;
            }
        }
        assert!(any);
    }
}
