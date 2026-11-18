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

/// What the pointer's `ray` picks, locked things too (the right click's menu, the hover's
/// lock mark): the nearest box it enters before it meets the ground at `ground` (a box
/// hidden behind the ground is not seen there), else, among what has no box, what stands
/// nearest the ground point. A click's own pick is [`candidates`].
pub fn under_any(session: &Session, ray: &Ray, ground: Option<Vec3>) -> Option<(Picked, String)> {
    pick(session, ray, ground, &|_| true)
}

/// How near on screen, in points, a thing's middle takes a click that missed its box:
/// small things stay easy to pick however far out the view is.
pub const NEAR: f32 = 8.0;

/// How a click weighs what it may pick: points (units, buildings, cameras, starts) over
/// scenery, scenery over a base's whole area.
fn rank(kind: Picked) -> u8 {
    match kind {
        Picked::Entity | Picked::Camera | Picked::Start => 0,
        Picked::Object => 1,
        Picked::Base => 2,
    }
}

/// The screen the pointer is on: its view's projection, its rectangle and the pointer.
#[derive(Debug, Clone, Copy)]
pub struct Screen {
    pub view_projection: Mat4,
    pub rect: Rect,
    pub pointer: Pos2,
}

/// Everything a click of the pointer could pick, in the order clicks take it (a click
/// again on the same spot takes the next): points (units, buildings, cameras, starts)
/// before scenery before bases, and of each, what the ray meets before the ground at
/// `ground` (the nearest first), then what has no box and stands within its reach of the
/// ground point (the nearest first), then what the pointer misses on screen by at most
/// [`NEAR`] points (the nearest first). Locked things (D175) are passed over.
pub fn candidates(
    session: &Session,
    ray: &Ray,
    ground: Option<Vec3>,
    screen: Option<Screen>,
) -> Vec<(Picked, String)> {
    let _span = tracing::info_span!("map_candidates").entered();
    let Some(map) = session.map.as_ref() else {
        return Vec::new();
    };
    let locked = super::lock::locked(map);
    let allowed = |kind: Picked, id: &str| !locked.contains(&(kind, id.to_string()));
    let boxes = boxes(session);
    let near = |p: Vec3| {
        let s = screen?;
        let q = crate::map::view::project(s.view_projection, s.rect, p)?;
        let d = q.distance(s.pointer);
        (d <= NEAR).then_some(d)
    };
    // A little slack: the picking ground is the levels', the drawn one may differ.
    let reach = ground.map_or(f32::MAX, |g| (g - ray.origin).length() + 0.75);
    let based = |player: u8| map.bases.iter().any(|b| b.player == Some(player));
    let starts: Vec<(String, f64, f64)> = map
        .player_starts
        .iter()
        .filter(|s| !based(s.player))
        .map(|s| (s.player.to_string(), s.x, s.z))
        .collect();
    let cameras = super::cameras::of(map);
    // Per thing its (rank, group, how near), the best kept.
    let mut found: std::collections::HashMap<(Picked, String), (u8, u8, f32)> =
        std::collections::HashMap::new();
    let mut keep = |kind: Picked, id: &str, order: (u8, u8, f32)| {
        let e = found.entry((kind, id.to_string())).or_insert(order);
        if (order.0, order.1, order.2) < (e.0, e.1, e.2) {
            *e = order;
        }
    };
    for b in boxes {
        // Met by the ray (the nearest first), else missed on screen by a few points (the
        // nearest to the pointer first), when not hidden behind the ground.
        let hit = b
            .hit(ray)
            .filter(|t| *t <= reach)
            .map(|t| (0, t))
            .or_else(|| {
                let centre = b.centre();
                if (centre - ray.origin).length() > reach + 3.0 {
                    return None;
                }
                near(centre).map(|d| (2, d))
            });
        if let Some((group, t)) = hit
            && allowed(b.key.0, &b.key.1)
        {
            keep(b.key.0, &b.key.1, (rank(b.key.0), group, t));
        }
    }
    // What has no box: by where it stands. On screen it is looked for only where it could
    // lie near the pointer (its place at the pointer's ground height first): tens of
    // thousands of pieces are passed over each frame.
    let level = ground.map_or(0.0, |g| g.y);
    let mut point = |kind: Picked, id: &str, x: f64, z: f64, limit: f32| {
        let (x, z) = (x as f32, z as f32);
        let on_ground = ground.and_then(|g| {
            let d = ((g.x - x).powi(2) + (g.z - z).powi(2)).sqrt();
            (d <= limit).then_some(d)
        });
        let seen = || {
            let s = screen?;
            let rough =
                crate::map::view::project(s.view_projection, s.rect, Vec3::new(x, level, z))?;
            if rough.distance(s.pointer) > NEAR + 64.0 {
                return None;
            }
            near(Vec3::new(x, crate::map::tools::ground_at(map, x, z), z))
        };
        let Some(order) = on_ground.map(|d| (1, d)).or_else(|| seen().map(|d| (2, d))) else {
            return;
        };
        if of(boxes, kind, id).is_none() && allowed(kind, id) {
            keep(kind, id, (rank(kind), order.0, order.1));
        }
    };
    for b in &map.bases {
        let (fx, fz) = b.fruit_at();
        point(Picked::Base, &b.id, b.x, b.z, 10.0);
        point(Picked::Base, &b.id, fx, fz, 10.0);
    }
    for (id, x, z) in &starts {
        point(Picked::Start, id, *x, *z, 10.0);
    }
    for e in map.entities.iter().filter(|e| map.base_of(&e.id).is_none()) {
        point(Picked::Entity, &e.id, e.position.x, e.position.y, 3.0);
    }
    for o in &map.authoring.objects {
        point(Picked::Object, &o.id, o.x, o.z, 1.5);
    }
    for c in cameras {
        point(Picked::Camera, &c.id, c.x, c.y, 2.0);
    }
    let mut out: Vec<_> = found.into_iter().collect();
    out.sort_by(|a, b| {
        (a.1.0, a.1.1)
            .cmp(&(b.1.0, b.1.1))
            .then(a.1.2.total_cmp(&b.1.2))
            .then_with(|| a.0.1.cmp(&b.0.1))
    });
    out.into_iter().map(|(key, _)| key).collect()
}

/// The one a click takes among `candidates` (in their order): the first, or, when the
/// click lands where the last one did (within [`AGAIN`] points) and holds one of them
/// alone, the one after it, round to the first.
pub fn cycled(
    candidates: &[(Picked, String)],
    held: &[(Picked, String)],
    again: bool,
) -> Option<(Picked, String)> {
    let next = match held {
        [one] if again => candidates
            .iter()
            .position(|c| c == one)
            .map_or(0, |i| (i + 1) % candidates.len().max(1)),
        _ => 0,
    };
    candidates.get(next).cloned()
}

/// How near the last click, in points, a click counts as on the same spot (it takes the
/// next of what lies there, [`cycled`]).
pub const AGAIN: f32 = 4.0;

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
    fn a_click_again_on_the_same_spot_takes_the_next_round_to_the_first() {
        let key = |id: &str| (Picked::Object, id.to_string());
        let list = [key("unit"), key("rock"), key("base")];
        // A click elsewhere, or with nothing held: the first.
        assert_eq!(cycled(&list, &[], true), Some(key("unit")));
        assert_eq!(cycled(&list, &[key("rock")], false), Some(key("unit")));
        // Again on the same spot: the one after the one held, round to the first.
        assert_eq!(cycled(&list, &[key("unit")], true), Some(key("rock")));
        assert_eq!(cycled(&list, &[key("base")], true), Some(key("unit")));
        // Something held that is not there, or several held: the first.
        assert_eq!(cycled(&list, &[key("tree")], true), Some(key("unit")));
        assert_eq!(
            cycled(&list, &[key("unit"), key("rock")], true),
            Some(key("unit"))
        );
        assert_eq!(cycled(&[], &[key("unit")], true), None);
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
