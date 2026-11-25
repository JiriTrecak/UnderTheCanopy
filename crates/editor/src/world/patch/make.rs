//! What a patch makes from its outline, recipe, seed and density: the scenery bands by
//! distance in from its edge, its ground details and the soil it paints. No egui.

use super::*;
use crate::world::geom::Chance;
use crate::world::scatter::{Ground, field, rounded};
use canopy_content::Content;
use canopy_content::map::paint::PAINT_PER_CELL;
use canopy_content::map::{Detail, MAX_DETAILS, Patch};
use canopy_content::patch::{PatchRecipe, Window};
use canopy_render::environment::DetailSet;
use std::f32::consts::{PI, TAU};

/// A piece a patch lays: its scenery, middle, turn (radians) and scale.
#[derive(Debug, Clone, PartialEq)]
pub struct Piece {
    pub scenery: String,
    pub x: f32,
    pub z: f32,
    pub yaw: f32,
    pub scale: f32,
    /// Its footprint, metres.
    pub radius: f32,
}

/// What a patch makes.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Made {
    pub pieces: Vec<Piece>,
    pub details: Vec<Detail>,
    /// The paint samples its soil paints (world x, z times [`PAINT_PER_CELL`]) and how
    /// much (0–255).
    pub soil: Vec<([i32; 2], u8)>,
    /// What it could not make, said once each.
    pub notes: Vec<String>,
}

/// Metres past a soil's depth over which it comes in whole.
pub(super) const SOIL_RAMP: f32 = 1.5;

/// A hash of the integers, as a share 0–1.
pub(super) fn hash(a: i64, b: i64, c: u64) -> f32 {
    let mut h = (a as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ (b as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F)
        ^ c.wrapping_mul(0x1656_67B1_9E37_79F9);
    h ^= h >> 33;
    h = h.wrapping_mul(0xFF51_AFD7_ED55_8CCD);
    h ^= h >> 33;
    (h >> 40) as f32 / (1u64 << 24) as f32
}

/// Smooth value noise, 0–1, features about one unit across.
pub(super) fn noise(x: f32, z: f32, seed: u64) -> f32 {
    let (fx, fz) = (x.floor(), z.floor());
    let (tx, tz) = (x - fx, z - fz);
    let (ix, iz) = (fx as i64, fz as i64);
    let s = |t: f32| t * t * (3.0 - 2.0 * t);
    let (sx, sz) = (s(tx), s(tz));
    let a = hash(ix, iz, seed) + (hash(ix + 1, iz, seed) - hash(ix, iz, seed)) * sx;
    let b = hash(ix, iz + 1, seed) + (hash(ix + 1, iz + 1, seed) - hash(ix, iz + 1, seed)) * sx;
    a + (b - a) * sz
}

pub(super) fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// A band's own seed among a patch's.
pub(super) fn band_seed(seed: u64, k: u64) -> u64 {
    seed ^ (k + 1).wrapping_mul(0xA24B_AED4_963E_E407)
}

/// A world grid cell's stream.
pub(super) fn cell_stream(i: i64, j: i64) -> u64 {
    (i as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (j as u64).wrapping_mul(0xD6E8_FEB8_6659_FD93)
}

/// How far in from the edge a point is, and that depth wandered by noise.
pub(super) struct Depth<'a> {
    pub(super) rings: &'a Rings,
    pub(super) wander: f32,
    pub(super) fade: f32,
    pub(super) seed: u64,
}

impl Depth<'_> {
    /// (true depth, wandered depth, the edge's thinning) at (`x`, `z`); none outside.
    pub(super) fn at(&self, x: f32, z: f32) -> Option<(f32, f32, f32)> {
        if !inside(self.rings, x, z) {
            return None;
        }
        let d = edge_distance(self.rings, x, z);
        let n = noise(x / WANDER_SCALE, z / WANDER_SCALE, self.seed) * 2.0 - 1.0;
        let fade = if self.fade > 0.0 {
            smoothstep(0.0, self.fade, d)
        } else {
            1.0
        };
        Some((d, (d + n * self.wander).max(0.0), fade))
    }
}

/// A kind of piece a band lays, with its footprint at scale 1.
pub(super) struct Kind {
    pub(super) scenery: String,
    pub(super) weight: f32,
    pub(super) radius: f32,
}

/// What `patch` makes of `recipe` on `ground`: its pieces, band by band in the recipe's order, and its
/// ground details from the biome's `sets`. The same inputs make the same.
pub fn make(
    ground: &Ground,
    content: &Content,
    sets: &[DetailSet],
    recipe: &PatchRecipe,
    patch: &Patch,
) -> Made {
    lay(ground, sets, recipe, patch, |band| {
        let Some((pieces, scale)) = band.resolved(&content.scatter) else {
            return Err(format!(
                "no scatter set {}",
                band.set.as_deref().unwrap_or("")
            ));
        };
        let kinds = pieces
            .iter()
            .filter_map(|p| {
                let s = content
                    .scenery
                    .iter()
                    .find(|s| s.id.as_str() == p.scenery)?;
                Some(Kind {
                    scenery: p.scenery.clone(),
                    weight: p.weight() as f32,
                    radius: p
                        .radius
                        .unwrap_or_else(|| canopy_content::scatter::reach(s))
                        as f32,
                })
            })
            .collect();
        Ok((kinds, [scale[0] as f32, scale[1] as f32]))
    })
}

/// [`make`] with each band's pieces and scale from `resolve`.
pub(super) fn lay(
    ground: &Ground,
    sets: &[DetailSet],
    recipe: &PatchRecipe,
    patch: &Patch,
    resolve: impl Fn(&canopy_content::patch::Band) -> Result<(Vec<Kind>, [f32; 2]), String>,
) -> Made {
    let _span = tracing::info_span!("patch_make", patch = patch.id.as_str()).entered();
    let mut made = Made::default();
    let rings = rings_of(patch);
    let Some(b) = bounds(&rings) else {
        return made;
    };
    let depth = Depth {
        rings: &rings,
        wander: recipe.wander() as f32,
        fade: recipe.fade() as f32,
        seed: patch.seed ^ 0x57A4_D3E1,
    };
    let density = patch.density.clamp(0.1, 3.0) as f32;
    // Each band's pieces with their footprints; what is missing is said once.
    let mut bands = Vec::new();
    for (k, band) in recipe.bands.iter().enumerate() {
        let (kinds, scale) = match resolve(band) {
            Ok(resolved) => resolved,
            Err(why) => {
                made.notes.push(why);
                continue;
            }
        };
        if kinds.is_empty() {
            continue;
        }
        let widest = kinds.iter().map(|k| k.radius).fold(0.0, f32::max) * scale[1];
        bands.push((k, band, kinds, scale, widest));
    }
    // In the recipe's order (the big first, so the small fill in round them). A band's
    // pieces keep apart by their footprints; across bands, as over the scenery already
    // there, a piece keeps its middle off the others' cores (a third of their
    // footprints), so the small gather round the big and lie under their edges, as on a
    // forest floor.
    let widest = ground
        .footprints()
        .iter()
        .map(|f| f.3)
        .chain(bands.iter().map(|b| b.4))
        .fold(4.0, f32::max);
    let mut cores = field(widest * CORE);
    for (_, x, z, r) in ground.footprints() {
        cores.add(*x, *z, *r * CORE, 0);
    }
    for (k, band, kinds, scale, band_widest) in &bands {
        let mut own = field(*band_widest);
        let total: f32 = kinds.iter().map(|k| k.weight).sum();
        let middle = (scale[0] + scale[1]) * 0.5;
        let mean = kinds
            .iter()
            .map(|k| k.weight * PI * (k.radius * middle).powi(2))
            .sum::<f32>()
            / total;
        let cover = (band.cover as f32 * density).max(1e-3);
        let spacing = (mean / cover).sqrt().max(0.2);
        let seed = band_seed(patch.seed, *k as u64);
        let clump = band.clump.unwrap_or(0.0) as f32;
        let grow = band.grow.unwrap_or(0.0) as f32;
        let groups = band.groups.map(|g| g as f32);
        let reach = band.to.map_or(40.0, |to| (to - band.from) as f32).max(1.0);
        let (i0, i1) = (
            (b[0] / spacing).floor() as i64,
            (b[2] / spacing).ceil() as i64,
        );
        let (j0, j1) = (
            (b[1] / spacing).floor() as i64,
            (b[3] / spacing).ceil() as i64,
        );
        for j in j0..=j1 {
            for i in i0..=i1 {
                let mut chance = Chance::new(seed, cell_stream(i, j));
                // Every candidate takes its chances whether it stays or not.
                let (jx, jz, keep, which, size, turn) = (
                    chance.unit(),
                    chance.unit(),
                    chance.unit(),
                    chance.unit(),
                    chance.unit(),
                    chance.unit(),
                );
                let (px, pz) = ((i as f32 + jx) * spacing, (j as f32 + jz) * spacing);
                let Some((_, wandered, fade)) = depth.at(px, pz) else {
                    continue;
                };
                let mut whole = band.weight(f64::from(wandered)) as f32 * fade;
                if clump > 0.0 {
                    let gather = smoothstep(0.3, 0.7, noise(px * 0.06, pz * 0.06, seed ^ 71));
                    whole *= 1.0 - clump + clump * gather;
                }
                if keep >= whole {
                    continue;
                }
                // Neighbours within a group share its piece.
                let pick = match groups {
                    Some(g) => {
                        let jitter =
                            |s: u64| (noise(px / g * 1.7, pz / g * 1.7, seed ^ s) - 0.5) * 0.8;
                        hash(
                            (px / g + jitter(83)).floor() as i64,
                            (pz / g + jitter(89)).floor() as i64,
                            seed,
                        )
                    }
                    None => which,
                };
                let mut left = pick * total;
                let kind = kinds
                    .iter()
                    .find(|k| {
                        left -= k.weight;
                        left < 0.0
                    })
                    .unwrap_or(&kinds[kinds.len() - 1]);
                let random = scale[0] + (scale[1] - scale[0]) * size;
                let scale = if grow > 0.0 {
                    let t = ((wandered - band.from as f32) / reach).clamp(0.0, 1.0);
                    let deep = (scale[0] + (scale[1] - scale[0]) * t) * (0.88 + 0.24 * size);
                    random + (deep - random) * grow
                } else {
                    random
                };
                let r = kind.radius * scale;
                if !own.free(px, pz, r, 0)
                    || !cores.free(px, pz, 0.0, 0)
                    || !ground.takes(px, pz, r)
                {
                    continue;
                }
                own.add(px, pz, r, 0);
                cores.add(px, pz, r * CORE, 0);
                made.pieces.push(Piece {
                    scenery: kind.scenery.clone(),
                    x: rounded(px),
                    z: rounded(pz),
                    yaw: rounded(turn * TAU - PI),
                    scale: rounded(scale),
                    radius: r,
                });
            }
        }
    }
    // Its soil (D188): the paint samples deep enough in, on open or forest-floor ground,
    // coming in over a metre and a half past its depth.
    if let Some(soil) = &recipe.soil {
        let from = soil.from as f32;
        let per = PAINT_PER_CELL as i32;
        let step = 1.0 / per as f32;
        for j in (b[1].floor() as i32) * per..=(b[3].ceil() as i32) * per {
            for i in (b[0].floor() as i32) * per..=(b[2].ceil() as i32) * per {
                let (x, z) = (i as f32 * step, j as f32 * step);
                let Some((_, w, _)) = depth.at(x, z) else {
                    continue;
                };
                let weight = smoothstep(from, from + SOIL_RAMP, w);
                if weight > 0.0 && ground.lies_flat(x, z, 0.0) {
                    made.soil.push(([i, j], (weight * 255.0).round() as u8));
                }
            }
        }
    }
    // Its ground: soft details, smaller and fewer towards the edge.
    for (k, band) in recipe.ground.iter().enumerate() {
        let Some(set) = sets.iter().find(|s| s.id == band.set) else {
            made.notes
                .push(format!("the biome has no detail set {}", band.set));
            continue;
        };
        let pieces: Vec<&canopy_render::environment::DetailPiece> = set
            .pieces
            .iter()
            .filter(|p| p.group == band.group)
            .collect();
        if pieces.is_empty() {
            made.notes
                .push(format!("{} has no group {}", set.id, band.group));
            continue;
        }
        let [s0, s1] = band.size.unwrap_or([0.0, 1.0]).map(|v| v as f32);
        let mean = pieces
            .iter()
            .map(|p| p.size[0] + (p.size[1] - p.size[0]) * (s0 + s1) * 0.5)
            .sum::<f32>()
            / pieces.len() as f32;
        let cover = (band.cover as f32 * density).max(1e-3);
        let spacing = ((PI * (mean * 0.5).powi(2)) / cover).sqrt().max(0.2);
        let seed = band_seed(patch.seed, 1000 + k as u64);
        let (i0, i1) = (
            (b[0] / spacing).floor() as i64,
            (b[2] / spacing).ceil() as i64,
        );
        let (j0, j1) = (
            (b[1] / spacing).floor() as i64,
            (b[3] / spacing).ceil() as i64,
        );
        for j in j0..=j1 {
            for i in i0..=i1 {
                let mut chance = Chance::new(seed, cell_stream(i, j));
                let (jx, jz, keep, which, size, turn) = (
                    chance.unit(),
                    chance.unit(),
                    chance.unit(),
                    chance.unit(),
                    chance.unit(),
                    chance.unit(),
                );
                let (px, pz) = ((i as f32 + jx) * spacing, (j as f32 + jz) * spacing);
                let Some((d, wandered, fade)) = depth.at(px, pz) else {
                    continue;
                };
                let whole = band.weight(f64::from(wandered)) as f32 * fade;
                if keep >= whole {
                    continue;
                }
                let piece = pieces[((which * pieces.len() as f32) as usize).min(pieces.len() - 1)];
                let share = s0 + (s1 - s0) * size;
                let full = piece.size[0] + (piece.size[1] - piece.size[0]) * share;
                // Smaller where it thins, and never reaching far past the edge.
                let width = (full * (0.55 + 0.45 * whole)).min(2.0 * (d + 2.0));
                if width < 0.2 || !ground.lies_flat(px, pz, width * 0.25) {
                    continue;
                }
                if made.details.len() >= MAX_DETAILS {
                    break;
                }
                made.details.push(Detail {
                    set: set.id.clone(),
                    piece: piece.name.clone(),
                    x: centimetres(px),
                    z: centimetres(pz),
                    yaw: centimetres(turn * TAU - PI),
                    size: centimetres(width),
                    patch: Some(patch.id.clone()),
                });
            }
        }
    }
    made
}
