//! The sun's shadow: Unreal's two cascades for its directional light ([`cascades`]), each
//! a square orthographic map round its slice of the view, snapped to whole texels so it does
//! not shimmer while panning, and the culling of casters that cannot reach the view.

use crate::camera::{CameraView, frustum_planes};
use glam::{Mat4, Vec3, Vec4, Vec4Swizzles};

/// How far towards the sun beyond the cascades' slices casters are kept (tall trees, hills).
pub const CASTER_REACH: f32 = 120.0;
/// Depth kept past the slice away from the sun.
pub const RECEIVER_REACH: f32 = 24.0;

/// A cascade's view.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShadowView {
    /// World → clip (x, y in −1…1, depth 0 at the sun side … 1).
    pub view_projection: Mat4,
    /// Width and height of the covered area, world units.
    pub size: [f32; 2],
    /// World units per texel.
    pub texel: f32,
}

/// The light's rotation: looks along −`towards_sun`, anchored at the origin.
fn light_view(towards_sun: Vec3) -> Mat4 {
    let dir = towards_sun.normalize();
    let up = if dir.y.abs() > 0.99 { Vec3::Z } else { Vec3::Y };
    Mat4::look_at_rh(dir, Vec3::ZERO, up)
}

/// Unreal's two shadow cascades for a view ([`cascades`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CascadeViews {
    pub near: ShadowView,
    pub far: ShadowView,
    /// The view depth at which the near cascade starts to give way to the far one, and the
    /// depth it gives way over.
    pub fade: [f32; 2],
    /// Each cascade's depth bias, in its map's depth.
    pub bias: [f32; 2],
}

impl CascadeViews {
    /// No cascades (a view without shadows: the portrait).
    pub const NONE: Self = Self {
        near: ShadowView {
            view_projection: Mat4::IDENTITY,
            size: [1.0; 2],
            texel: 1.0,
        },
        far: ShadowView {
            view_projection: Mat4::IDENTITY,
            size: [1.0; 2],
            texel: 1.0,
        },
        fade: [0.0, 1.0],
        bias: [0.0; 2],
    };
}

/// Unreal's near clipping plane (10 cm): where its first cascade starts.
const UNREAL_NEAR: f32 = 0.1;

/// Unreal's cascaded shadow maps for its directional light, by its rules (its 4.26 source,
/// `FDirectionalLightSceneProxy`, as remembered): two cascades out to `distance`, split at
/// 1 / (1 + exponent) of it, the near one lengthened by its transition; each a square map
/// over the sphere round its slice of the view (centred on the view's axis where the sphere
/// is smallest, never outside the slice), with a four-texel border, snapped to whole texels.
/// The depth bias is Unreal's: 10 cm (`r.Shadow.CSMDepthBias`) times a texel's share of the
/// sphere's radius in its centimetres, times the light's `ShadowBias` (0.5). Both maps
/// share one depth range.
pub fn cascades(
    camera: &CameraView,
    towards_sun: Vec3,
    distance: f32,
    config: &canopy_content::look::Cascades,
) -> CascadeViews {
    let resolution = config.resolution.max(64) as f32;
    let split = UNREAL_NEAR + (distance - UNREAL_NEAR) / (1.0 + config.exponent.max(0.0));
    let fade = ((split - UNREAL_NEAR) * config.transition).max(1e-3);
    let forward = (camera.target - camera.eye).normalize_or(Vec3::NEG_Z);
    let tan_y = (camera.fov_y * 0.5).tan();
    let tan_x = tan_y * camera.aspect;
    let diagonal = tan_x * tan_x + tan_y * tan_y;
    let sphere = |near: f32, far: f32| {
        let (a, b) = (far * far * diagonal, near * near * diagonal);
        let length = far - near;
        let offset = (b - a) / (2.0 * length) + length * 0.5;
        let centre = (far - offset).clamp(near, far);
        let radius = ((far - centre).powi(2) + a)
            .max((centre - near).powi(2) + b)
            .sqrt();
        (camera.eye + forward * centre, radius.max(1.0))
    };
    let (near_centre, near_radius) = sphere(UNREAL_NEAR, split + fade);
    let (far_centre, far_radius) = sphere(split, distance.max(split + 1.0));
    let light = light_view(towards_sun);
    let depth_centre = (light * far_centre.extend(1.0)).z;
    // View space looks down −z: the sun side has the largest z.
    let near_plane = -(depth_centre + far_radius + CASTER_REACH);
    let far_plane = -(depth_centre - far_radius - RECEIVER_REACH);
    let view = |centre: Vec3, radius: f32| {
        let texel = 2.0 * radius / (resolution - 8.0);
        let size = texel * resolution;
        let q = (light * centre.extend(1.0)).xyz();
        let left = ((q.x - size / 2.0) / texel).floor() * texel;
        let bottom = ((q.y - size / 2.0) / texel).floor() * texel;
        ShadowView {
            view_projection: Mat4::orthographic_rh(
                left,
                left + size,
                bottom,
                bottom + size,
                near_plane,
                far_plane,
            ) * light,
            size: [size, size],
            texel,
        }
    };
    let bias = |radius: f32| 0.10 * (radius * 100.0 / resolution) * 0.5 / (far_plane - near_plane);
    CascadeViews {
        near: view(near_centre, near_radius),
        far: view(far_centre, far_radius),
        fade: [split, fade],
        bias: [bias(near_radius), bias(far_radius)],
    }
}

/// Which shadow casters can darken anything the camera sees.
///
/// Every surface that reads the sun's map (lit surfaces, water) lies
/// inside the camera's view, and reads it only where its depth is inside the map. A
/// caster can only shade a point that lies behind it, away from the sun; so a caster
/// matters only when its bounding sphere, swept away from the sun until the map's far
/// plane or below the lowest ground (nothing under all of the ground can be seen),
/// touches the camera's view. The sphere grows by every offset a read takes: the
/// cascade read's 3 x 3 texels and the hardware filter's, and a little sway. Skipping the others leaves every texel any visible pixel reads as it
/// was.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CasterCull {
    /// The camera's side planes and its near plane (n·p + d ≥ 0 inside).
    pub planes: [Vec4; 5],
    /// Unit vector towards the sun; w: the margin added to every radius (world units).
    pub sweep: Vec4,
    /// The map's depth row: `depth · (p, 1)` is a point's depth in the map (0 at the sun).
    pub depth: Vec4,
    /// Height under which nothing can be seen (the lowest ground), world units.
    pub floor: f32,
}

/// Wind sway beyond a model's rest bounds, world units (scenery's flutter is centimetres).
const SWAY_MARGIN: f32 = 0.5;
/// Texels a cascade's read reaches round a point (`cascade_shadow` in lighting.wgsl).
const CASCADE_READ: f32 = 1.5;

impl CasterCull {
    /// `texel`: the map's world units per texel; `floor`: the lowest ground (`f32::MIN`
    /// when unknown).
    pub fn new(camera: Mat4, shadow: Mat4, towards_sun: Vec3, texel: f32, floor: f32) -> Self {
        let p = frustum_planes(camera);
        // The read's reach (a texel and a half), the 2×2 comparison filter and the
        // diagonal of a texel.
        let margin = (CASCADE_READ + 2.0) * texel * std::f32::consts::SQRT_2 + SWAY_MARGIN;
        Self {
            planes: [p[0], p[1], p[2], p[3], p[5]],
            sweep: towards_sun.normalize().extend(margin),
            depth: shadow.row(2),
            floor,
        }
    }

    /// Whether a caster with this world bounding sphere can shade a visible point.
    pub fn casts_into_view(&self, sphere: Vec4) -> bool {
        let towards_sun = self.sweep.truncate();
        let radius = sphere.w + self.sweep.w;
        let start = sphere.truncate();
        // Depth grows by `rate` per unit moved away from the sun.
        let rate = -self.depth.truncate().dot(towards_sun);
        if rate <= 1e-6 {
            return true;
        }
        let depth = self.depth.dot(start.extend(1.0));
        let mut length = ((1.0 - depth) / rate).max(0.0) + radius;
        if towards_sun.y > 1e-3 {
            length = length.min(((start.y + radius - self.floor) / towards_sun.y).max(0.0));
        }
        let end = start - towards_sun * length;
        self.planes.iter().all(|p| {
            p.truncate().dot(start) + p.w >= -radius || p.truncate().dot(end) + p.w >= -radius
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::{FlatGround, RtsCamera};

    fn sun() -> Vec3 {
        Vec3::new(-0.40558, std::f32::consts::FRAC_1_SQRT_2, -0.57923)
    }

    #[test]
    fn only_casters_whose_shadow_reaches_the_view_are_kept() {
        let camera = RtsCamera::new([300.0, 300.0], None).view(16.0 / 9.0, &FlatGround);
        let shadow = cascades(
            &camera,
            sun(),
            140.0,
            &canopy_content::look::Cascades::default(),
        )
        .far;
        let cull = CasterCull::new(
            camera.view_projection,
            shadow.view_projection,
            sun(),
            shadow.texel,
            f32::MIN,
        );
        let planes = frustum_planes(camera.view_projection);
        let visible = |p: Vec3| planes.iter().all(|q| q.truncate().dot(p) + q.w >= 0.0);
        // A caster standing in view casts into it.
        assert!(cull.casts_into_view(Vec3::new(300.0, 2.0, 300.0).extend(1.0)));
        // Casters just outside the view on the sun's side shade it; on the far side
        // they do not. Find, along the sun's ground direction, the last ground point in
        // view.
        let ground = Vec3::new(sun().x, 0.0, sun().z).normalize();
        let edge = (0..4000)
            .map(|i| Vec3::new(300.0, 0.0, 300.0) + ground * (i as f32 * 0.1))
            .take_while(|&p| visible(p))
            .last()
            .unwrap();
        // A tall caster a little beyond the edge, towards the sun: its shadow falls back
        // into view.
        let tall = (edge + ground * 4.0 + Vec3::Y * 6.0).extend(1.0);
        assert!(!visible(tall.truncate()));
        assert!(cull.casts_into_view(tall));
        // Away from the sun, beyond the opposite edge: nothing it shades is in view.
        let back = (0..4000)
            .map(|i| Vec3::new(300.0, 0.0, 300.0) - ground * (i as f32 * 0.1))
            .take_while(|&p| visible(p))
            .last()
            .unwrap();
        let behind = (back - ground * 20.0 + Vec3::Y).extend(1.0);
        assert!(!cull.casts_into_view(behind));
    }
}
