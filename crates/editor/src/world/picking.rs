//! Picking what stands on the map by the pointer's ray: each drawn thing's model box at
//! its real position, height, scale and turn, the nearest the ray meets in front of the
//! ground. A rock mass over a drop or on a rim is picked where it is seen, not where the
//! ray happens to reach the ground behind it. What has no box (scenery the block view
//! does not draw, cameras, entities without a model) is picked by the ground point.

use crate::map::Session;
use crate::map::tools::Picked;
use egui::{Pos2, Rect, vec2};
use glam::{Mat4, Vec3, Vec4};

/// The least a box reaches out from its model, metres: small things stay easy to hit.
const PAD: f32 = 0.2;
/// The least half width and half height of a box, metres.
const LEAST: f32 = 0.6;

/// A pickable thing's model box: its key, its model's rest bounds (model space) and
/// where the model stands (model → world).
#[derive(Debug, Clone)]
pub struct Bounds {
    pub key: (Picked, String),
    pub transform: Mat4,
    /// World → model, kept: the pointer tests every box each frame.
    inverse: Mat4,
    pub min: Vec3,
    pub max: Vec3,
}

/// A ray from the eye through a point of the view.
#[derive(Debug, Clone, Copy)]
pub struct Ray {
    pub origin: Vec3,
    pub direction: Vec3,
}

impl Ray {
    /// The ray through screen point `p` of `rect`.
    pub fn through(view_projection: Mat4, eye: Vec3, rect: Rect, p: Pos2) -> Self {
        let ndc = vec2(
            (p.x - rect.left()) / rect.width() * 2.0 - 1.0,
            1.0 - (p.y - rect.top()) / rect.height() * 2.0,
        );
        let far = view_projection.inverse() * Vec4::new(ndc.x, ndc.y, 1.0, 1.0);
        let far = far.truncate() / far.w;
        Self {
            origin: eye,
            direction: (far - eye).normalize_or_zero(),
        }
    }

    pub fn at(&self, t: f32) -> Vec3 {
        self.origin + self.direction * t
    }

    /// Where it crosses the level plane at height `y`, in front of the eye.
    pub fn on_plane(&self, y: f32) -> Option<Vec3> {
        if self.direction.y.abs() < 1e-4 {
            return None;
        }
        let t = (y - self.origin.y) / self.direction.y;
        (t > 0.0).then(|| self.at(t))
    }
}

impl Bounds {
    /// The box of a model with rest bounds `min`..`max` standing at `transform`, padded
    /// so small things can be hit.
    pub fn new(key: (Picked, String), transform: Mat4, min: [f32; 3], max: [f32; 3]) -> Self {
        let scale = Vec3::new(
            transform.x_axis.truncate().length(),
            transform.y_axis.truncate().length(),
            transform.z_axis.truncate().length(),
        )
        .max(Vec3::splat(1e-3));
        let (mut min, mut max) = (Vec3::from(min), Vec3::from(max));
        let pad = Vec3::splat(PAD) / scale;
        let least = Vec3::splat(LEAST) / scale;
        let middle = (min + max) * 0.5;
        min = (min - pad).min(middle - least);
        max = (max + pad).max(middle + least);
        Self {
            key,
            transform,
            inverse: transform.inverse(),
            min,
            max,
        }
    }

    /// How far along `ray` it enters the box (0 when the eye is inside it).
    pub fn hit(&self, ray: &Ray) -> Option<f32> {
        // An affine map keeps the ray's parameter: t is the world's.
        let origin = self.inverse.transform_point3(ray.origin);
        let direction = self.inverse.transform_vector3(ray.direction);
        let (mut near, mut far) = (0.0f32, f32::MAX);
        for axis in 0..3 {
            let (o, d) = (origin[axis], direction[axis]);
            let (lo, hi) = (self.min[axis], self.max[axis]);
            if d.abs() < 1e-8 {
                if o < lo || o > hi {
                    return None;
                }
                continue;
            }
            let (a, b) = ((lo - o) / d, (hi - o) / d);
            near = near.max(a.min(b));
            far = far.min(a.max(b));
            if near > far {
                return None;
            }
        }
        Some(near)
    }

    /// The box's eight corners in the world.
    pub fn corners(&self) -> [Vec3; 8] {
        let (a, b) = (self.min, self.max);
        [
            Vec3::new(a.x, a.y, a.z),
            Vec3::new(b.x, a.y, a.z),
            Vec3::new(b.x, a.y, b.z),
            Vec3::new(a.x, a.y, b.z),
            Vec3::new(a.x, b.y, a.z),
            Vec3::new(b.x, b.y, a.z),
            Vec3::new(b.x, b.y, b.z),
            Vec3::new(a.x, b.y, b.z),
        ]
        .map(|p| self.transform.transform_point3(p))
    }

    /// The box's middle in the world.
    pub fn centre(&self) -> Vec3 {
        self.transform.transform_point3((self.min + self.max) * 0.5)
    }

    /// Where the model stands: its origin in the world.
    pub fn base(&self) -> Vec3 {
        self.transform.w_axis.truncate()
    }
}

/// The boxes of what the pane under the pointer draws: the generated world's in the
/// split view's right pane, else the view's own.
pub fn boxes(session: &Session) -> &[Bounds] {
    let scene = if session.blocks.view == super::View::Split && session.blocks.right_pane {
        session.scene_generated.as_ref()
    } else {
        session.scene.as_ref()
    };
    scene.map_or(&[], |s| s.bounds.as_slice())
}

/// The box of `key`, if it has one.
pub fn of<'a>(boxes: &'a [Bounds], kind: Picked, id: &str) -> Option<&'a Bounds> {
    boxes.iter().find(|b| b.key.0 == kind && b.key.1 == id)
}

/// What the pointer's `ray` picks: the nearest box it enters before it meets the ground
/// at `ground` (a box hidden behind the ground is not seen there), else, among what has
/// no box, what stands nearest the ground point. Locked things (D175) are passed over.
pub fn under(session: &Session, ray: &Ray, ground: Option<Vec3>) -> Option<(Picked, String)> {
    let locked = session
        .map
        .as_ref()
        .map(super::lock::locked)
        .unwrap_or_default();
    pick(session, ray, ground, &|key| !locked.contains(key))
}

/// [`under`], locked things too (the right click's menu, the hover's lock mark).
pub fn under_any(session: &Session, ray: &Ray, ground: Option<Vec3>) -> Option<(Picked, String)> {
    pick(session, ray, ground, &|_| true)
}

fn pick(
    session: &Session,
    ray: &Ray,
    ground: Option<Vec3>,
    allowed: &dyn Fn(&(Picked, String)) -> bool,
) -> Option<(Picked, String)> {
    let _span = tracing::info_span!("map_pick").entered();
    let boxes = boxes(session);
    // A little slack: the picking ground is the levels', the drawn one may differ.
    let reach = ground.map_or(f32::MAX, |g| (g - ray.origin).length() + 0.75);
    let hit = boxes
        .iter()
        .filter(|b| allowed(&b.key))
        .filter_map(|b| b.hit(ray).filter(|t| *t <= reach).map(|t| (t, b)))
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, b)| b.key.clone());
    hit.or_else(|| {
        let g = ground?;
        crate::map::view::nearest_where(session, g.x, g.z, |kind, id| {
            of(boxes, kind, id).is_none() && allowed(&(kind, id.to_string()))
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Quat;

    fn ray(origin: Vec3, toward: Vec3) -> Ray {
        Ray {
            origin,
            direction: (toward - origin).normalize(),
        }
    }

    #[test]
    fn a_raised_turned_scaled_box_is_hit_where_it_stands() {
        // A 2 × 4 × 2 model, scaled 1.5, turned a quarter, standing 6 m up at (10, 20).
        let transform = Mat4::from_scale_rotation_translation(
            Vec3::splat(1.5),
            Quat::from_rotation_y(std::f32::consts::FRAC_PI_2),
            Vec3::new(10.0, 6.0, 20.0),
        );
        let b = Bounds::new(
            (Picked::Object, "mass".into()),
            transform,
            [-1.0, 0.0, -1.0],
            [1.0, 4.0, 1.0],
        );
        let eye = Vec3::new(10.0, 40.0, 60.0);
        // Its top, seen from the side and above.
        let top = Vec3::new(10.0, 11.5, 20.0);
        let t = b.hit(&ray(eye, top)).expect("the top is hit");
        assert!(t < (top - eye).length());
        // The ground below it, past its side, is not.
        assert!(b.hit(&ray(eye, Vec3::new(14.0, 0.0, 20.0))).is_none());
        // The box reaches its scaled height and no further.
        let level = Vec3::new(10.0, 13.0, 60.0);
        assert!(b.hit(&ray(level, Vec3::new(10.0, 13.0, 20.0))).is_none());
    }

    #[test]
    fn a_tiny_model_keeps_a_box_big_enough_to_click() {
        let b = Bounds::new(
            (Picked::Object, "pebble".into()),
            Mat4::from_translation(Vec3::new(5.0, 0.0, 5.0)),
            [-0.05, 0.0, -0.05],
            [0.05, 0.1, 0.05],
        );
        let eye = Vec3::new(5.0, 30.0, 5.0);
        assert!(b.hit(&ray(eye, Vec3::new(5.5, 0.0, 5.0))).is_some());
        assert!(b.hit(&ray(eye, Vec3::new(6.0, 0.0, 5.0))).is_none());
    }
}
