//! The live scene: each simulation tick's view turned into posed models (old
//! `SettlementLayer.update`, `HarvestTrees`, `ConstructionScaffold`, `ProjectileEffects`).
//!
//! [`Presenter::update`] runs once per tick on the simulation thread and produces a
//! [`Presentation`]: every model to draw with its transform, owner colour, opacity and
//! blended poses at that tick, plus which static trees are hidden. Everything is a
//! function of ticks (no wall clock), so the same tick presents identically; the render
//! thread interpolates two presentations ([`crate::interpolate`]).
//!
//! One module per kind of thing shown, each holding what it tracks from tick to tick:
//! [`units`], [`buildings`], [`items`], [`corpses`], [`trees`] (felled trees and hidden
//! doodads), [`flights`] (missiles and shells); [`hits`] (sparks and blow dust),
//! [`overhead`] (floating texts, a mission's point effects and lights) and [`moments`]
//! (life's sounds) beside them. [`presenter`] runs a tick through them in order;
//! [`presentation`] is what comes out. [`ground`] holds the render thread's walking and
//! foundation surfaces, which read the presentation's bodies.

mod buildings;
mod corpses;
mod flights;
mod ground;
mod hits;
mod items;
mod moments;
mod overhead;
mod presentation;
mod presenter;
mod trees;
mod units;

pub use ground::{FoundationGround, FoundationIndex, SceneWater, deck_index, densest, foundations};
pub use presentation::{
    Actor, Body, Counts, HiddenStatics, POP_TICKS, Part, Pop, Presentation, RallyMark, key,
};
pub use presenter::{Presenter, Setup};

use crate::{models::ModelInfo, surface::cells};
use canopy_assets::Matrix3x4;
use glam::{Quat, Vec3};

/// Moving further than this in one tick is a jump, not a walk: no interpolation.
const TELEPORT_DISTANCE: f32 = 1.5;
/// How far under a void's rim what falls in comes to rest: under any abyss's floor
/// (`AbyssLook::depth`, 64 m at most), out of sight.
const VOID_FALL: f32 = 72.0;

/// A simulation rotation (millidegrees) as a yaw in radians.
fn yaw(millidegrees: i32) -> f32 {
    (f64::from(millidegrees) / 1000.0).to_radians() as f32
}

/// The value of `key` in `list` (in key order, each key once).
fn found<K: Ord, V>(list: &[(K, V)], key: K) -> Option<&V> {
    list.binary_search_by(|(k, _)| k.cmp(&key))
        .ok()
        .map(|i| &list[i].1)
}

/// Applies a 3×4 row-major affine to a point.
pub(crate) fn affine_point(m: &Matrix3x4, p: Vec3) -> Vec3 {
    Vec3::new(
        m[0] * p.x + m[1] * p.y + m[2] * p.z + m[3],
        m[4] * p.x + m[5] * p.y + m[6] * p.z + m[7],
        m[8] * p.x + m[9] * p.y + m[10] * p.z + m[11],
    )
}

/// The rotation of a 3×4 row-major affine.
fn affine_rotation(m: &Matrix3x4) -> Quat {
    let x = Vec3::new(m[0], m[4], m[8]).normalize_or_zero();
    let y = Vec3::new(m[1], m[5], m[9]).normalize_or_zero();
    let z = Vec3::new(m[2], m[6], m[10]).normalize_or_zero();
    Quat::from_mat3(&glam::Mat3::from_cols(x, y, z)).normalize()
}

/// Selection circle radius and pick height of a unit or building drawn as `s` (old
/// `circleRadius`, `pickHeight`).
fn selection(s: &presenter::Shown<'_>) -> [f32; 2] {
    let (d, info, visual, scale): (_, &ModelInfo, _, _) = (s.d, &s.info, s.visual, s.scale);
    let height = d
        .dimensions
        .as_ref()
        .map_or(s.asset.health_height.unwrap_or(1.25) as f32 * visual, |b| {
            b.height as f32
        });
    let radius = match (&d.dimensions, &d.footprint) {
        (Some(b), _) => (b.radius as f32 + 0.16).max(b.formation_spacing as f32 * 0.45),
        (None, Some(f)) => {
            let w = (info.rest_max[0] - info.rest_min[0]) * scale;
            let z = (info.rest_max[2] - info.rest_min[2]) * scale;
            (f.width as f32 / 2.0)
                .max(f.depth as f32 / 2.0)
                .max(w * 0.45)
                .max(z * 0.45)
                + 0.175
        }
        (None, None) => 0.45 * visual,
    };
    [radius, height]
}
