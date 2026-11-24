//! The boxes a model is culled and placed by.

use super::{skeleton::Rig, streams::Stream};
use crate::math::Vec3;
use canopy_assets::{Aabb, Wind};

/// The box around `points`; an empty set is a point at the origin.
pub(super) fn of(points: impl Iterator<Item = Vec3>) -> (Vec3, Vec3) {
    let mut b = ([f64::MAX; 3], [f64::MIN; 3]);
    for p in points {
        include(&mut b, p);
    }
    if b.0[0] > b.1[0] {
        return ([0.0; 3], [0.0; 3]);
    }
    b
}

fn include(b: &mut (Vec3, Vec3), p: Vec3) {
    b.0 = std::array::from_fn(|k| b.0[k].min(p[k]));
    b.1 = std::array::from_fn(|k| b.1[k].max(p[k]));
}

fn corners(b: (Vec3, Vec3)) -> [Vec3; 8] {
    std::array::from_fn(|i| {
        [
            if i & 1 == 0 { b.0[0] } else { b.1[0] },
            if i & 2 == 0 { b.0[1] } else { b.1[1] },
            if i & 4 == 0 { b.0[2] } else { b.1[2] },
        ]
    })
}

/// Bind-space box of the vertices each joint moves.
fn joint_bounds(stream: &Stream, joints: usize) -> Vec<Option<(Vec3, Vec3)>> {
    let mut boxes: Vec<Option<(Vec3, Vec3)>> = vec![None; joints];
    for (p, skin) in stream.positions.iter().zip(&stream.skin) {
        for k in 0..4 {
            if skin.weights[k] > 0 {
                let b = boxes[skin.joints[k] as usize].get_or_insert((*p, *p));
                include(b, *p);
            }
        }
    }
    boxes
}

pub(super) fn aabb(b: (Vec3, Vec3)) -> Aabb {
    Aabb {
        min: b.0.map(|v| v as f32),
        max: b.1.map(|v| v as f32),
    }
}

/// The culling box: the rest pose, every baked frame (per-joint boxes) and the wind's
/// sway around it.
pub(super) fn culling(
    rest: (Vec3, Vec3),
    stream: &Stream,
    rig: &Rig,
    joints: usize,
    wind: Option<&Wind>,
) -> (Vec3, Vec3) {
    let mut culling = rest;
    if !rig.baked.is_empty() {
        let joint_boxes = joint_bounds(stream, joints);
        for baked in &rig.baked {
            for frame in baked.matrices.chunks(joints.max(1)) {
                for (joint, matrix) in frame.iter().enumerate() {
                    if let Some(b) = joint_boxes[joint] {
                        for corner in corners(b) {
                            include(&mut culling, matrix.transform_point(corner));
                        }
                    }
                }
            }
        }
    }
    if let Some(w) = wind {
        let pad = 5.0 * f64::from(w.amplitude);
        culling.0[0] -= pad;
        culling.0[2] -= pad;
        culling.1[0] += pad;
        culling.1[2] += pad;
    }
    culling
}
