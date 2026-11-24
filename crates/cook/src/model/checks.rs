//! The rules a model standing on its pivot must keep; breaking one fails the cook, so the
//! export is fixed before the model reaches the game.

use super::skeleton::Rig;
use crate::{diag::Diagnostics, math::Vec3};

/// How far a pivot-standing model's rest pose may sit above its pivot: a share of its height,
/// and at least [`FLOAT_MIN`] metres.
const FLOAT_TOLERANCE: f64 = 0.03;
const FLOAT_MIN: f64 = 0.05;
/// How far a clip's skeleton may stand off across the ground from where the unit stands, on
/// average or from its first frame to its last: a share of the model's height, and at least
/// [`TRAVEL_MIN`] metres. Sways and lunges that return stay well inside it.
const TRAVEL_TOLERANCE: f64 = 0.15;
const TRAVEL_MIN: f64 = 0.15;

/// A model that stands on its pivot must stand on it: its rest pose's lowest point is at
/// the ground, within a few centimetres. A floating model is an export mistake (a stray
/// object measured as the feet, a lifted root), never intended.
pub(super) fn stands_on_its_pivot(rest_bounds: (Vec3, Vec3), diags: &mut Diagnostics) {
    let (low, height) = (rest_bounds.0[1], rest_bounds.1[1] - rest_bounds.0[1]);
    if low > (height * FLOAT_TOLERANCE).max(FLOAT_MIN) {
        diags.error(format!(
            "stands {low:.2} m above its pivot at rest (of {height:.2} m): ground the model, \
             its lowest point at the origin"
        ));
    }
}

/// Units move by the simulation, not by their clips: a clip whose skeleton drifts or
/// stands off across the ground (root motion, as preset walk and run clips carry) draws
/// the model away from where the unit is, and it snaps back every loop. A strike that
/// lunges and returns is fine; a death may fall where it falls.
pub(super) fn clips_stay_in_place(rig: &Rig, width: usize, height: f64, diags: &mut Diagnostics) {
    for baked in &rig.baked {
        let frames = baked.frames;
        if baked.animation.name == "death" || frames == 0 {
            continue;
        }
        for (j, joint) in rig
            .joints
            .iter()
            .enumerate()
            .filter(|(_, j)| j.parent.is_none())
        {
            let o = joint.origin.map(f64::from);
            let offset = |f: usize| {
                let p = baked.matrices[f * width + j].transform_point(o);
                [p[0] - o[0], p[2] - o[2]]
            };
            let mean = (0..frames)
                .map(|f| offset(f)[0].hypot(offset(f)[1]))
                .sum::<f64>()
                / frames as f64;
            let (a, b) = (offset(0), offset(frames - 1));
            let drift = (b[0] - a[0]).hypot(b[1] - a[1]);
            let limit = (height * TRAVEL_TOLERANCE).max(TRAVEL_MIN);
            if mean > limit || drift > limit {
                diags.error(format!(
                    "clip {} carries the model across the ground ({mean:.2} m off on average, \
                     {drift:.2} m from start to end, of {height:.2} m): animate in place, the \
                     unit's position moves it",
                    baked.animation.name
                ));
                break;
            }
        }
    }
}
